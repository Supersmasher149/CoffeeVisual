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
use bevy::tasks::{ComputeTaskPool, TaskPool};

/// Wall clock in ns (test builds: for the stage timings).
#[cfg(test)]
pub fn cpu_ns() -> u128 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos()
}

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
pub trait Scene: Sync {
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

/// One active bean during a sub-step's contact solving. The active beans are
/// copied into an array in grid-cell order (index = slot), so the passes walk
/// neighbouring memory and can be split into z-slabs that run in parallel.
#[derive(Clone, Copy)]
struct Body {
    pos: Vec3,
    prev: Vec3,
    vel: Vec3,
    contact: Vec3,
    imp_n: Vec3,
    imp_vc: Vec3,
    r: f32,
    imp_vn: f32,
    state: u8,
    /// Woken during this sub-step's solving (written back to the bean arrays).
    woke: bool,
}

/// A pair hit that bounces in `finish_velocities` (slots, then bean ids).
type PairHit = (u32, u32, Vec3, f32);

/// Beans below this count are solved on one thread.
const PAR_MIN: usize = 1500;
/// Slabs the beans are split into when solving in parallel. Fixed (not the
/// thread count) so the result does not depend on the machine.
const SLABS: usize = 8;

/// A run of z planes of the grid and the slots in it.
#[derive(Clone, Copy)]
struct Slab {
    z0: usize,
    z1: usize,
    lo: usize,
    hi: usize,
}

/// What one slab produces while pairs are found and solved.
#[derive(Default)]
struct SlabOut {
    /// Pairs with both beans inside the slab.
    inner: Vec<(u32, u32)>,
    /// Pairs reaching into the next slab (solved afterwards, in order).
    cross: Vec<(u32, u32)>,
    woken: Vec<u32>,
    hits: Vec<PairHit>,
}

/// Runs `f` on every item, on the compute pool when there is more than one.
fn par_each<T: Send, R: Send + 'static>(
    items: impl IntoIterator<Item = T>,
    f: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    let mut items: Vec<T> = items.into_iter().collect();
    if items.len() <= 1 {
        return items.drain(..).map(&f).collect();
    }
    let f = &f;
    ComputeTaskPool::get_or_init(TaskPool::default).scope(|s| {
        for it in items {
            s.spawn(async move { f(it) });
        }
    })
}

fn wake_body(b: &mut Body) {
    b.state = AWAKE;
    b.prev = b.pos;
    b.woke = true;
}

fn solve_pair(
    bodies: &mut [Body],
    base: u32,
    i: usize,
    j: usize,
    first: bool,
    hits: &mut Vec<PairHit>,
) {
    let (si, sj) = (bodies[i].state, bodies[j].state);
    if si == ASLEEP && sj == ASLEEP {
        return;
    }
    let (ppi, ppj) = (bodies[i].pos, bodies[j].pos);
    let d = ppi - ppj;
    let min = bodies[i].r + bodies[j].r;
    let d2 = d.length_squared();
    // Written so that a NaN distance also skips the pair.
    if d2 >= min * min || d2.is_nan() {
        return;
    }
    let (wi, wj) = (
        if si == ASLEEP { 0.0 } else { 1.0 },
        if sj == ASLEEP { 0.0 } else { 1.0 },
    );
    let dist = d2.sqrt();
    let n = if dist > 1e-7 { d / dist } else { Vec3::Y };
    let depth = (min - dist).min(MAX_PUSH);
    let total = wi + wj;
    let (mut pi, mut pj) = (
        ppi + n * depth * (wi / total),
        ppj - n * depth * (wj / total),
    );
    // Position-level friction on the relative tangential motion.
    let rel = (pi - bodies[i].prev) - (pj - bodies[j].prev);
    let tang = rel - n * rel.dot(n);
    let mag = tang.length();
    if mag > 1e-9 {
        let t = tang * (MU_BEAN * depth / mag).min(1.0);
        pi -= t * (wi / total);
        pj += t * (wj / total);
    }
    bodies[i].pos = pi;
    bodies[i].contact += n;
    bodies[j].pos = pj;
    bodies[j].contact -= n;
    if first {
        let vn = (bodies[i].vel - bodies[j].vel).dot(n);
        if vn < -REST_THRESHOLD {
            hits.push((base + i as u32, base + j as u32, n, vn));
        }
    }
}

