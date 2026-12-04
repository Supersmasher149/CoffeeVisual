//! Run-time settings behind the settings pop-up: bean count, bean physics and demo
//! speed. The rules (step lists, clamping, when a change is allowed) are plain
//! functions with no ECS, so they are unit-tested. Systems that act on a change live in
//! `cycle/` (respawn the beans, change the speed) and `physics/` (rebuild the pile).
//!
//! The environment variables (`COFFEEVISUAL_BEANS`, `COFFEEVISUAL_PHYSICS`) still give
//! the starting values; settings are not saved between runs.

use super::shared::{PHYSICS_MAX_BEANS, PhysicsMode, RoastPhase};
use bevy::prelude::*;

/// Bean counts the pop-up steps through.
pub const BEAN_STEPS: [usize; 4] = [300, 1_000, 3_000, 5_000];
/// Demo speeds (simulated seconds per real second) the physics and cycle tests run at.
/// They stay valid settings (smoke tests use 48x) but the pop-up and the speed keys step
/// through [`GAME_SPEEDS`].
pub const SPEED_STEPS: [f32; 4] = [6.0, 12.0, 24.0, 48.0];
/// Game speeds (roast seconds per real second): real time, the default for play, and the
/// two fast ones (12x is the hands-off auto-roast demo pace, [`super::shared::TIME_SCALE`]).
pub const GAME_SPEEDS: [f32; 4] = [1.0, 3.0, 6.0, 12.0];
/// The default game speed.
pub const DEFAULT_SPEED: f32 = 3.0;
/// The speed bench and record runs use (the old demo pace): 12x.
pub const LOCKED_SPEED: f32 = 12.0;

/// Whether `v` is a speed the settings accept.
pub fn is_speed(v: f32) -> bool {
    GAME_SPEEDS.contains(&v) || SPEED_STEPS.contains(&v)
}

/// A step direction for a `−` / `+` button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Down,
    Up,
}

/// The next value of an ascending `list` from `current` in direction `dir`. A
/// `current` between steps (an odd `COFFEEVISUAL_BEANS`) moves to the nearest step on
/// that side; at either end the value stays put (clamped).
pub fn step_in<T: Copy + PartialOrd>(list: &[T], current: T, dir: Step) -> T {
    match dir {
        Step::Up => list
            .iter()
            .copied()
            .find(|v| *v > current)
            .unwrap_or(list[list.len() - 1]),
        Step::Down => list
            .iter()
            .rev()
            .copied()
            .find(|v| *v < current)
            .unwrap_or(list[0]),
    }
}

/// Whether `dir` can still move `current` (false at the ends of the list).
pub fn can_step<T: Copy + PartialOrd>(list: &[T], current: T, dir: Step) -> bool {
    match dir {
        Step::Up => current < list[list.len() - 1],
        Step::Down => current > list[0],
    }
}

/// `3000` as `3,000`.
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `12.0` as `12x`, `0.5` as `0.5x`.
pub fn speed_label(speed: f32) -> String {
    if speed.fract() == 0.0 {
        format!("{}x", speed as u32)
    } else {
        format!("{speed}x")
    }
}

/// Real seconds a phase of `sim_secs` simulated seconds takes at `speed`.
#[cfg(test)]
pub fn real_secs(sim_secs: f32, speed: f32) -> f32 {
    sim_secs / speed.max(f32::EPSILON)
}

/// The most real time one frame counts for, so a hitch cannot skip through a phase.
pub const MAX_FRAME: f32 = 0.1;

/// Simulated seconds that pass in `real_dt` real seconds (a frame, so at most
/// [`MAX_FRAME`]) at `speed`.
pub fn sim_dt(real_dt: f32, speed: f32) -> f32 {
    real_dt.min(MAX_FRAME) * speed
}

