//! The custom bean simulation: spheres under position-based dynamics.
//!
//! Each fixed step is split into [`SUBSTEPS`] sub-steps. A sub-step does a
//! semi-implicit Euler move, rebuilds the uniform grid, runs [`ITERS`] rounds
//! of contact projection (bean-bean through the grid, bean-collider through
//! the analytic shapes of `geometry.rs`), then derives velocities from the
//! position change and applies restitution. Friction is a position-level
//! Coulomb clamp on the tangential motion. Beans that stay slow for a while
//! go to sleep and act as static until something fast touches them.

use super::geometry::*;
use super::grid::Grid;
use bevy::prelude::*;

pub const SUBSTEPS: usize = 4;
pub const ITERS: usize = 2;
const GRAVITY: f32 = 9.81;
/// Linear air/bulk damping (1/s).
const DAMPING: f32 = 0.25;
const REST_COLLIDER: f32 = 0.35;
const REST_BEAN: f32 = 0.2;
/// Closing speed below which nothing bounces.
const REST_THRESHOLD: f32 = 0.25;
const MU_BEAN: f32 = 0.5;
const MU_COLLIDER: f32 = 0.6;
/// Largest single position correction, to keep fresh overlaps gentle.
const MAX_PUSH: f32 = 0.0025;
const MAX_SPEED: f32 = 6.0;
const SLEEP_SPEED: f32 = 0.03;
const SLEEP_SUBSTEPS: u16 = 40;
const WAKE_SPEED: f32 = 0.12;

pub const INACTIVE: u8 = 0;
pub const AWAKE: u8 = 1;
pub const ASLEEP: u8 = 2;

pub struct Sim {
    pub pos: Vec<Vec3>,
    prev: Vec<Vec3>,
    pub vel: Vec<Vec3>,
    pub radius: Vec<f32>,
    pub state: Vec<u8>,
    still: Vec<u16>,
    pub rot: Vec<Quat>,
    spin: Vec<Vec3>,
    contact: Vec<Vec3>,
    imp_n: Vec<Vec3>,
    imp_vn: Vec<f32>,
    imp_vc: Vec<Vec3>,
    pair_hits: Vec<(u32, u32, Vec3, f32)>,
    grid: Grid,
    scratch: Vec<u32>,
    boxes: [Obb; 6],
    pub phi: f32,
    omega: f32,
    pub time: f32,
}

/// Health numbers for the stability checks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub active: usize,
    pub asleep: usize,
    /// Centre more than a bean radius below the floor (inside the pan).
    pub below_floor: usize,
    /// Centre outside the wall.
    pub outside_wall: usize,
    /// Centre inside an agitator bar or blade.
    pub in_box: usize,
    pub max_speed: f32,
    /// Kinetic energy per unit mass, summed.
    pub kinetic: f32,
}

impl Sim {
    pub fn new(n: usize, radius: impl Fn(usize) -> f32) -> Self {
        let cell = 2.0 * BEAN_R_MAX;
        Self {
            pos: vec![Vec3::ZERO; n],
            prev: vec![Vec3::ZERO; n],
            vel: vec![Vec3::ZERO; n],
            radius: (0..n).map(radius).collect(),
            state: vec![INACTIVE; n],
            still: vec![0; n],
            rot: vec![Quat::IDENTITY; n],
            spin: vec![Vec3::ZERO; n],
            contact: vec![Vec3::ZERO; n],
            imp_n: vec![Vec3::ZERO; n],
            imp_vn: vec![0.0; n],
            imp_vc: vec![Vec3::ZERO; n],
            pair_hits: Vec::new(),
            grid: Grid::new(
                Vec3::new(-0.5, FLOOR_Y - 0.03, -0.5),
                Vec3::new(0.5, CEILING_Y, 0.5),
                cell,
            ),
            scratch: Vec::new(),
            boxes: agitator_boxes(0.0),
            phi: f32::NAN,
            omega: 0.0,
            time: 0.0,
        }
    }

