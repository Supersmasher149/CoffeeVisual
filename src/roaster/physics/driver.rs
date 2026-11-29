//! The bean physics as one ECS-free object: it owns the hopper and pan
//! simulations, decides which one the cycle phase calls for, feeds beans into
//! the pan as they leave the discharge door, and publishes world-space poses
//! for the renderer (with the previous tick's, for interpolation).
//!
//! Being plain data it can be driven headless by the tests.

use super::geometry::{BEAN_R, PAN_CENTRE_Z};
use super::hopper::{AXIS_Z, HopperScene, HopperSim, pile_radius, pile_slots};
use super::pan::{PanScene, PanSim};
use super::sim::{ASLEEP, INACTIVE, Report, Scene, pan_lattice};
use super::{POUR_RATE, POUR_START, door_state, pour_clock_at};
use crate::roaster::cycle::{RoastPhase, hash01};
use bevy::prelude::*;

/// Gravity inside the hopper (m/s^2).
pub const HOPPER_GRAVITY: f32 = 9.81;
/// The bean mesh is flatter than the sphere, so it sits this far lower.
const SINK: f32 = 0.0025;
/// Fixed step used to settle the starting pile.
const SETTLE_DT: f32 = 1.0 / 64.0;
const SETTLE_STEPS: usize = 120;
/// Most beans that enter the pan in one fixed step (the pour's own rate).
const MAX_POUR_PER_STEP: usize = (POUR_RATE / 64.0) as usize + 3;
/// A pose that jumps further than this in one tick is a teleport.
const TELEPORT: f32 = 0.15;

/// Inputs of one fixed step.
#[derive(Clone, Copy, Debug)]
pub struct Tick {
    pub phase: RoastPhase,
    /// Simulated seconds since the phase began.
    pub elapsed: f32,
    /// Agitator's total turned angle.
    pub agitator: f32,
    /// Hopper gate progress, 0 shut .. 1 open.
    pub gate: f32,
    pub dt: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    Hopper,
    Pan,
    Hidden,
}

fn scene_for(phase: RoastPhase) -> Where {
    match phase {
        RoastPhase::Idle | RoastPhase::Preheat | RoastPhase::Charge => Where::Hopper,
        RoastPhase::Roast => Where::Hidden,
        RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done => Where::Pan,
    }
}

pub struct Driver {
    hopper: HopperSim,
    pan: PanSim,
    /// Bean ids in the order they leave the discharge door.
    order: Vec<u32>,
    yaw: Vec<f32>,
    /// The settled starting pile, in the hopper frame.
    rest: Vec<(Vec3, Quat)>,
    cursor: usize,
    at: Where,
    last_phase: RoastPhase,
    last_elapsed: f32,
    /// After a reset the gate is ignored until it has been seen shut.
    gate_lock: bool,
    all_snap: bool,
    // Published poses, world space.
    pos: Vec<Vec3>,
    rot: Vec<Quat>,
    visible: Vec<bool>,
    prev_pos: Vec<Vec3>,
    prev_rot: Vec<Quat>,
    snap: Vec<bool>,
}