/// The settings that are not already a resource of their own.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How many beans are in the batch.
    pub bean_count: usize,
    /// Game speed: roast seconds per real second.
    pub speed: f32,
    /// Time is stopped: the heat model, the roast clock and the cycle stand still.
    pub paused: bool,
    /// Auto roast: gas and airflow follow the built-in recipe and the roast drops at its
    /// drop time. On at the start; touching the gas or airflow switches it off (the
    /// settings row switches it back on).
    pub auto_roast: bool,
    /// In the game, the phases the player can only watch pass quickly (`cycle/pace.rs`).
    pub quick_waits: bool,
    /// In the game, a fast roast the player steers is slowed once near first crack.
    pub slow_at_crack: bool,
    /// Bench and record runs ignore the pop-up so their numbers stay comparable.
    pub locked: bool,
}

impl Settings {
    pub fn new(bean_count: usize, locked: bool) -> Self {
        Self {
            bean_count,
            speed: if locked { LOCKED_SPEED } else { DEFAULT_SPEED },
            paused: false,
            auto_roast: true,
            quick_waits: !locked,
            slow_at_crack: !locked,
            locked,
        }
    }

    /// Whether the beans and the physics may be changed now: only at Idle or Done, never
    /// while a pile is still settling, never in a locked run.
    pub fn can_change_beans(&self, phase: RoastPhase, settling: bool) -> bool {
        matches!(phase, RoastPhase::Idle | RoastPhase::Done) && !settling && !self.locked
    }

    /// Whether the physics switch works now: as [`Self::can_change_beans`], and it cannot
    /// be turned on for more beans than the physics handles.
    pub fn can_toggle_physics(&self, phase: RoastPhase, mode: PhysicsMode, settling: bool) -> bool {
        self.can_change_beans(phase, settling)
            && (mode == PhysicsMode::Custom || self.bean_count <= PHYSICS_MAX_BEANS)
    }

    pub fn can_change_speed(&self) -> bool {
        !self.locked
    }

    /// Simulated seconds that pass in `real_dt` real seconds: none while paused.
    pub fn sim_dt(&self, real_dt: f32) -> f32 {
        if self.paused {
            0.0
        } else {
            sim_dt(real_dt, self.speed)
        }
    }
}

/// True while a respawned batch's physics pile is still settling in the background.
/// The cycle cannot start and the pop-up cannot change the beans until it is false.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeanSettling(pub bool);

/// A request from the pop-up.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum SettingsRequest {
    Beans(usize),
    /// Bean physics on (`Custom`) or off.
    Physics(bool),
    /// Run at this game speed. It also resumes a paused game, as on any player.
    Speed(f32),
    /// Pause or resume (`true` pauses).
    Pause(bool),
    /// Auto roast on or off.
    Auto(bool),
    /// Quick waits on or off.
    QuickWaits(bool),
    /// Slowing for first crack on or off.
    CrackSlow(bool),
}

/// What [`apply`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Ignored,
    /// The speed, pause, auto or another plain setting changed; nothing else to do.
    Speed,
    /// The beans or the physics changed: respawn the beans and reset to Idle.
    Rebuild,
}