    pub fn count(&self) -> usize {
        self.pos.len()
    }

    pub fn deactivate_all(&mut self) {
        self.state.fill(INACTIVE);
    }

    pub fn activate(&mut self, i: usize, pos: Vec3, vel: Vec3, spin: Vec3, rot: Quat) {
        self.pos[i] = pos;
        self.prev[i] = pos;
        self.vel[i] = vel;
        self.spin[i] = spin;
        self.rot[i] = rot;
        self.state[i] = AWAKE;
        self.still[i] = 0;
    }

    /// Advances by `dt` seconds with the agitator moving to angle `phi`.
    pub fn step(&mut self, dt: f32, phi: f32) {
        if self.phi.is_nan() {
            self.phi = phi;
        }
        let sub = dt / SUBSTEPS as f32;
        let dphi = (phi - self.phi) / SUBSTEPS as f32;
        self.omega = dphi / sub;
        for _ in 0..SUBSTEPS {
            self.phi += dphi;
            self.boxes = agitator_boxes(self.phi);
            self.substep(sub);
        }
        self.update_visuals(dt);
        self.time += dt;
    }

    fn substep(&mut self, dt: f32) {
        let n = self.count();
        for i in 0..n {
            match self.state[i] {
                AWAKE => {
                    let v = &mut self.vel[i];
                    v.y -= GRAVITY * dt;
                    *v *= 1.0 - DAMPING * dt;
                    self.prev[i] = self.pos[i];
                    self.pos[i] += *v * dt;
                }
                ASLEEP => self.prev[i] = self.pos[i],
                _ => continue,
            }
            self.imp_vn[i] = 0.0;
            self.contact[i] = Vec3::ZERO;
        }
        self.pair_hits.clear();
        let state = &self.state;
        self.grid.rebuild(&self.pos, |i| state[i] != INACTIVE);
        for it in 0..ITERS {
            self.solve_pairs(it == 0, dt);
            // The pan is a hard limit: it is projected last so that crowding
            // against the arms can never push a bean through the wall.
            self.solve_colliders(it == 0, dt, true);
            self.solve_colliders(it == 0, dt, false);
        }
        self.finish_velocities(dt);
    }

    fn wake(&mut self, i: usize) {
        self.state[i] = AWAKE;
        self.still[i] = 0;
        self.prev[i] = self.pos[i];
    }

    fn solve_pairs(&mut self, first: bool, dt: f32) {
        let mut near = std::mem::take(&mut self.scratch);
        for i in 0..self.count() {
            if self.state[i] == INACTIVE {
                continue;
            }
            near.clear();
            self.grid.for_each_near(self.pos[i], |j| {
                if j as usize > i {
                    near.push(j);
                }
            });
            for &j in &near {
                self.pair(i, j as usize, first, dt);
            }
        }
        self.scratch = near;
    }

    fn pair(&mut self, i: usize, j: usize, first: bool, dt: f32) {
        let (si, sj) = (self.state[i], self.state[j]);
        if si == ASLEEP && sj == ASLEEP {
            return;
        }
        let d = self.pos[i] - self.pos[j];
        let min = self.radius[i] + self.radius[j];
        let d2 = d.length_squared();
        if d2 >= min * min {
            return;
        }
        // A fast bean touching a sleeper wakes it.
        if si == ASLEEP || sj == ASLEEP {
            let (sleeper, other) = if si == ASLEEP { (i, j) } else { (j, i) };
            if (self.pos[other] - self.prev[other]).length() > WAKE_SPEED * dt {
                self.wake(sleeper);
            }
        }
        let (wi, wj) = (
            if self.state[i] == ASLEEP { 0.0 } else { 1.0 },
            if self.state[j] == ASLEEP { 0.0 } else { 1.0 },
        );
        let dist = d2.sqrt();
        let n = if dist > 1e-7 { d / dist } else { Vec3::Y };
        let depth = (min - dist).min(MAX_PUSH);
        let total = wi + wj;
        self.pos[i] += n * depth * (wi / total);
        self.pos[j] -= n * depth * (wj / total);
        // Position-level friction on the relative tangential motion.
        let rel = (self.pos[i] - self.prev[i]) - (self.pos[j] - self.prev[j]);
        let tang = rel - n * rel.dot(n);
        let mag = tang.length();
        if mag > 1e-9 {
            let t = tang * (MU_BEAN * depth / mag).min(1.0);
            self.pos[i] -= t * (wi / total);
            self.pos[j] += t * (wj / total);
        }
        self.contact[i] += n;
        self.contact[j] -= n;
        if first {
            let vn = (self.vel[i] - self.vel[j]).dot(n);
            if vn < -REST_THRESHOLD {
                self.pair_hits.push((i as u32, j as u32, n, vn));
            }
        }
    }

