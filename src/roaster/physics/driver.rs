//! The bean physics as one ECS-free object: it owns the hopper and pan
//! simulations, decides which one the cycle phase calls for, feeds beans into
//! the pan as they leave the discharge door, and publishes world-space poses
//! for the renderer (with the previous tick's, for interpolation).
//!
//! Being plain data it can be driven headless by the tests.

use super::geometry::{BEAN_R, PAN_CENTRE_Z};
use super::hopper::{AXIS_Z, HopperScene, HopperSim, pile_layout};
use super::pan::{PanScene, PanSim};
use super::sim::{INACTIVE, Report, Scene, pan_lattice};
use super::{POUR_RATE, POUR_START, door_state, pour_clock_at};
use crate::roaster::shared::{RoastPhase, hash01};
use bevy::prelude::*;

/// Gravity inside the hopper (m/s^2).
pub const HOPPER_GRAVITY: f32 = 9.81;
/// The bean mesh is flatter than the sphere, so it sits this far lower.
const SINK: f32 = 0.0025;
/// Fixed step used to settle the starting pile.
const SETTLE_DT: f32 = 1.0 / 64.0;
const SETTLE_STEPS: usize = 90;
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
    /// The hopper pile's bean radius relative to `BEAN_R` (below 1 when many beans
    /// shrank it to fit the funnel).
    pile_scale: f32,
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
    prev_visible: Vec<bool>,
    prev_pos: Vec<Vec3>,
    prev_rot: Vec<Quat>,
    snap: Vec<bool>,
}

impl Driver {
    /// A driver for `yaw.len()` beans; `drop_rank[i]` orders the pour. The
    /// starting pile is settled here, so call it at startup.
    pub fn new(yaw: Vec<f32>, drop_rank: Vec<f32>) -> Self {
        let n = yaw.len();
        let scene = HopperScene::new(HOPPER_GRAVITY);
        let (r, slots) = pile_layout(&scene, n);
        if slots.len() < n {
            eprintln!(
                "physics: only {} of {n} beans fit the hopper; the rest stay out of the starting pile",
                slots.len()
            );
        }
        let radius = move |i: usize| r * (0.92 + 0.16 * hash01(i as u32, 30));
        let mut hopper = HopperSim::new(scene, n, radius);
        for (i, &y) in yaw.iter().enumerate() {
            // A bean with no slot stays inactive (never drawn in the hopper).
            if let Some(&p) = slots.get(i) {
                hopper.activate(i, p, Vec3::ZERO, Vec3::ZERO, Quat::from_rotation_y(y));
            }
        }
        hopper.step(SETTLE_DT, 0.0);
        let mut used = 1;
        for _ in 0..SETTLE_STEPS {
            if hopper.awake() == 0 {
                break;
            }
            hopper.step(SETTLE_DT, 0.0);
            used += 1;
        }
        if std::env::var_os("COFFEEVISUAL_SETTLE_LOG").is_some() {
            println!("SETTLE steps={used} awake={}", hopper.awake());
        }
        let seated = slots.len().min(n);
        let rest: Vec<(Vec3, Quat)> = (0..seated)
            .map(|i| (hopper.pos[i], hopper.rot[i]))
            .collect();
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
            pile_scale: r / BEAN_R,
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
            prev_visible: vec![false; n],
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

    /// Beans that did not fit the starting pile (always 0 up to the cap).
    #[cfg(test)]
    pub fn unseated(&self) -> usize {
        self.count() - self.rest.len()
    }

    #[cfg(test)]
    pub fn at(&self) -> Where {
        self.at
    }

    #[cfg(test)]
    pub fn pan_mut(&mut self) -> &mut PanSim {
        &mut self.pan
    }

    #[cfg(test)]
    pub fn hopper(&self) -> &HopperSim {
        &self.hopper
    }

    #[cfg(test)]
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
    #[allow(clippy::needless_range_loop)]
    fn refresh(&mut self) {
        std::mem::swap(&mut self.prev_pos, &mut self.pos);
        std::mem::swap(&mut self.prev_rot, &mut self.rot);
        std::mem::swap(&mut self.prev_visible, &mut self.visible);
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
                || !self.prev_visible[i]
                || self.pos[i].distance_squared(self.prev_pos[i]) > TELEPORT * TELEPORT;
        }
        self.all_snap = false;
    }