impl Driver {
    /// A driver for `yaw.len()` beans; `drop_rank[i]` orders the pour. The
    /// starting pile is settled here, so call it at startup.
    pub fn new(yaw: Vec<f32>, drop_rank: Vec<f32>) -> Self {
        let n = yaw.len();
        let r = pile_radius(n);
        let scene = HopperScene::new(HOPPER_GRAVITY);
        let slots = pile_slots(&scene, n, r).unwrap_or_default();
        let radius = move |i: usize| r * (0.92 + 0.16 * hash01(i as u32, 30));
        let mut hopper = HopperSim::new(scene, n, radius);
        for i in 0..n {
            let p = slots.get(i).copied().unwrap_or(Vec3::new(0.0, 1.8, 0.0));
            hopper.activate(i, p, Vec3::ZERO, Vec3::ZERO, Quat::from_rotation_y(yaw[i]));
        }
        hopper.step(SETTLE_DT, 0.0);
        for _ in 0..SETTLE_STEPS {
            if hopper.awake() == 0 {
                break;
            }
            hopper.step(SETTLE_DT, 0.0);
        }
        let rest: Vec<(Vec3, Quat)> = (0..n).map(|i| (hopper.pos[i], hopper.rot[i])).collect();
        for (i, &(p, q)) in rest.iter().enumerate() {
            hopper.rest(i, p, q);
        }
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|&a, &b| drop_rank[a as usize].total_cmp(&drop_rank[b as usize]));
        let pan = PanSim::new(PanScene::new(), n, |i| {
            BEAN_R * (0.92 + 0.16 * hash01(i as u32, 30))
        });
        let mut d = Self {
            hopper,
            pan,
            order,
            yaw,
            rest,
            cursor: 0,
            at: Where::Hopper,
            last_phase: RoastPhase::Idle,
            last_elapsed: 0.0,
            gate_lock: false,
            all_snap: true,
            pos: vec![Vec3::ZERO; n],
            rot: vec![Quat::IDENTITY; n],
            visible: vec![false; n],
            prev_pos: vec![Vec3::ZERO; n],
            prev_rot: vec![Quat::IDENTITY; n],
            snap: vec![true; n],
        };
        d.refresh();
        d
    }

    pub fn count(&self) -> usize {
        self.pos.len()
    }

    pub fn at(&self) -> Where {
        self.at
    }

    /// Radius of the hopper's beans (for the tests).
    pub fn hopper_radius(&self, i: usize) -> f32 {
        self.hopper.radius[i]
    }

    pub fn hopper(&self) -> &HopperSim {
        &self.hopper
    }

    pub fn pan(&self) -> &PanSim {
        &self.pan
    }

    /// Back to the start: every bean on the settled pile, the pan empty.
    /// The gate is ignored until it has been seen shut.
    pub fn reset(&mut self) {
        self.pan.deactivate_all();
        self.cursor = 0;
        self.restore_pile(true);
        self.at = Where::Hopper;
        self.last_phase = RoastPhase::Idle;
        self.last_elapsed = 0.0;
        self.refresh();
    }

    fn restore_pile(&mut self, lock_gate: bool) {
        self.hopper.exited = 0;
        if lock_gate {
            // Shut the plate under the pile at once.
            self.hopper.scene.snap_shut();
            self.gate_lock = true;
        }
        let open = self.hopper.scene.value() > 0.02;
        for (i, &(p, q)) in self.rest.iter().enumerate() {
            if open {
                self.hopper.activate(i, p, Vec3::ZERO, Vec3::ZERO, q);
            } else {
                self.hopper.rest(i, p, q);
            }
        }
        self.all_snap = true;
    }

    fn enter_pan(&mut self, phase: RoastPhase) {
        self.pan.deactivate_all();
        self.cursor = 0;
        self.all_snap = true;
        if phase != RoastPhase::Drop {
            // Entered mid-cycle (Cool or Done): the beans are already in the pan.
            let spots = pan_lattice(self.count(), |i| {
                (hash01(i as u32, 31), hash01(i as u32, 32), 0.0)
            });
            for (k, &id) in self.order.iter().enumerate() {
                let id = id as usize;
                self.pan.activate(
                    id,
                    spots[k],
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Quat::from_rotation_y(self.yaw[id]),
                );
            }
            self.cursor = self.order.len();
        }
    }

    /// Advances the simulation by one fixed step.
    pub fn tick(&mut self, t: &Tick) {
        let want = scene_for(t.phase);
        let same_phase = t.phase == self.last_phase;
        let restart = same_phase && t.elapsed < self.last_elapsed;
        match want {
            Where::Hopper => {
                let to_idle = t.phase == RoastPhase::Idle && !same_phase;
                let refill_open = t.phase == RoastPhase::Charge && restart;
                if self.at != Where::Hopper || to_idle || refill_open {
                    self.pan.deactivate_all();
                    self.cursor = 0;
                    self.restore_pile(!refill_open);
                }
            }
            Where::Pan => {
                if self.at != Where::Pan || (t.phase == RoastPhase::Drop && restart) {
                    self.enter_pan(t.phase);
                }
            }
            Where::Hidden => {}
        }
        self.at = want;
        self.last_phase = t.phase;
        self.last_elapsed = t.elapsed;
        match want {
            Where::Hopper => {
                if self.gate_lock && t.gate < 0.02 {
                    self.gate_lock = false;
                }
                let gate = if self.gate_lock { 0.0 } else { t.gate };
                let still =
                    self.hopper.awake() == 0 && (gate - self.hopper.scene.value()).abs() < 1e-4;
                if !still {
                    self.hopper.step(t.dt, gate);
                }
            }
            Where::Pan => {
                self.pour(t);
                self.pan.step(t.dt, t.agitator);
            }
            Where::Hidden => {}
        }
        self.refresh();
    }

    /// Lets beans out of the discharge door on schedule (at the pour's own
    /// rate even when the clock jumped ahead, so nothing is released in a heap).
    fn pour(&mut self, t: &Tick) {
        let clock = pour_clock_at(t.phase, t.elapsed);
        let mut released = 0;
        while self.cursor < self.order.len() && released < MAX_POUR_PER_STEP {
            let k = self.cursor;
            let at = POUR_START + k as f32 / POUR_RATE;
            if at > clock {
                break;
            }
            let id = self.order[k] as usize;
            let age = (clock - at).min(t.dt);
            let (pos, vel) = door_state(k, age);
            let spin = Vec3::new(
                hash01(id as u32, 33) - 0.5,
                hash01(id as u32, 34) - 0.5,
                hash01(id as u32, 35) - 0.5,
            ) * 12.0;
            self.pan
                .activate(id, pos, vel, spin, Quat::from_rotation_y(self.yaw[id]));
            self.cursor += 1;
            released += 1;
        }
    }

    /// Publishes the active scene's poses (and keeps the previous ones).
    fn refresh(&mut self) {
        std::mem::swap(&mut self.prev_pos, &mut self.pos);
        std::mem::swap(&mut self.prev_rot, &mut self.rot);
        let prev_visible = self.visible.clone();
        for i in 0..self.count() {
            let (state, p, q, z0) = match self.at {
                Where::Hopper => (
                    self.hopper.state[i],
                    self.hopper.pos[i],
                    self.hopper.rot[i],
                    AXIS_Z,
                ),
                Where::Pan => (
                    self.pan.state[i],
                    self.pan.pos[i],
                    self.pan.rot[i],
                    PAN_CENTRE_Z,
                ),
                Where::Hidden => (INACTIVE, Vec3::ZERO, Quat::IDENTITY, 0.0),
            };
            self.visible[i] = state != INACTIVE;
            self.pos[i] = Vec3::new(p.x, p.y - SINK, p.z + z0);
            self.rot[i] = q;
            self.snap[i] = self.all_snap
                || !prev_visible[i]
                || self.pos[i].distance_squared(self.prev_pos[i]) > TELEPORT * TELEPORT;
        }
        self.all_snap = false;
    }

    /// Whether bean `i` is shown, and its current pose.
    pub fn current(&self, i: usize) -> Option<(Vec3, Quat)> {
        self.visible[i].then(|| (self.pos[i], self.rot[i]))
    }

    /// Bean `i` drawn `alpha` (0..=1) of the way from the previous tick's
    /// pose to the current one; a teleported bean is not blended.
    pub fn pose_at(&self, i: usize, alpha: f32) -> Option<(Vec3, Quat)> {
        if !self.visible[i] {
            return None;
        }
        if self.snap[i] {
            return Some((self.pos[i], self.rot[i]));
        }
        let a = alpha.clamp(0.0, 1.0);
        Some((
            self.prev_pos[i].lerp(self.pos[i], a),
            self.prev_rot[i].slerp(self.rot[i], a),
        ))
    }

    pub fn report(&self) -> Report {
        match self.at {
            Where::Pan => self.pan.report(),
            _ => self.hopper.report(),
        }
    }

    pub fn is_asleep(&self, i: usize) -> bool {
        match self.at {
            Where::Hopper => self.hopper.state[i] == ASLEEP,
            Where::Pan => self.pan.state[i] == ASLEEP,
            Where::Hidden => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driver(n: usize) -> Driver {
        let yaw = (0..n).map(|i| hash01(i as u32, 13) * std::f32::consts::TAU).collect();
        let rank = (0..n).map(|i| hash01(i as u32, 4)).collect();
        Driver::new(yaw, rank)
    }

    fn tick(phase: RoastPhase, elapsed: f32, agitator: f32, gate: f32) -> Tick {
        Tick {
            phase,
            elapsed,
            agitator,
            gate,
            dt: 1.0 / 64.0,
        }
    }

    #[test]
    #[ignore]
    fn explore_hopper() {
        for n in [300usize, 3000, 5000] {
            let t0 = std::time::Instant::now();
            let mut d = driver(n);
            let setup = t0.elapsed().as_secs_f32();
            let top = (0..n).map(|i| d.pos[i].y).fold(0.0, f32::max);
            let r = d.hopper_radius(0);
            let rep = d.report();
            println!(
                "HOP n={n} setup={setup:.2}s r={r:.4} top={top:.3} asleep={} {:?}",
                rep.asleep, rep
            );
            let mut gate = 0.0f32;
            let mut elapsed = 0.0;
            for step in 0..64 * 8 {
                gate = (gate + 1.0 / 32.0).min(1.0);
                elapsed += 12.0 / 64.0;
                let t = Instant_now();
                d.tick(&tick(RoastPhase::Charge, elapsed, 0.0, gate));
                let _ = t;
                if step % 32 == 0 {
                    let rep = d.report();
                    println!(
                        "  t={:.1} exited={} active={} awake={} below={} out={} max_speed={:.2}",
                        step as f32 / 64.0,
                        d.hopper.exited,
                        rep.active,
                        rep.active - rep.asleep,
                        rep.below_floor,
                        rep.outside_wall,
                        rep.max_speed
                    );
                }
            }
        }
    }

    #[allow(non_snake_case)]
    fn Instant_now() -> std::time::Instant {
        std::time::Instant::now()
    }
}