    fn solve_colliders(&mut self, first: bool, dt: f32, arms: bool) {
        let arm_top = FLOOR_Y + 0.036 + 0.007 + BEAN_R_MAX;
        for i in 0..self.count() {
            let state = self.state[i];
            if state == INACTIVE {
                continue;
            }
            let r = self.radius[i];
            if !arms {
                if state != AWAKE {
                    continue;
                }
                for c in sphere_static(self.pos[i], r).into_iter().flatten() {
                    self.apply(i, c, Vec3::ZERO, MU_COLLIDER, first, dt);
                }
                continue;
            }
            if self.pos[i].y > arm_top {
                continue;
            }
            for b in 0..self.boxes.len() {
                let Some(c) = sphere_obb(self.pos[i], r, &self.boxes[b]) else {
                    continue;
                };
                if self.state[i] == ASLEEP {
                    self.wake(i);
                }
                let vc = Obb::surface_velocity(self.pos[i], self.omega);
                self.apply(i, c, vc, MU_COLLIDER, first, dt);
            }
        }
    }

    /// Resolve one bean-collider contact; `vc` is the collider's velocity.
    fn apply(&mut self, i: usize, c: Contact, vc: Vec3, mu: f32, first: bool, dt: f32) {
        let depth = c.depth.min(MAX_PUSH * 2.0);
        self.pos[i] += c.normal * depth;
        let rel = self.pos[i] - self.prev[i] - vc * dt;
        let tang = rel - c.normal * rel.dot(c.normal);
        let mag = tang.length();
        if mag > 1e-9 {
            self.pos[i] -= tang * (mu * depth / mag).min(1.0);
        }
        self.contact[i] += c.normal;
        if first {
            let vn = (self.vel[i] - vc).dot(c.normal);
            if vn < self.imp_vn[i] {
                self.imp_vn[i] = vn;
                self.imp_n[i] = c.normal;
                self.imp_vc[i] = vc;
            }
        }
    }

    fn finish_velocities(&mut self, dt: f32) {
        for i in 0..self.count() {
            if self.state[i] != AWAKE {
                continue;
            }
            let mut v = (self.pos[i] - self.prev[i]) / dt;
            if !v.is_finite() || !self.pos[i].is_finite() {
                self.state[i] = INACTIVE;
                continue;
            }
            let vn_pre = self.imp_vn[i];
            if vn_pre < -REST_THRESHOLD {
                let n = self.imp_n[i];
                let vn = (v - self.imp_vc[i]).dot(n);
                let target = -REST_COLLIDER * vn_pre;
                if vn < target {
                    v += n * (target - vn);
                }
            }
            self.vel[i] = v.clamp_length_max(MAX_SPEED);
        }
        let hits = std::mem::take(&mut self.pair_hits);
        for &(i, j, n, vn_pre) in &hits {
            let (i, j) = (i as usize, j as usize);
            let vn = (self.vel[i] - self.vel[j]).dot(n);
            let target = -REST_BEAN * vn_pre;
            if vn < target {
                let dv = n * (target - vn) * 0.5;
                if self.state[i] == AWAKE {
                    self.vel[i] += dv;
                }
                if self.state[j] == AWAKE {
                    self.vel[j] -= dv;
                }
            }
        }
        self.pair_hits = hits;
        for i in 0..self.count() {
            if self.state[i] != AWAKE {
                continue;
            }
            let touching = self.contact[i] != Vec3::ZERO;
            if touching && self.vel[i].length() < SLEEP_SPEED {
                self.still[i] += 1;
                if self.still[i] > SLEEP_SUBSTEPS {
                    self.state[i] = ASLEEP;
                    self.vel[i] = Vec3::ZERO;
                    self.spin[i] = Vec3::ZERO;
                }
            } else {
                self.still[i] = 0;
            }
        }
    }