    /// How big to draw the beans now, as a fraction of the demo size: the collision
    /// radius over `BEAN_R`, so a pile that shrank to fit the funnel is drawn shrunk
    /// too and the beans do not overlap each other or the wall. The pan uses `BEAN_R`.
    pub fn visual_scale(&self) -> f32 {
        match self.at {
            Where::Hopper => self.pile_scale,
            Where::Pan | Where::Hidden => 1.0,
        }
    }

    /// Whether bean `i` is shown, and its current pose.
    #[cfg(test)]
    pub fn current(&self, i: usize) -> Option<(Vec3, Quat)> {
        self.visible[i].then(|| (self.pos[i], self.rot[i]))
    }

    /// Bean `i` drawn `alpha` (0..=1) of the way from the previous tick's
    /// pose to the current one; a teleported bean is not blended.
    pub fn pose_at(&self, i: usize, alpha: f32) -> Option<(Vec3, Quat)> {
        // A bean past the arrays (a batch the driver was not built for) stays hidden.
        if !self.visible.get(i).copied().unwrap_or(false) {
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
}

#[cfg(test)]
mod tests {
    use super::super::geometry::{HUB_R, WALL_R};
    use super::super::hopper::{EXIT_Y, WALL_CLEARANCE};
    use super::*;
    use crate::roaster::cycle::{RoastCycle, desired_controls};
    use crate::roaster::shared::TIME_SCALE;

    const DT: f32 = 1.0 / 64.0;

    fn driver(n: usize) -> Driver {
        let yaw = (0..n)
            .map(|i| hash01(i as u32, 13) * std::f32::consts::TAU)
            .collect();
        let rank = (0..n).map(|i| hash01(i as u32, 4)).collect();
        Driver::new(yaw, rank)
    }

    /// Plays a cycle against a driver the way the app does: the gate eases
    /// towards what the phase wants, the agitator turns while it should.
    struct Rig {
        d: Driver,
        cycle: RoastCycle,
        gate: f32,
        agitator: f32,
        agitator_speed: f32,
        /// Demo speed: simulated seconds per real second.
        scale: f32,
        /// The game's quick waits.
        quick: bool,
    }

    impl Rig {
        fn new(n: usize) -> Self {
            Self::at_speed(n, TIME_SCALE)
        }

        fn at_speed(n: usize, scale: f32) -> Self {
            Self {
                scale,
                quick: false,
                d: driver(n),
                cycle: RoastCycle::default(),
                gate: 0.0,
                agitator: 0.0,
                agitator_speed: 0.0,
            }
        }

        /// One fixed step; the cycle clock advances with it.
        fn step(&mut self) {
            let (scale, quick) = (self.scale, self.quick);
            self.cycle
                .step_paced(DT, |p| crate::roaster::pace::pace(p, scale, quick));
            let want = desired_controls(self.cycle.phase, self.cycle.elapsed);
            self.gate += (if want.hopper_gate_open { 1.0 } else { 0.0 } - self.gate) * 0.12;
            let target = if want.agitator_running { 0.9 } else { 0.0 };
            self.agitator_speed += (target - self.agitator_speed) * 0.03;
            self.agitator += self.agitator_speed * DT;
            self.d.tick(&Tick {
                phase: self.cycle.phase,
                elapsed: self.cycle.elapsed,
                agitator: self.agitator,
                gate: self.gate,
                dt: DT,
            });
        }

        fn run_secs(&mut self, secs: f32, mut each: impl FnMut(&Rig)) {
            for _ in 0..(secs / DT) as usize {
                self.step();
                each(self);
            }
        }

        fn until_phase(&mut self, phase: RoastPhase, mut each: impl FnMut(&Rig)) {
            let mut guard = 0;
            while self.cycle.phase != phase {
                self.step();
                each(self);
                guard += 1;
                assert!(guard < 64 * 200, "never reached {phase:?}");
            }
        }
    }

    /// Every active bean is inside the funnel and keeps its clearance from
    /// the real (lathe) wall; none is below the gate while it is shut.
    fn assert_pile_inside_funnel(d: &Driver, when: &str) {
        let h = d.hopper();
        for i in 0..d.count() {
            if h.state[i] == INACTIVE {
                continue;
            }
            let p = h.pos[i];
            if p.y < EXIT_Y {
                continue;
            }
            let dist = (p.x * p.x + p.z * p.z).sqrt();
            let wall = h.scene.wall_radius(p.y);
            assert!(
                dist < wall,
                "{when}: bean {i} outside the wall: r {dist} wall {wall} y {}",
                p.y
            );
            let (gap, _) = h.scene.wall_distance(dist, p.y);
            assert!(
                gap > WALL_CLEARANCE - 0.002,
                "{when}: bean {i} pokes the wall: gap {gap} y {}",
                p.y
            );
            assert!(
                p.y < super::super::hopper::RIM_Y,
                "{when}: bean {i} above the rim"
            );
        }
    }

    #[test]
    fn hopper_pile_is_inside_the_funnel_throughout_charge() {
        for n in [300usize, 3000] {
            let mut rig = Rig::new(n);
            assert_pile_inside_funnel(&rig.d, "start");
            let rep = rig.d.report();
            assert_eq!(
                (rep.asleep, rep.active),
                (n, n),
                "starts settled and asleep"
            );
            rig.cycle.press_enter(); // preheat
            rig.run_secs(0.5, |r| assert_pile_inside_funnel(&r.d, "preheat"));
            rig.until_phase(RoastPhase::Charge, |_| {});
            let mut step = 0;
            rig.until_phase(RoastPhase::Roast, |r| {
                step += 1;
                if step % 4 == 0 {
                    assert_pile_inside_funnel(&r.d, "charge");
                }
            });
            // The hopper has emptied into the drum by the end of the charge.
            let left = rig.d.hopper().report().active;
            assert!(left <= n / 50 + 2, "{n} beans: {left} still in the hopper");
            assert!(rig.d.hopper().exited >= n - left);
        }
    }

    #[test]
    fn charge_only_starts_when_the_gate_opens() {
        let mut d = driver(300);
        let tick = |gate: f32, elapsed: f32| Tick {
            phase: RoastPhase::Charge,
            elapsed,
            agitator: 0.0,
            gate,
            dt: DT,
        };
        let before: Vec<Vec3> = (0..300).map(|i| d.hopper().pos[i]).collect();
        for k in 0..64 {
            d.tick(&tick(0.0, 1.0 + k as f32));
        }
        // Gate shut: nothing moves, nothing leaves.
        assert!((0..300).all(|i| d.hopper().pos[i] == before[i]));
        assert_eq!(d.hopper().exited, 0);
        for k in 0..192 {
            d.tick(&tick(1.0, 100.0 + k as f32));
        }
        assert!(d.hopper().exited > 250, "{} left", d.hopper().exited);
    }

    #[test]
    fn nothing_leaks_through_the_floor_wall_or_arms_in_drop_and_cool() {
        let mut rig = Rig::new(2000);
        rig.cycle.press_enter();
        rig.until_phase(RoastPhase::Roast, |_| {});
        rig.until_phase(RoastPhase::Drop, |_| {});
        let mut n = 0;
        let mut check = |r: &Rig| {
            n += 1;
            if n % 16 != 0 || r.d.at() != Where::Pan {
                return;
            }
            let rep = r.d.report();
            assert_eq!(rep.below_floor, 0, "{rep:?}");
            assert_eq!(rep.outside_wall, 0, "{rep:?}");
            assert_eq!(rep.in_box, 0, "{rep:?}");
            assert!(r.d.pan().pos.iter().all(|p| p.is_finite()));
        };
        rig.until_phase(RoastPhase::Cool, &mut check);
        rig.run_secs(5.0, &mut check);
        let rep = rig.d.report();
        assert_eq!(rep.active, 2000, "every bean is in the pan");
        assert!(rep.asleep > 0);
    }

    #[test]
    fn skipping_from_drop_to_cool_mid_pour_loses_nothing() {
        let mut rig = Rig::new(800);
        rig.cycle.press_enter();
        rig.until_phase(RoastPhase::Roast, |_| {});
        rig.until_phase(RoastPhase::Drop, |_| {});
        rig.run_secs(0.9, |_| {});
        rig.cycle.press_enter(); // Enter: skip to Cool at once
        assert_eq!(rig.cycle.phase, RoastPhase::Cool);
        rig.run_secs(5.0, |r| {
            let rep = r.d.report();
            assert_eq!((rep.below_floor, rep.outside_wall, rep.in_box), (0, 0, 0));
        });
        assert_eq!(rig.d.report().active, 800);
    }

    #[test]
    fn rendered_pose_stays_between_the_last_two_states() {
        let mut rig = Rig::new(600);
        rig.cycle.press_enter();
        rig.until_phase(RoastPhase::Roast, |_| {});
        rig.until_phase(RoastPhase::Cool, |_| {});
        rig.run_secs(1.0, |_| {});
        let before: Vec<Option<(Vec3, Quat)>> = (0..600).map(|i| rig.d.current(i)).collect();
        rig.step();
        let mut moved = 0;
        for (i, b) in before.iter().enumerate() {
            let (Some((p0, q0)), Some((p1, q1))) = (*b, rig.d.current(i)) else {
                continue;
            };
            moved += (p0 != p1) as usize;
            let angle = q0.angle_between(q1);
            for a in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let (p, q) = rig.d.pose_at(i, a).unwrap();
                let (lo, hi) = (
                    p0.min(p1) - Vec3::splat(1e-5),
                    p0.max(p1) + Vec3::splat(1e-5),
                );
                assert!(p.cmpge(lo).all() && p.cmple(hi).all(), "bean {i} a {a}");
                assert!(q0.angle_between(q) <= angle + 5e-3, "bean {i} a {a}");
                assert!(q.angle_between(q1) <= angle + 5e-3, "bean {i} a {a}");
            }
            assert_eq!(rig.d.pose_at(i, 0.0).unwrap().0, p0);
            assert_eq!(rig.d.pose_at(i, 1.0).unwrap().0, p1);
            // Out-of-range fractions are clamped, never extrapolated.
            assert_eq!(rig.d.pose_at(i, 7.0).unwrap().0, p1);
            assert_eq!(rig.d.pose_at(i, -3.0).unwrap().0, p0);
        }
        assert!(moved > 10, "only {moved} beans moved");
    }

    #[test]
    fn a_reset_teleports_beans_instead_of_blending() {
        let mut rig = Rig::new(300);
        rig.cycle.press_enter();
        rig.until_phase(RoastPhase::Roast, |_| {});
        rig.until_phase(RoastPhase::Drop, |_| {});
        rig.run_secs(1.0, |_| {});
        rig.d.reset();
        for i in 0..300 {
            let cur = rig.d.current(i).expect("on the pile");
            assert_eq!(rig.d.pose_at(i, 0.0).unwrap(), cur, "snapped, not blended");
        }
    }

    #[test]
    fn abort_returns_every_bean_to_its_start() {
        for abort_in in [RoastPhase::Charge, RoastPhase::Drop, RoastPhase::Cool] {
            let mut rig = Rig::new(400);
            let start: Vec<(Vec3, Quat)> = (0..400).map(|i| rig.d.current(i).unwrap()).collect();
            rig.cycle.press_enter();
            rig.until_phase(abort_in, |_| {});
            rig.run_secs(2.5, |_| {});
            // Esc: the cycle returns to Idle and the gate is shut by the e-stop.
            rig.cycle.abort();
            rig.gate = 0.7; // still closing
            rig.step();
            rig.gate = 0.3;
            rig.step();
            rig.gate = 0.0;
            rig.step();
            for (i, s) in start.iter().enumerate() {
                assert_eq!(rig.d.current(i), Some(*s), "{abort_in:?}: bean {i}");
            }
            assert_eq!(rig.d.hopper().exited, 0);
            assert_eq!(rig.d.at(), Where::Hopper);
            // Settled and quiet again.
            rig.run_secs(1.0, |_| {});
            for (i, s) in start.iter().enumerate() {
                assert_eq!(rig.d.current(i), Some(*s), "{abort_in:?}: bean {i} drifted");
            }
        }
    }

    #[test]
    fn explicit_reset_refills_a_drained_hopper() {
        let mut d = driver(300);
        let start: Vec<(Vec3, Quat)> = (0..300).map(|i| d.current(i).unwrap()).collect();
        // Idle, but the operator opens the hopper gate by hand: it drains.
        let idle = |gate: f32| Tick {
            phase: RoastPhase::Idle,
            elapsed: 0.0,
            agitator: 0.0,
            gate,
            dt: DT,
        };
        for _ in 0..64 * 4 {
            d.tick(&idle(1.0));
        }
        assert!(d.hopper().exited > 250);
        d.reset();
        d.tick(&idle(0.0));
        for (i, s) in start.iter().enumerate() {
            assert_eq!(d.current(i), Some(*s));
        }
    }

    #[test]
    fn a_second_roast_after_done_works_like_the_first() {
        let n = 300;
        let mut rig = Rig::new(n);
        let start: Vec<(Vec3, Quat)> = (0..n).map(|i| rig.d.current(i).unwrap()).collect();
        for round in 0..2 {
            rig.cycle.press_enter();
            rig.until_phase(RoastPhase::Done, |_| {});
            rig.run_secs(1.0, |_| {});
            let rep = rig.d.report();
            assert_eq!(rep.active, n, "round {round}: every bean in the pan");
            assert_eq!((rep.below_floor, rep.outside_wall, rep.in_box), (0, 0, 0));
            assert!(
                rig.d.hopper().exited >= n * 9 / 10 || rig.d.at() == Where::Pan,
                "round {round}"
            );
            // Enter in Done resets to Idle: the pile is back, the pan empty.
            rig.cycle.press_enter();
            assert_eq!(rig.cycle.phase, RoastPhase::Idle);
            rig.gate = 0.0;
            rig.step();
            for (i, s) in start.iter().enumerate() {
                assert_eq!(rig.d.current(i), Some(*s), "round {round}: bean {i}");
            }
            assert_pile_inside_funnel(&rig.d, "after reset");
        }
    }

    /// Width of the outer band that must not collect beans.
    const BAND: f32 = 0.02;

    /// Share of the floor (hub excluded) that lies in the outer band.
    fn band_share() -> f32 {
        let r = WALL_R;
        let inner = r - BAND;
        (r * r - inner * inner) / (r * r - HUB_R * HUB_R)
    }

    struct WallStats {
        /// Fraction of beans in the band at each requested second of Cool.
        fractions: Vec<(f32, f32)>,
        /// Lengths (s) of the continuous stays in the band that ended.
        stays: Vec<f32>,
        /// Longest stay so far, ended or not.
        longest: f32,
        /// Band beans at the 5 s mark of the window that moved under 2 cm in
        /// the 5 s after it, and how many were in the band then.
        stuck: (usize, usize),
    }

    /// Runs the cycle to Cool with the agitator held on, and watches how many
    /// beans sit in the outer band against the wall.
    fn measure_wall(n: usize, secs: f32, at: &[f32]) -> WallStats {
        let mut rig = Rig::new(n);
        rig.cycle.press_enter();
        rig.until_phase(RoastPhase::Cool, |_| {});
        let mut agitator = rig.agitator;
        let mut speed = rig.agitator_speed;
        let mut in_band_since: Vec<Option<f32>> = vec![None; n];
        let mut stats = WallStats {
            fractions: Vec::new(),
            stays: Vec::new(),
            longest: 0.0,
            stuck: (0, 0),
        };
        let mut snapshot: Vec<(usize, Vec3)> = Vec::new();
        let mut next = 0;
        let steps = (secs / DT) as usize;
        for k in 0..steps {
            let t = k as f32 * DT;
            speed += (0.9 - speed) * 0.03;
            agitator += speed * DT;
            rig.d.tick(&Tick {
                phase: RoastPhase::Cool,
                elapsed: 0.0,
                agitator,
                gate: 0.0,
                dt: DT,
            });
            let pan = rig.d.pan();
            let mut inside = 0;
            for (i, (&p, &state)) in pan.pos.iter().zip(&pan.state).enumerate().take(n) {
                let near = state != 0 && p.x.hypot(p.z) > WALL_R - BAND;
                match (near, in_band_since[i]) {
                    (true, None) => in_band_since[i] = Some(t),
                    (false, Some(t0)) => {
                        stats.stays.push(t - t0);
                        stats.longest = stats.longest.max(t - t0);
                        in_band_since[i] = None;
                    }
                    _ => {}
                }
                inside += near as usize;
            }
            if k == (5.0 / DT) as usize {
                snapshot = (0..n)
                    .filter(|&i| in_band_since[i].is_some())
                    .map(|i| (i, pan.pos[i]))
                    .collect();
            }
            if k == (10.0 / DT) as usize {
                stats.stuck = (
                    snapshot
                        .iter()
                        .filter(|(i, p)| pan.pos[*i].distance(*p) < 0.02)
                        .count(),
                    snapshot.len(),
                );
            }
            if next < at.len() && t >= at[next] {
                stats.fractions.push((at[next], inside as f32 / n as f32));
                next += 1;
            }
        }
        for t0 in in_band_since.into_iter().flatten() {
            stats.longest = stats.longest.max(secs - t0);
            stats.stays.push(secs - t0);
        }
        stats
    }

    #[test]
    #[ignore]
    fn report_wall_band_numbers() {
        let s = measure_wall(3000, 31.0, &[5.0, 15.0, 30.0]);
        let mut st = s.stays.clone();
        st.sort_by(f32::total_cmp);
        let median = st.get(st.len() / 2).copied().unwrap_or(0.0);
        let over3 = st.iter().filter(|&&d| d > 3.0).count();
        println!("WALLSTUCK {:?} (stuck, in band)", s.stuck);
        println!(
            "WALLBAND even={:.3} fractions={:?} stays={} median_stay={median:.2}s longest={:.1}s stays_over_3s={over3}",
            band_share(),
            s.fractions,
            st.len(),
            s.longest
        );
    }

    #[test]
    fn beans_do_not_bank_up_or_stick_at_the_pan_wall() {
        let s = measure_wall(3000, 16.0, &[5.0, 15.0]);
        for &(t, f) in &s.fractions {
            assert!(
                f <= 1.5 * band_share(),
                "{:.1}% of beans within {BAND} m of the wall at {t} s; an even spread is {:.1}%",
                100.0 * f,
                100.0 * band_share()
            );
        }
        let mut st = s.stays.clone();
        st.sort_by(f32::total_cmp);
        // The bars pass a given spot every ~1.75 s: a typical stay is a pass or two.
        assert!(st[st.len() / 2] < 3.5, "median stay {}", st[st.len() / 2]);
        let (stuck, total) = s.stuck;
        assert!(
            stuck * 50 <= total,
            "{stuck} of {total} wall beans did not move 2 cm in 5 s"
        );
    }

    /// Every pile the pop-up can ask for settles inside the funnel (the settling
    /// itself is the same `Driver::new` the app runs, off the main thread).
    #[test]
    fn a_rebuilt_pile_is_inside_the_funnel_at_every_bean_step() {
        for n in crate::roaster::BEAN_STEPS {
            let d = driver(n);
            assert_eq!(d.count(), n);
            assert_pile_inside_funnel(&d, &format!("{n} beans"));
            let shown = (0..n).filter(|&i| d.current(i).is_some()).count();
            assert_eq!(shown, n, "every bean is on the pile");
        }
    }

    /// The whole cycle plays through at every demo speed with the beans where they
    /// belong: none lost, none through the floor or wall, all in the pan at the end.
    #[test]
    fn the_cycle_stays_consistent_at_every_demo_speed() {
        for speed in crate::roaster::SPEED_STEPS {
            let n = 300;
            let mut rig = Rig::at_speed(n, speed);
            rig.cycle.press_enter();
            rig.until_phase(RoastPhase::Done, |rig| {
                if rig.d.at() == Where::Pan {
                    let r = rig.d.report();
                    assert_eq!(r.below_floor, 0, "{speed}x: bean below the floor");
                    assert_eq!(r.outside_wall, 0, "{speed}x: bean outside the wall");
                }
            });
            rig.run_secs(6.0, |_| {});
            let shown = (0..n).filter(|&i| rig.d.current(i).is_some()).count();
            assert_eq!(shown, n, "{speed}x: every bean ends in the pan");
        }
    }

    /// The game's quick waits: the cycle's clock is faster, the beans are not. They all
    /// leave the hopper and, up to 3,000, all land before cooling, and stay put.
    #[test]
    fn the_games_quick_waits_keep_every_bean_where_it_belongs() {
        for n in crate::roaster::BEAN_STEPS {
            let mut rig = Rig::at_speed(n, 3.0);
            rig.quick = true;
            rig.cycle.press_enter();
            let mut worst = 0;
            let mut audit = |r: &Rig| {
                let rep = r.d.report();
                worst = worst.max(rep.below_floor + rep.outside_wall + rep.in_box + rep.nonfinite);
            };
            rig.until_phase(RoastPhase::Charge, &mut audit);
            rig.until_phase(RoastPhase::Roast, &mut audit);
            // As many as at the demo's slowest speed, where the gate is open 21 s (a few
            // jam on the cone and stay there however long it is open).
            let mut slow = Rig::at_speed(n, 3.0);
            slow.cycle.press_enter();
            slow.until_phase(RoastPhase::Roast, |_| {});
            let (quick, demo) = (rig.d.hopper().exited, slow.d.hopper().exited);
            println!("DRAIN n={n} quick={quick} demo={demo}");
            assert!(quick + n / 500 >= demo, "{n}: {quick}, {demo} in the demo");
            rig.run_secs(1.0, |_| {});
            rig.cycle.press_drop();
            rig.until_phase(RoastPhase::Cool, &mut audit);
            let landed = rig.d.report().active;
            assert!(landed == n || n > 3_000, "{n}: {landed} in the pan at Cool");
            rig.until_phase(RoastPhase::Done, &mut audit);
            let cooled = rig.d.report().active;
            assert!(
                cooled == n || n > 3_000,
                "{n}: {cooled} in the pan when cooled"
            );
            // The fly-over to the Bench.
            rig.run_secs(crate::roaster::station::FLIGHT_SECS, &mut audit);
            assert_eq!(rig.d.report().active, n, "{n}: every bean is in the pan");
            rig.run_secs(2.0, &mut audit);
            assert_eq!(worst, 0, "{n}: stability counts");
        }
    }

    /// The largest piles run the whole hopper to pan chain with nothing
    /// lost, below the floor, outside a wall or inside an arm.
    #[test]
    fn huge_piles_stay_stable_through_charge_drop_and_cool() {
        for n in [5000usize, 8000] {
            let mut rig = Rig::new(n);
            assert_pile_inside_funnel(&rig.d, &format!("{n} start"));
            rig.cycle.press_enter();
            let mut k = 0;
            let mut worst = 0;
            rig.until_phase(RoastPhase::Done, |r| {
                k += 1;
                if k % 8 != 0 {
                    return;
                }
                let rep = r.d.report();
                worst = worst.max(rep.below_floor + rep.outside_wall + rep.in_box + rep.nonfinite);
                if r.d.at() == Where::Hopper {
                    assert_pile_inside_funnel(&r.d, "charge");
                }
            });
            rig.run_secs(4.0, |_| {});
            let rep = rig.d.report();
            println!("STABLE n={n} worst={worst} {rep:?}");
            assert_eq!(worst, 0, "{n} beans: stability counts");
            assert_eq!(rep.active, n, "{n}: every bean ends in the pan");
        }
    }

    /// Beans thrown down at the top speed never pass the pan floor, wall or
    /// agitator (a fast sweep through a 22 mm bar must still hit it).
    #[test]
    fn fast_beans_cannot_tunnel_through_the_pan() {
        use super::super::geometry::FLOOR_Y;
        for scale in [12.0f32, 48.0] {
            let mut rig = Rig::at_speed(600, scale);
            rig.cycle.press_enter();
            rig.until_phase(RoastPhase::Cool, |_| {});
            rig.run_secs(2.0, |_| {});
            // Fire a volley of fast beans at the floor, the bars and the wall.
            let n = rig.d.count();
            for i in 0..200 {
                let a = i as f32 * 0.7;
                let rad = 0.05 + 0.33 * hash01(i as u32, 50);
                let aim = if i % 3 == 0 {
                    Vec3::new(a.cos(), 0.1, a.sin()) * -6.0
                } else {
                    Vec3::new(0.0, -6.0, 0.0)
                };
                let p = if i % 3 == 0 {
                    Vec3::new(a.cos() * 0.3, FLOOR_Y + 0.1, a.sin() * 0.3)
                } else {
                    Vec3::new(a.cos() * rad, FLOOR_Y + 0.2, a.sin() * rad)
                };
                let id = i % n;
                rig.d
                    .pan_mut()
                    .activate(id, p, aim, Vec3::ZERO, Quat::IDENTITY);
            }
            rig.run_secs(0.3, |r| {
                let rep = r.d.report();
                assert_eq!(rep.below_floor, 0, "{scale}x {rep:?}");
                assert_eq!(rep.outside_wall, 0, "{scale}x {rep:?}");
                assert_eq!(rep.in_box, 0, "{scale}x {rep:?}");
            });
        }
    }

    #[test]
    fn a_pile_that_cannot_fit_falls_back_to_a_clean_result() {
        use super::super::hopper::{HopperScene, pile_slots};
        let scene = HopperScene::new(HOPPER_GRAVITY);
        assert!(pile_slots(&scene, 2_000_000, BEAN_R).is_none());
        let d = driver(300);
        assert_eq!(d.unseated(), 0);
    }
}
