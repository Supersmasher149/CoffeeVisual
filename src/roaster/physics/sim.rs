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

/// Contacts found for one bean: each is a push-out `Contact` and the velocity
/// of the collider at that point (zero for fixed parts).
pub struct Hits {
    pub items: [(Contact, Vec3); 12],
    /// Friction coefficient of each contact's collider.
    mu: [f32; 12],
    pub n: usize,
}

impl Hits {
    pub fn new() -> Self {
        let blank = Contact {
            normal: Vec3::Y,
            depth: 0.0,
        };
        Self {
            items: [(blank, Vec3::ZERO); 12],
            mu: [MU_COLLIDER; 12],
            n: 0,
        }
    }
    pub fn push(&mut self, c: Option<Contact>, vc: Vec3) {
        self.push_mu(c, vc, MU_COLLIDER);
    }
    /// Like `push`, for a collider with its own friction coefficient.
    pub fn push_mu(&mut self, c: Option<Contact>, vc: Vec3, mu: f32) {
        if let Some(c) = c
            && self.n < self.items.len()
        {
            self.items[self.n] = (c, vc);
            self.mu[self.n] = mu;
            self.n += 1;
        }
    }
    pub fn as_slice(&self) -> &[(Contact, Vec3)] {
        &self.items[..self.n]
    }
}

/// Where a bean is relative to the vessel it lives in (for the stability
/// report).
#[derive(Clone, Copy, Debug, Default)]
pub struct Audit {
    /// Centre more than half a radius under the floor / gate.
    pub below_floor: bool,
    /// Centre outside the wall.
    pub outside_wall: bool,
    /// Centre inside a moving part (arm, blade, gate plate).
    pub in_moving: bool,
}

/// The vessel a [`Sim`] fills: fixed walls and floor, plus one moving part
/// driven by a single number (the agitator's angle, the gate's slide).
pub trait Scene {
    fn gravity(&self) -> f32 {
        9.81
    }
    /// Box that holds the spatial grid (points outside are clamped into it).
    fn bounds(&self) -> (Vec3, Vec3);
    /// Current value of the moving part's driver; NaN before the first move.
    fn value(&self) -> f32;
    /// Moves the part to `u` over `dt` seconds (the first call just jumps).
    fn move_to(&mut self, u: f32, dt: f32);
    /// Beans above this height cannot touch the moving part.
    fn moving_top(&self) -> f32;
    fn static_contacts(&self, p: Vec3, r: f32, out: &mut Hits);
    fn moving_contacts(&self, p: Vec3, r: f32, out: &mut Hits);
    /// A bean here has left the vessel for good (it is then deactivated).
    fn exits(&self, _p: Vec3) -> bool {
        false
    }
    fn audit(&self, p: Vec3, r: f32) -> Audit;
}

pub const SUBSTEPS: usize = 4;
pub const ITERS: usize = 2;
/// Linear air/bulk damping (1/s).
const DAMPING: f32 = 0.25;
const REST_COLLIDER: f32 = 0.35;
const REST_BEAN: f32 = 0.2;
/// Closing speed below which nothing bounces.
const REST_THRESHOLD: f32 = 0.25;
const MU_BEAN: f32 = 0.5;
/// Friction of the floor, hub and agitator steel.
pub const MU_COLLIDER: f32 = 0.6;
/// Friction of the pan wall: polished steel, so beans slide along it.
pub const MU_WALL: f32 = 0.08;
/// Largest single position correction, to keep fresh overlaps gentle.
const MAX_PUSH: f32 = 0.0025;
/// Pairs this close (beyond touching) are kept in the contact list.
const PAIR_MARGIN: f32 = 0.003;
const MAX_SPEED: f32 = 6.0;
/// A bean may move at most this many radii in one sub-step before its path is
/// swept for contacts (it would otherwise skip a bar or the gate plate).
const SWEEP_RADII: f32 = 0.6;
/// How far from a moving part a sleeper is still woken by it.
const WAKE_MARGIN: f32 = 0.002;
const SLEEP_SPEED: f32 = 0.03;
const SLEEP_SUBSTEPS: u16 = 40;
const WAKE_SPEED: f32 = 0.12;

pub const INACTIVE: u8 = 0;
pub const AWAKE: u8 = 1;
pub const ASLEEP: u8 = 2;