    /// Bean orientation for drawing: roll while moving, lie flat when slow.
    fn update_visuals(&mut self, dt: f32) {
        for i in 0..self.count() {
            if self.state[i] != AWAKE {
                continue;
            }
            let v = self.vel[i];
            let speed = v.length();
            let touching = self.contact[i] != Vec3::ZERO;
            if touching {
                let n = self.contact[i].normalize_or_zero();
                // Rolling: omega = n x v / r (damped so it does not whirr).
                self.spin[i] = n.cross(v) / self.radius[i] * 0.6;
            }
            let q = Quat::from_scaled_axis(self.spin[i] * dt) * self.rot[i];
            self.rot[i] = q.normalize();
            if touching && speed < 0.06 {
                let f = self.rot[i] * Vec3::X;
                let flat = Quat::from_rotation_y(f.z.atan2(f.x) * -1.0);
                self.rot[i] = self.rot[i].slerp(flat, (10.0 * dt).min(1.0));
            }
        }
    }

    /// Kinetic plus potential energy per unit mass of the active beans.
    #[cfg(test)]
    pub fn energy(&self) -> f32 {
        (0..self.count())
            .filter(|&i| self.state[i] != INACTIVE)
            .map(|i| 0.5 * self.vel[i].length_squared() + GRAVITY * (self.pos[i].y - FLOOR_Y))
            .sum()
    }

    pub fn report(&self) -> Report {
        let mut r = Report::default();
        for i in 0..self.count() {
            if self.state[i] == INACTIVE {
                continue;
            }
            r.active += 1;
            r.asleep += (self.state[i] == ASLEEP) as usize;
            let p = self.pos[i];
            let d = (p.x * p.x + p.z * p.z).sqrt();
            r.below_floor += (d < WALL_R && p.y < FLOOR_Y - 0.5 * self.radius[i]) as usize;
            r.outside_wall += (d > WALL_R + 0.001) as usize;
            r.in_box += self.boxes.iter().any(|b| b.contains(p)) as usize;
            let s = self.vel[i].length();
            r.max_speed = r.max_speed.max(s);
            r.kinetic += 0.5 * s * s;
        }
        r
    }
}