/// Resolve one bean-collider contact; `vc` is the collider's velocity.
fn apply_contact(b: &mut Body, c: Contact, vc: Vec3, mu: f32, first: bool, dt: f32) {
    let depth = c.depth.min(MAX_PUSH * 2.0);
    b.pos += c.normal * depth;
    let rel = b.pos - b.prev - vc * dt;
    let tang = rel - c.normal * rel.dot(c.normal);
    let mag = tang.length();
    if mag > 1e-9 {
        b.pos -= tang * (mu * depth / mag).min(1.0);
    }
    b.contact += c.normal;
    if first {
        let vn = (b.vel - vc).dot(c.normal);
        if vn < b.imp_vn {
            b.imp_vn = vn;
            b.imp_n = c.normal;
            b.imp_vc = vc;
        }
    }
}

/// Bean-collider projection for the beans of one slab: the moving part
/// first, then the fixed pan, which is the hard limit and so goes last.
fn solve_colliders<S: Scene>(scene: &S, bodies: &mut [Body], first: bool, dt: f32) {
    let top = scene.moving_top();
    let mut hits = Hits::new();
    for b in bodies.iter_mut() {
        if b.state == INACTIVE {
            continue;
        }
        let r = b.r;
        if b.pos.y <= top {
            let mut go = true;
            if b.state == ASLEEP {
                // A sleeper wakes when a moving part touches (or is about to
                // leave) it; a part that stands still leaves it alone.
                hits.n = 0;
                scene.moving_contacts(b.pos, r + WAKE_MARGIN, &mut hits);
                if hits.as_slice().iter().any(|h| h.1.length_squared() > 1e-8) {
                    wake_body(b);
                } else {
                    go = false;
                }
            }
            if go {
                hits.n = 0;
                scene.moving_contacts(b.pos, r, &mut hits);
                for (k, &(c, vc)) in hits.as_slice().iter().enumerate() {
                    apply_contact(b, c, vc, hits.mu[k], first, dt);
                }
            }
        }
        if b.state == AWAKE {
            hits.n = 0;
            scene.static_contacts(b.pos, r, &mut hits);
            for (k, &(c, vc)) in hits.as_slice().iter().enumerate() {
                apply_contact(b, c, vc, hits.mu[k], first, dt);
            }
        }
    }
}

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
    pair_hits: Vec<PairHit>,
    grid: Grid,
    bodies: Vec<Body>,
    /// Position and radius of each slot, packed for the pair search.
    cand: Vec<Vec4>,
    cand_state: Vec<u8>,
    slabs: Vec<Slab>,
    outs: Vec<SlabOut>,
    /// Pairs that cross slabs, in solving order.
    cross: Vec<(u32, u32)>,
    pub time: f32,
    /// Beans that left through the scene's exit since the last reset.
    pub exited: usize,
    /// Last position each bean was known to be finite and sane at.
    safe: Vec<Vec3>,
    /// Beans reset because their position or velocity went NaN or infinite.
    pub nonfinite: usize,
    /// Per-stage wall time of `substep` (test builds only).
    #[cfg(test)]
    pub stage_ns: [u128; 6],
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
            bodies: Vec::new(),
            cand: Vec::new(),
            cand_state: Vec::new(),
            slabs: Vec::new(),
            outs: Vec::new(),
            cross: Vec::new(),
            time: 0.0,
            exited: 0,
            safe: vec![Vec3::ZERO; n],
            nonfinite: 0,
            #[cfg(test)]
            stage_ns: [0; 6],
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

    #[cfg_attr(test, allow(unused_assignments))]
    fn substep(&mut self, dt: f32) {
        let n = self.count();
        let g = self.scene.gravity();
        #[cfg(test)]
        let mut t = cpu_ns();
        #[cfg(test)]
        macro_rules! lap {
            ($k:expr) => {{
                let now = cpu_ns();
                self.stage_ns[$k] += now - t;
                t = now;
            }};
        }
        #[cfg(not(test))]
        macro_rules! lap {
            ($k:expr) => {};
        }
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
        }
        lap!(0);
        self.pair_hits.clear();
        let state = &self.state;
        self.grid.rebuild(&self.pos, |i| state[i] != INACTIVE);
        lap!(1);
        self.gather();
        lap!(4);
        self.find_pairs(dt);
        lap!(2);
        for it in 0..ITERS {
            self.solve_round(it == 0, dt);
            lap!(3);
        }
        self.scatter();
        self.finish_velocities(dt);
        lap!(5);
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

    /// Copies the active beans into slot order and splits them into slabs.
    fn gather(&mut self) {
        let n = self.grid.ids().len();
        // Slabs of about equal bean count, cut at z planes.
        let planes = self.grid.planes();
        let want = if n >= PAR_MIN { SLABS } else { 1 };
        self.slabs.clear();
        let mut z0 = 0;
        for k in 1..=want {
            let mut z1 = z0;
            if k == want {
                z1 = planes;
            } else {
                while z1 < planes && self.grid.plane_start(z1) < n * k / want {
                    z1 += 1;
                }
            }
            if z1 > z0 {
                self.slabs.push(Slab {
                    z0,
                    z1,
                    lo: self.grid.plane_start(z0),
                    hi: self.grid.plane_start(z1),
                });
                z0 = z1;
            }
        }
        let blank = Body {
            pos: Vec3::ZERO,
            prev: Vec3::ZERO,
            vel: Vec3::ZERO,
            contact: Vec3::ZERO,
            imp_n: Vec3::ZERO,
            imp_vc: Vec3::ZERO,
            r: 0.0,
            imp_vn: 0.0,
            state: INACTIVE,
            woke: false,
        };
        self.bodies.clear();
        self.bodies.resize(n, blank);
        self.cand.clear();
        self.cand.resize(n, Vec4::ZERO);
        self.cand_state.clear();
        self.cand_state.resize(n, 0);
        let (pos, prev, vel, radius, state) =
            (&self.pos, &self.prev, &self.vel, &self.radius, &self.state);
        let order = self.grid.ids();
        let jobs = Self::slab_slices(&self.slabs, &mut self.bodies)
            .into_iter()
            .zip(Self::slab_slices(&self.slabs, &mut self.cand))
            .zip(Self::slab_slices(&self.slabs, &mut self.cand_state))
            .zip(&self.slabs);
        par_each(jobs, |(((bodies, cand), cstate), slab)| {
            for (k, b) in bodies.iter_mut().enumerate() {
                let i = order[slab.lo + k] as usize;
                *b = Body {
                    pos: pos[i],
                    prev: prev[i],
                    vel: vel[i],
                    r: radius[i],
                    state: state[i],
                    ..blank
                };
                cand[k] = pos[i].extend(radius[i]);
                cstate[k] = state[i];
            }
        });
        if self.outs.len() < self.slabs.len() {
            self.outs.resize_with(self.slabs.len(), SlabOut::default);
        }
    }

    /// Writes the solved positions and contact data back by bean id.
    fn scatter(&mut self) {
        let order = self.grid.ids();
        for (b, &id) in self.bodies.iter().zip(order) {
            let i = id as usize;
            self.pos[i] = b.pos;
            self.contact[i] = b.contact;
            self.imp_vn[i] = b.imp_vn;
            if b.imp_vn < 0.0 {
                self.imp_n[i] = b.imp_n;
                self.imp_vc[i] = b.imp_vc;
            }
            if b.woke {
                self.state[i] = AWAKE;
                self.still[i] = 0;
                self.prev[i] = b.pos;
            }
        }
    }

    /// Lists the pairs that overlap or nearly do, once per sub-step, so the
    /// projection rounds only walk real contacts instead of every neighbour
    /// the grid offers. Pairs are slots; one list per slab, so slabs can be
    /// searched and later solved in parallel.
    fn find_pairs(&mut self, dt: f32) {
        let wake_step2 = (WAKE_SPEED * dt) * (WAKE_SPEED * dt);
        let (grid, cand, cand_state, bodies) =
            (&self.grid, &self.cand, &self.cand_state, &self.bodies);
        let jobs = self.slabs.iter().zip(self.outs.iter_mut());
        par_each(jobs, |(slab, out)| {
            out.inner.clear();
            out.cross.clear();
            out.woken.clear();
            let hi = slab.hi as u32;
            grid.for_each_slot_pair(slab.z0, slab.z1, |a, b| {
                let (i, j) = (a as usize, b as usize);
                let (si, sj) = (cand_state[i], cand_state[j]);
                if si == ASLEEP && sj == ASLEEP {
                    return;
                }
                let (ci, cj) = (cand[i], cand[j]);
                let reach = ci.w + cj.w + PAIR_MARGIN;
                if (ci - cj).truncate().length_squared() >= reach * reach {
                    return;
                }
                // A sleeper wakes as soon as a close neighbour is really
                // moving, so a pile never hangs in the air when its support
                // falls away.
                let moving =
                    |k: usize| (bodies[k].pos - bodies[k].prev).length_squared() > wake_step2;
                if si == ASLEEP && moving(j) {
                    out.woken.push(a);
                } else if sj == ASLEEP && moving(i) {
                    out.woken.push(b);
                }
                if b < hi {
                    out.inner.push((a, b));
                } else {
                    out.cross.push((a, b));
                }
            });
        });
        self.cross.clear();
        for out in &mut self.outs[..self.slabs.len()] {
            for &k in &out.woken {
                wake_body(&mut self.bodies[k as usize]);
            }
            self.cross.extend_from_slice(&out.cross);
        }
    }

    /// Splits the bodies into one mutable slice per slab.
    fn slab_slices<'a, T>(slabs: &[Slab], mut rest: &'a mut [T]) -> Vec<&'a mut [T]> {
        let mut out = Vec::with_capacity(slabs.len());
        for s in slabs {
            let (head, tail) = rest.split_at_mut(s.hi - s.lo);
            out.push(head);
            rest = tail;
        }
        out
    }

    /// One projection round: bean-bean pairs, then the colliders.
    fn solve_round(&mut self, first: bool, dt: f32) {
        // Pairs between slabs first, in order, on one thread. They are few.
        let mut cross_hits = Vec::new();
        for &(a, b) in &self.cross {
            solve_pair(
                &mut self.bodies,
                0,
                a as usize,
                b as usize,
                first,
                &mut cross_hits,
            );
        }
        // Then each slab on its own: its inner pairs, and then its beans
        // against the colliders (the pan is a hard limit, so it goes last
        // and crowding against the arms can never push a bean through it).
        let scene = &self.scene;
        let slabs = &self.slabs;
        let jobs = Self::slab_slices(slabs, &mut self.bodies)
            .into_iter()
            .zip(slabs.iter().zip(self.outs.iter_mut()));
        par_each(jobs, |(bodies, (slab, out))| {
            out.hits.clear();
            let base = slab.lo as u32;
            for &(a, b) in &out.inner {
                solve_pair(
                    bodies,
                    base,
                    (a - base) as usize,
                    (b - base) as usize,
                    first,
                    &mut out.hits,
                );
            }
            solve_colliders(scene, bodies, first, dt);
        });
        if first {
            let order = self.grid.ids();
            self.pair_hits.clear();
            let all = self.outs[..self.slabs.len()]
                .iter()
                .flat_map(|o| o.hits.iter())
                .chain(cross_hits.iter());
            for &(a, b, n, vn) in all {
                self.pair_hits
                    .push((order[a as usize], order[b as usize], n, vn));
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
            s.stage_ns = [0; 6];
            let t0 = cpu_ns();
            let steps = 256;
            let mut each = Vec::new();
            for _ in 0..steps {
                phi += 0.9 * dt;
                let a = cpu_ns();
                s.step(dt, phi);
                each.push((cpu_ns() - a) as f64 / 1e6);
            }
            each.sort_by(f64::total_cmp);
            println!(
                "STEPMS median={:.2} min={:.2} p90={:.2}",
                each[steps / 2],
                each[0],
                each[steps * 9 / 10]
            );
            let r = s.report();
            let st: Vec<String> = s
                .stage_ns
                .iter()
                .map(|x| format!("{:.3}", *x as f64 / 1e6 / steps as f64))
                .collect();
            println!(
                "STAGES move,grid,pairs,rounds,gather,finish ms/step (rounds = bean-bean + colliders): {st:?}"
            );
            println!(
                "BENCHSIM n={n} ms/step={:.2} awake={} asleep={}",
                (cpu_ns() - t0) as f64 / 1e6 / steps as f64,
                r.active - r.asleep,
                r.asleep
            );
        }
    }
}