pub struct Sim<S: Scene> {
    pub scene: S,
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
    /// Bean pairs close enough to touch this sub-step (at least one awake).
    pairs: Vec<(u32, u32)>,
    pub time: f32,
    /// Beans that left through the scene's exit since the last reset.
    pub exited: usize,
    /// Last position each bean was known to be finite and sane at.
    safe: Vec<Vec3>,
    /// Beans reset because their position or velocity went NaN or infinite.
    pub nonfinite: usize,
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
    /// Beans reset so far because of a NaN or infinite position or velocity.
    pub nonfinite: usize,
    pub max_speed: f32,
    /// Kinetic energy per unit mass, summed.
    pub kinetic: f32,
}

impl<S: Scene> Sim<S> {
    pub fn new(scene: S, n: usize, radius: impl Fn(usize) -> f32) -> Self {
        let radius: Vec<f32> = (0..n).map(radius).collect();
        let cell = 2.0 * radius.iter().copied().fold(0.0, f32::max).max(0.002);
        let (lo, hi) = scene.bounds();
        Self {
            scene,
            pos: vec![Vec3::ZERO; n],
            prev: vec![Vec3::ZERO; n],
            vel: vec![Vec3::ZERO; n],
            radius,
            state: vec![INACTIVE; n],
            still: vec![0; n],
            rot: vec![Quat::IDENTITY; n],
            spin: vec![Vec3::ZERO; n],
            contact: vec![Vec3::ZERO; n],
            imp_n: vec![Vec3::ZERO; n],
            imp_vn: vec![0.0; n],
            imp_vc: vec![Vec3::ZERO; n],
            pair_hits: Vec::new(),
            grid: Grid::new(lo, hi, cell),
            pairs: Vec::new(),
            time: 0.0,
            exited: 0,
            safe: vec![Vec3::ZERO; n],
            nonfinite: 0,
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
        self.safe[i] = pos;
        self.vel[i] = vel;
        self.spin[i] = spin;
        self.rot[i] = rot;
        self.state[i] = AWAKE;
        self.still[i] = 0;
    }

    /// Puts bean `i` at rest at `pos` (asleep, no velocity).
    pub fn rest(&mut self, i: usize, pos: Vec3, rot: Quat) {
        self.activate(i, pos, Vec3::ZERO, Vec3::ZERO, rot);
        self.state[i] = ASLEEP;
    }

    /// Number of beans currently awake.
    pub fn awake(&self) -> usize {
        self.state.iter().filter(|&&s| s == AWAKE).count()
    }

    /// Advances by `dt` seconds with the moving part driven to `u` (the
    /// agitator's angle, the gate's slide).
    pub fn step(&mut self, dt: f32, u: f32) {
        let sub = dt / SUBSTEPS as f32;
        if self.scene.value().is_nan() {
            self.scene.move_to(u, sub);
        }
        let u0 = self.scene.value();
        for k in 1..=SUBSTEPS {
            self.scene
                .move_to(u0 + (u - u0) * k as f32 / SUBSTEPS as f32, sub);
            self.substep(sub);
        }
        self.update_visuals(dt);
        self.time += dt;
    }

    fn substep(&mut self, dt: f32) {
        let n = self.count();
        let g = self.scene.gravity();
        for i in 0..n {
            match self.state[i] {
                AWAKE => {
                    let v = &mut self.vel[i];
                    v.y -= g * dt;
                    *v *= 1.0 - DAMPING * dt;
                    self.prev[i] = self.pos[i];
                    self.pos[i] += *v * dt;
                    if !self.pos[i].is_finite() || !self.vel[i].is_finite() {
                        self.recover(i);
                    } else if self.pos[i].distance_squared(self.prev[i])
                        > (SWEEP_RADII * self.radius[i]).powi(2)
                    {
                        self.sweep(i);
                    }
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
        self.find_pairs(dt);
        for it in 0..ITERS {
            self.solve_pairs(it == 0);
            // The pan is a hard limit: it is projected last so that crowding
            // against the arms can never push a bean through the wall.
            self.solve_colliders(it == 0, dt, true);
            self.solve_colliders(it == 0, dt, false);
        }
        self.finish_velocities(dt);
    }

    /// Puts a bean whose state went NaN or infinite back where it was last
    /// sane, at rest, and counts it (the first one is logged).
    fn recover(&mut self, i: usize) {
        static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("physics: bean {i} went NaN or infinite; reset to its last good position");
        }
        self.nonfinite += 1;
        let p = if self.safe[i].is_finite() {
            self.safe[i]
        } else {
            Vec3::ZERO
        };
        self.pos[i] = p;
        self.prev[i] = p;
        self.vel[i] = Vec3::ZERO;
        self.spin[i] = Vec3::ZERO;
        self.contact[i] = Vec3::ZERO;
        self.still[i] = 0;
    }

    /// Swept collision for a fast bean: walks the path of this sub-step in
    /// steps of half a radius and stops at the first point that touches a
    /// collider, so the push-out acts there instead of on the far side.
    fn sweep(&mut self, i: usize) {
        let (from, to, r) = (self.prev[i], self.pos[i], self.radius[i]);
        let steps = ((to - from).length() / (0.5 * r)).ceil().max(2.0) as usize;
        let top = self.scene.moving_top();
        let mut hits = Hits::new();
        for k in 1..steps {
            let p = from.lerp(to, k as f32 / steps as f32);
            hits.n = 0;
            self.scene.static_contacts(p, r, &mut hits);
            if p.y <= top {
                self.scene.moving_contacts(p, r, &mut hits);
            }
            if hits.n > 0 {
                self.pos[i] = p;
                return;
            }
        }
    }

    fn wake(&mut self, i: usize) {
        self.state[i] = AWAKE;
        self.still[i] = 0;
        self.prev[i] = self.pos[i];
    }

    /// Lists the pairs that overlap or nearly do, once per sub-step, so the
    /// projection rounds only walk real contacts instead of every neighbour
    /// the grid offers.
    fn find_pairs(&mut self, dt: f32) {
        let mut pairs = std::mem::take(&mut self.pairs);
        pairs.clear();
        let mut woken: Vec<u32> = Vec::new();
        let (pos, prev, radius, state) = (&self.pos, &self.prev, &self.radius, &self.state);
        let wake_step = WAKE_SPEED * dt;
        self.grid.for_each_pair(|a, b| {
            let (i, j) = (a as usize, b as usize);
            let (si, sj) = (state[i], state[j]);
            if si == ASLEEP && sj == ASLEEP {
                return;
            }
            let reach = radius[i] + radius[j] + PAIR_MARGIN;
            if pos[i].distance_squared(pos[j]) >= reach * reach {
                return;
            }
            // A sleeper wakes as soon as a close neighbour is really moving,
            // so a pile never hangs in the air when its support falls away.
            if si == ASLEEP && (pos[j] - prev[j]).length_squared() > wake_step * wake_step {
                woken.push(a);
            } else if sj == ASLEEP && (pos[i] - prev[i]).length_squared() > wake_step * wake_step {
                woken.push(b);
            }
            pairs.push((a, b));
        });
        for i in woken {
            self.wake(i as usize);
        }
        self.pairs = pairs;
    }

    fn solve_pairs(&mut self, first: bool) {
        let pairs = std::mem::take(&mut self.pairs);
        for &(i, j) in &pairs {
            self.pair(i as usize, j as usize, first);
        }
        self.pairs = pairs;
    }

    fn pair(&mut self, i: usize, j: usize, first: bool) {
        if self.state[i] == ASLEEP && self.state[j] == ASLEEP {
            return;
        }
        let d = self.pos[i] - self.pos[j];
        let min = self.radius[i] + self.radius[j];
        let d2 = d.length_squared();
        // Written so that a NaN distance also skips the pair.
        if d2 >= min * min || d2.is_nan() {
            return;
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

    fn solve_colliders(&mut self, first: bool, dt: f32, moving: bool) {
        let top = self.scene.moving_top();
        let mut hits = Hits::new();
        for i in 0..self.count() {
            let state = self.state[i];
            if state == INACTIVE {
                continue;
            }
            let r = self.radius[i];
            if !moving {
                if state != AWAKE {
                    continue;
                }
                hits.n = 0;
                self.scene.static_contacts(self.pos[i], r, &mut hits);
                for (k, &(c, vc)) in hits.as_slice().iter().enumerate() {
                    self.apply(i, c, vc, hits.mu[k], first, dt);
                }
                continue;
            }
            if self.pos[i].y > top {
                continue;
            }
            if state == ASLEEP {
                // A sleeper wakes when a moving part touches (or is about to
                // leave) it; a part that stands still leaves it alone.
                hits.n = 0;
                self.scene
                    .moving_contacts(self.pos[i], r + WAKE_MARGIN, &mut hits);
                if hits.as_slice().iter().any(|h| h.1.length_squared() > 1e-8) {
                    self.wake(i);
                } else {
                    continue;
                }
            }
            hits.n = 0;
            self.scene.moving_contacts(self.pos[i], r, &mut hits);
            for (k, &(c, vc)) in hits.as_slice().iter().enumerate() {
                self.apply(i, c, vc, hits.mu[k], first, dt);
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
                self.recover(i);
                continue;
            }
            self.safe[i] = self.pos[i];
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
            if self.scene.exits(self.pos[i]) {
                self.state[i] = INACTIVE;
                self.exited += 1;
            }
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
                let flat = Quat::from_rotation_y(-f.z.atan2(f.x));
                self.rot[i] = self.rot[i].slerp(flat, (10.0 * dt).min(1.0));
            }
        }
    }

    /// Kinetic plus potential energy per unit mass of the active beans.
    #[cfg(test)]
    pub fn energy(&self) -> f32 {
        (0..self.count())
            .filter(|&i| self.state[i] != INACTIVE)
            .map(|i| 0.5 * self.vel[i].length_squared() + self.scene.gravity() * self.pos[i].y)
            .sum()
    }

    pub fn report(&self) -> Report {
        let mut r = Report {
            nonfinite: self.nonfinite,
            ..Report::default()
        };
        for i in 0..self.count() {
            if self.state[i] == INACTIVE {
                continue;
            }
            r.active += 1;
            r.asleep += (self.state[i] == ASLEEP) as usize;
            let a = self.scene.audit(self.pos[i], self.radius[i]);
            r.below_floor += a.below_floor as usize;
            r.outside_wall += a.outside_wall as usize;
            r.in_box += a.in_moving as usize;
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
    use super::super::pan::PanScene;
    use super::*;

    fn sim_with(points: &[Vec3]) -> Sim<PanScene> {
        let mut s = Sim::new(PanScene::new(), points.len(), |_| BEAN_R);
        for (i, p) in points.iter().enumerate() {
            s.activate(i, *p, Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY);
        }
        s
    }

    fn run(s: &mut Sim<PanScene>, secs: f32, phi: f32) {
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

    #[test]
    fn a_nan_bean_is_reset_counted_and_leaves_its_neighbours_alone() {
        let mut s = sim_with(&[
            Vec3::new(0.2, FLOOR_Y + 0.1, 0.0),
            Vec3::new(0.2, FLOOR_Y + 0.1, 0.012),
        ]);
        run(&mut s, 0.1, 0.0);
        s.vel[0] = Vec3::new(f32::NAN, 0.0, 0.0);
        s.pos[1].x = f32::INFINITY;
        run(&mut s, 1.0, 0.0);
        assert!(s.pos.iter().all(|p| p.is_finite()));
        assert!(s.vel.iter().all(|v| v.is_finite()));
        assert_eq!(s.report().nonfinite, 2);
        assert!(s.state.iter().all(|&st| st != INACTIVE));
    }

    #[test]
    #[ignore]
    fn bench_cool_step_cost() {
        for n in [3000usize, 5000] {
            let pts = pan_lattice(n, |i| {
                ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract(), 0.0)
            });
            let mut s = sim_with(&pts);
            let dt = 1.0 / 64.0;
            let mut phi = 0.0;
            for _ in 0..128 {
                phi += 0.9 * dt;
                s.step(dt, phi);
            }
            let t0 = std::time::Instant::now();
            let steps = 256;
            for _ in 0..steps {
                phi += 0.9 * dt;
                s.step(dt, phi);
            }
            let r = s.report();
            println!(
                "BENCHSIM n={n} ms/step={:.2} awake={} asleep={}",
                t0.elapsed().as_secs_f64() * 1000.0 / steps as f64,
                r.active - r.asleep,
                r.asleep
            );
        }
    }
}