/// Deterministic jittered lattice of `count` positions filling the pan from
/// the floor up (used to seed beans already in the pan).
pub fn pan_lattice(count: usize, seed: impl Fn(usize) -> (f32, f32, f32)) -> Vec<Vec3> {
    let s = 2.0 * BEAN_R_MAX * 1.02;
    let reach = 0.37;
    let mut slots = Vec::new();
    let n = (reach / s).ceil() as i32;
    let mut layer = 0;
    while slots.len() < count {
        let y = FLOOR_Y + BEAN_R_MAX * 1.2 + layer as f32 * s;
        for ix in -n..=n {
            for iz in -n..=n {
                let p = Vec3::new(ix as f32 * s, y, iz as f32 * s);
                if p.x.hypot(p.z) < reach && p.x.hypot(p.z) > 0.06 {
                    slots.push(p);
                }
            }
        }
        layer += 1;
    }
    slots.truncate(count.max(1));
    slots
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let (a, b, _) = seed(i);
            p + Vec3::new((a - 0.5) * 0.0015, 0.0, (b - 0.5) * 0.0015)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim_with(points: &[Vec3]) -> Sim {
        let mut s = Sim::new(points.len(), |_| BEAN_R);
        for (i, p) in points.iter().enumerate() {
            s.activate(i, *p, Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY);
        }
        s
    }

    fn run(s: &mut Sim, secs: f32, phi: f32) {
        let dt = 1.0 / 64.0;
        for _ in 0..(secs / dt) as usize {
            s.step(dt, phi);
        }
    }

    #[test]
    fn bean_falls_bounces_and_rests_on_the_floor() {
        let mut s = sim_with(&[Vec3::new(0.2, FLOOR_Y + 0.3, 0.1)]);
        run(&mut s, 3.0, 0.0);
        let p = s.pos[0];
        assert!((p.y - (FLOOR_Y + BEAN_R)).abs() < 0.001, "y {}", p.y);
        assert!(s.vel[0].length() < 0.01);
        assert_eq!(s.state[0], ASLEEP);
    }

    #[test]
    fn heap_settles_inside_the_pan_without_tunnelling() {
        let pts = pan_lattice(600, |i| {
            ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract(), 0.0)
        });
        let lifted: Vec<Vec3> = pts.iter().map(|p| *p + Vec3::Y * 0.05).collect();
        let mut s = sim_with(&lifted);
        run(&mut s, 4.0, 0.0);
        let r = s.report();
        assert_eq!(r.below_floor, 0, "{r:?}");
        assert_eq!(r.outside_wall, 0, "{r:?}");
        assert_eq!(r.in_box, 0, "{r:?}");
        assert!(r.max_speed < 0.2, "{r:?}");
        assert!(r.asleep > r.active * 8 / 10, "mostly asleep: {r:?}");
    }

    #[test]
    fn energy_does_not_grow_at_rest() {
        let pts = pan_lattice(400, |i| {
            ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract(), 0.0)
        });
        let mut s = sim_with(&pts);
        run(&mut s, 5.0, 0.0);
        let e0 = s.energy();
        let mut worst = 0.0f32;
        for _ in 0..200 {
            s.step(1.0 / 64.0, 0.0);
            worst = worst.max(s.energy() - e0);
        }
        // Total energy of 400 beans is ~ tens of J/kg; allow a hair of noise.
        assert!(worst < 0.02 * e0.abs().max(1.0), "e0 {e0}, rose by {worst}");
    }

    #[test]
    fn moving_arm_pushes_beans_and_none_end_inside_it() {
        let pts = pan_lattice(500, |i| {
            ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract(), 0.0)
        });
        let mut s = sim_with(&pts);
        run(&mut s, 3.0, 0.0);
        let before = s.pos.clone();
        let dt = 1.0 / 64.0;
        let mut phi = 0.0;
        for _ in 0..(4.0 / dt) as usize {
            phi += 0.9 * dt;
            s.step(dt, phi);
            let r = s.report();
            assert_eq!(r.in_box, 0, "bean inside an arm at phi {phi}: {r:?}");
            assert_eq!(r.below_floor, 0);
            assert_eq!(r.outside_wall, 0);
        }
        let moved = (0..500)
            .filter(|&i| s.pos[i].distance(before[i]) > 0.02)
            .count();
        assert!(moved > 150, "arms stirred only {moved} beans");
    }

    #[test]
    fn fast_drop_onto_a_sleeper_wakes_it_and_stays_finite() {
        let mut s = sim_with(&[
            Vec3::new(0.2, FLOOR_Y + 0.009, 0.0),
            Vec3::new(0.2, FLOOR_Y + 0.5, 0.0),
        ]);
        run(&mut s, 2.0, 0.0);
        assert!(s.pos.iter().all(|p| p.is_finite()));
        let r = s.report();
        assert_eq!(r.below_floor, 0);
        assert!(
            (s.pos[1].y - s.pos[0].y - 0.018).abs() < 0.004,
            "stacked {:?}",
            s.pos
        );
    }
}