/// Applies `req` if it is allowed and changes something. Pure, so the rules are tested
/// without an app. A bean count must be one of [`BEAN_STEPS`] (all within the physics
/// cap), and physics cannot be turned on for more than [`PHYSICS_MAX_BEANS`] beans.
pub fn apply(
    s: &mut Settings,
    mode: &mut PhysicsMode,
    req: SettingsRequest,
    phase: RoastPhase,
    settling: bool,
) -> Applied {
    match req {
        SettingsRequest::Speed(v) => {
            if !s.can_change_speed() || !is_speed(v) || (s.speed == v && !s.paused) {
                return Applied::Ignored;
            }
            s.speed = v;
            s.paused = false;
            Applied::Speed
        }
        SettingsRequest::Pause(on) => {
            if !s.can_change_speed() || s.paused == on {
                return Applied::Ignored;
            }
            s.paused = on;
            Applied::Speed
        }
        SettingsRequest::Auto(on) => {
            if s.locked || s.auto_roast == on {
                return Applied::Ignored;
            }
            s.auto_roast = on;
            Applied::Speed
        }
        SettingsRequest::QuickWaits(on) => {
            if s.locked || s.quick_waits == on {
                return Applied::Ignored;
            }
            s.quick_waits = on;
            Applied::Speed
        }
        SettingsRequest::CrackSlow(on) => {
            if s.locked || s.slow_at_crack == on {
                return Applied::Ignored;
            }
            s.slow_at_crack = on;
            Applied::Speed
        }
        SettingsRequest::Beans(n) => {
            if !s.can_change_beans(phase, settling) || !BEAN_STEPS.contains(&n) || n == s.bean_count
            {
                return Applied::Ignored;
            }
            s.bean_count = n;
            Applied::Rebuild
        }
        SettingsRequest::Physics(on) => {
            let want = if on {
                PhysicsMode::Custom
            } else {
                PhysicsMode::Off
            };
            if !s.can_change_beans(phase, settling)
                || *mode == want
                || (on && s.bean_count > PHYSICS_MAX_BEANS)
            {
                return Applied::Ignored;
            }
            *mode = want;
            Applied::Rebuild
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoastPhase::*;

    #[test]
    fn step_lists_are_ascending_and_hold_the_defaults() {
        assert!(BEAN_STEPS.windows(2).all(|w| w[0] < w[1]));
        assert!(SPEED_STEPS.windows(2).all(|w| w[0] < w[1]));
        assert!(GAME_SPEEDS.windows(2).all(|w| w[0] < w[1]));
        assert!(BEAN_STEPS.contains(&3_000));
        assert!(GAME_SPEEDS.contains(&DEFAULT_SPEED) && DEFAULT_SPEED == 3.0);
        assert!(
            GAME_SPEEDS.contains(&LOCKED_SPEED) && LOCKED_SPEED == super::super::shared::TIME_SCALE
        );
        assert!(
            BEAN_STEPS.iter().all(|n| *n <= PHYSICS_MAX_BEANS),
            "every step works with physics"
        );
    }

    #[test]
    fn stepping_moves_one_step_and_clamps_at_the_ends() {
        use Step::*;
        assert_eq!(step_in(&BEAN_STEPS, 3_000, Down), 1_000);
        assert_eq!(step_in(&BEAN_STEPS, 3_000, Up), 5_000);
        assert_eq!(step_in(&BEAN_STEPS, 5_000, Up), 5_000);
        assert_eq!(step_in(&BEAN_STEPS, 300, Down), 300);
        assert_eq!(step_in(&GAME_SPEEDS, 3.0, Up), 6.0);
        assert_eq!(step_in(&GAME_SPEEDS, 12.0, Up), 12.0);
        assert_eq!(step_in(&GAME_SPEEDS, 1.0, Down), 1.0);
        assert!(can_step(&BEAN_STEPS, 3_000, Up) && !can_step(&BEAN_STEPS, 5_000, Up));
        assert!(can_step(&BEAN_STEPS, 3_000, Down) && !can_step(&BEAN_STEPS, 300, Down));
    }

    #[test]
    fn an_off_list_value_goes_to_the_nearest_step_on_that_side() {
        use Step::*;
        assert_eq!(step_in(&BEAN_STEPS, 2_000, Up), 3_000);
        assert_eq!(step_in(&BEAN_STEPS, 2_000, Down), 1_000);
        // A huge env value: up stays at the top step, down goes to the top step.
        assert_eq!(step_in(&BEAN_STEPS, 200_000, Up), 5_000);
        assert_eq!(step_in(&BEAN_STEPS, 200_000, Down), 5_000);
        assert_eq!(step_in(&BEAN_STEPS, 50, Down), 300);
        assert_eq!(step_in(&BEAN_STEPS, 50, Up), 300);
    }

    #[test]
    fn labels() {
        assert_eq!(thousands(300), "300");
        assert_eq!(thousands(3_000), "3,000");
        assert_eq!(thousands(200_000), "200,000");
        assert_eq!(speed_label(12.0), "12x");
        assert_eq!(speed_label(0.5), "0.5x");
    }

    fn fresh() -> (Settings, PhysicsMode) {
        (Settings::new(3_000, false), PhysicsMode::Custom)
    }

    #[test]
    fn beans_and_physics_change_only_in_idle_or_done() {
        for (phase, ok) in [
            (Idle, true),
            (Done, true),
            (Preheat, false),
            (Charge, false),
            (Roast, false),
            (Drop, false),
            (Cool, false),
        ] {
            let (mut s, mut m) = fresh();
            let got = apply(&mut s, &mut m, SettingsRequest::Beans(1_000), phase, false);
            assert_eq!(got == Applied::Rebuild, ok, "{phase:?}");
            assert_eq!(s.bean_count, if ok { 1_000 } else { 3_000 });
            let got = apply(
                &mut s,
                &mut m,
                SettingsRequest::Physics(false),
                phase,
                false,
            );
            assert_eq!(got == Applied::Rebuild, ok, "{phase:?}");
            assert_eq!(m == PhysicsMode::Off, ok);
        }
    }

    #[test]
    fn nothing_changes_while_settling_locked_or_unchanged() {
        let (mut s, mut m) = fresh();
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Beans(300), Idle, true),
            Applied::Ignored
        );
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Beans(3_000), Idle, false),
            Applied::Ignored,
            "same count"
        );
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Physics(true), Idle, false),
            Applied::Ignored,
            "already on"
        );
        s.locked = true;
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Beans(300), Idle, false),
            Applied::Ignored
        );
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Speed(24.0), Idle, false),
            Applied::Ignored
        );
    }

    #[test]
    fn speed_changes_any_time_but_only_to_a_step() {
        let (mut s, mut m) = fresh();
        for phase in [Idle, Charge, Roast, Cool] {
            assert_eq!(
                apply(&mut s, &mut m, SettingsRequest::Speed(24.0), phase, false),
                Applied::Speed
            );
            assert_eq!(s.speed, 24.0);
            assert_eq!(
                apply(&mut s, &mut m, SettingsRequest::Speed(12.0), phase, false),
                Applied::Speed
            );
        }
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Speed(13.0), Idle, false),
            Applied::Ignored
        );
    }

    #[test]
    fn the_physics_cap_is_respected() {
        let (mut s, mut m) = (Settings::new(20_000, false), PhysicsMode::Off);
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Physics(true), Idle, false),
            Applied::Ignored,
            "too many beans for physics"
        );
        // Stepping down to a count the physics handles allows it again.
        apply(&mut s, &mut m, SettingsRequest::Beans(5_000), Idle, false);
        assert_eq!(
            apply(&mut s, &mut m, SettingsRequest::Physics(true), Idle, false),
            Applied::Rebuild
        );
        assert_eq!(m, PhysicsMode::Custom);
        // Counts off the step list (and so above the cap) are refused at the point of change.
        for n in [0, 1_234, PHYSICS_MAX_BEANS + 1] {
            assert_eq!(
                apply(&mut s, &mut m, SettingsRequest::Beans(n), Idle, false),
                Applied::Ignored
            );
        }
        assert_eq!((s.bean_count, m), (5_000, PhysicsMode::Custom));
    }

    #[test]
    fn speed_scales_real_phase_durations() {
        for speed in SPEED_STEPS {
            let total: f32 = [Preheat, Charge, Roast, Drop, Cool]
                .iter()
                .map(|p| real_secs(p.duration().unwrap(), speed))
                .sum();
            assert!(
                (total - 924.0 / speed).abs() < 1e-3,
                "{speed}x: {total} s for 924 simulated seconds"
            );
        }
        assert!((real_secs(540.0, 12.0) - 45.0).abs() < 1e-4, "9 min = 45 s");
        assert_eq!(sim_dt(0.5, 24.0), 0.1 * 24.0, "one frame is capped");
        assert!((sim_dt(1.0 / 60.0, 12.0) - 0.2).abs() < 1e-5);
    }
}
