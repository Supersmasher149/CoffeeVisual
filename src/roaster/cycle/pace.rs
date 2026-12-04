//! How fast the cycle's clock runs, as plain data: which phases are waits, how long they
//! take in the game, what can be skipped, and the one automatic speed change (slowing
//! for first crack).
//!
//! Only the roast is played, so only the roast runs at the game speed. In the game the
//! other phases run at a pace of their own, the same at every game speed, that plays the
//! whole choreography (gates, pour) in [`quick_secs`] real seconds. The bean physics and
//! the motors never run faster: they are stepped in real time whatever the clock does, so
//! each of those lengths is what real gravity needs. The demo, and bench, record, smoke
//! and tour runs, keep the game speed throughout.

use super::phase::RoastCycle;
use crate::roaster::settings::{DEFAULT_SPEED, GAME_SPEEDS, Settings};
use crate::roaster::shared::RoastPhase;
use bevy::prelude::Resource;

/// Nothing the player can only watch lasts longer than this, in real seconds: preheat
/// with charge, and drop with cooling and the fly-over to the Bench.
#[cfg(test)]
pub const MAX_WAIT: f32 = 8.0;

/// Whether the game has asked for quick waits (it does while it is being played).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickWaits(pub bool);

impl QuickWaits {
    /// Whether the waits really are quick: asked for, and not switched off.
    pub fn on(self, settings: &Settings) -> bool {
        self.0 && settings.quick_waits && !settings.locked
    }
}

/// Whether the player can only watch `phase` (and so may skip it).
pub fn is_wait(phase: RoastPhase) -> bool {
    quick_secs(phase).is_some()
}

/// Real seconds a wait takes in the game; `None` for a phase that is not a wait.
///
/// Measured with the bean physics (`driver.rs`): the slowest pile, 1,000 beans, is through
/// the gate 4.5 s after it opens, and the gate shuts at 87% of the charge (5.0 s left 25
/// of them behind); the pour runs at the 830 beans a second the discharge door lets out,
/// so 3,000 are out in 4.2 s, as the door shuts. 5,000 take 6.5 s: their last hundred
/// land while the camera flies to the Bench.
pub fn quick_secs(phase: RoastPhase) -> Option<f32> {
    match phase {
        RoastPhase::Preheat => Some(2.2),
        RoastPhase::Charge => Some(5.3),
        RoastPhase::Drop => Some(4.4),
        RoastPhase::Cool => Some(2.0),
        RoastPhase::Idle | RoastPhase::Roast | RoastPhase::Done => None,
    }
}

/// Simulated seconds per real second in `phase` at game speed `speed`. Quick never means
/// slower than the game speed.
pub fn pace(phase: RoastPhase, speed: f32, quick: bool) -> f32 {
    match (quick_secs(phase), phase.duration()) {
        (Some(secs), Some(sim)) if quick => (sim / secs).max(speed),
        _ => speed,
    }
}

/// What a wait shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wait {
    /// What is happening.
    pub what: &'static str,
    /// What the Skip button says.
    pub skip: &'static str,
    /// Real seconds left at the present pace, and how much of the phase is done (0..1).
    pub left: f32,
    pub done: f32,
}

/// The wait the cycle is in, if any. `playing` is for the last one's wording: in the game
/// the cooled beans go to the Bench.
pub fn wait(cycle: &RoastCycle, settings: &Settings, quick: QuickWaits) -> Option<Wait> {
    let phase = cycle.phase;
    let (what, skip) = match phase {
        RoastPhase::Preheat => ("Preheating the drum", "Skip to charge"),
        RoastPhase::Charge => ("Beans are going into the drum", "Skip to roast"),
        RoastPhase::Drop => ("Beans are pouring into the pan", "Skip to cooling"),
        RoastPhase::Cool if quick.0 => ("Cooling the beans", "Skip to the bench"),
        RoastPhase::Cool => ("Cooling the beans", "Skip to the end"),
        RoastPhase::Idle | RoastPhase::Roast | RoastPhase::Done => return None,
    };
    let total = phase.duration()?;
    let pace = pace(phase, settings.speed, quick.on(settings));
    Some(Wait {
        what,
        skip,
        left: (total - cycle.elapsed).max(0.0) / pace.max(f32::EPSILON),
        done: (cycle.elapsed / total).clamp(0.0, 1.0),
    })
}

// ------------------------------------------------------------------ first crack

/// Degrees below the lot's first crack at which a fast roast is slowed: about half a
/// roast minute ahead of it, so there is time to act.
pub const CRACK_LEAD: f32 = 6.0;

/// Slows a fast roast to the normal speed once, just before first crack, for a player
/// who is steering. A speed the player then picks is never fought; after the drop (or an
/// abort) their fast speed comes back, unless they changed it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CrackSlow {
    /// This roast's one chance is used up.
    used: bool,
    /// The speed the player had.
    restore: Option<f32>,
}

impl CrackSlow {
    /// The speed is down because of first crack.
    pub fn slowed(&self) -> bool {
        self.restore.is_some()
    }

    /// Follows the roast; returns the speed to change to, if any.
    pub fn follow(
        &mut self,
        cycle: &RoastCycle,
        settings: &Settings,
        playing: bool,
    ) -> Option<f32> {
        // The player picked another speed: theirs now.
        if settings.speed != DEFAULT_SPEED {
            self.restore = None;
        }
        if cycle.phase != RoastPhase::Roast {
            self.used = false;
            return self.restore.take();
        }
        let near = cycle.heat.turning_point().is_some()
            && cycle.heat.bt() >= cycle.lot.first_crack_temp - CRACK_LEAD;
        // An auto roast drops itself: nobody needs the time.
        if self.used || !near || cycle.auto {
            return None;
        }
        self.used = true;
        // 24x and 48x are not speeds a player can pick (tests and tours run at them).
        let fast = settings.speed > DEFAULT_SPEED && GAME_SPEEDS.contains(&settings.speed);
        if !(playing && settings.slow_at_crack && fast) {
            return None;
        }
        self.restore = Some(settings.speed);
        Some(DEFAULT_SPEED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::cycle::phase::RoastEnd;
    use crate::roaster::settings::SPEED_STEPS;
    use crate::roaster::station::FLIGHT_SECS;
    use RoastPhase::*;

    const ALL: [RoastPhase; 7] = [Idle, Preheat, Charge, Roast, Drop, Cool, Done];

    fn speeds() -> impl Iterator<Item = f32> {
        GAME_SPEEDS.into_iter().chain(SPEED_STEPS)
    }

    #[test]
    fn the_waits_are_under_the_limit_at_every_speed() {
        let secs = |p: RoastPhase, v| p.duration().unwrap() / pace(p, v, true);
        for v in speeds() {
            let before = secs(Preheat, v) + secs(Charge, v);
            let after = secs(Drop, v) + secs(Cool, v) + FLIGHT_SECS;
            assert!(before <= MAX_WAIT && after <= MAX_WAIT, "{before} {after}");
        }
    }

    #[test]
    fn only_waits_have_a_pace_of_their_own_and_never_a_slower_one() {
        for p in ALL {
            assert_eq!(is_wait(p), matches!(p, Preheat | Charge | Drop | Cool));
            for v in speeds() {
                assert_eq!(pace(p, v, false), v);
                assert!(pace(p, v, true) >= v);
                if !is_wait(p) {
                    assert_eq!(pace(p, v, true), v, "{p:?}");
                }
            }
        }
    }

    #[test]
    fn quick_waits_need_the_game_the_setting_and_an_unlocked_run() {
        let mut s = Settings::new(300, false);
        assert!(QuickWaits(true).on(&s) && !QuickWaits(false).on(&s));
        assert!(!QuickWaits(true).on(&Settings::new(300, true)), "locked");
        s.quick_waits = false;
        assert!(!QuickWaits(true).on(&s));
    }

    /// Real seconds in each phase of one auto cycle, and the cycle at its end.
    fn play(v: f32, quick: bool, dt: f32) -> (Vec<(RoastPhase, f32)>, RoastCycle) {
        let mut c = RoastCycle::default();
        c.press_enter();
        let mut out = vec![(c.phase, 0.0)];
        while c.phase != Done {
            c.step_paced(dt, |p| pace(p, v, quick));
            if out.last().unwrap().0 != c.phase {
                out.push((c.phase, 0.0));
            }
            out.last_mut().unwrap().1 += dt;
        }
        (out, c)
    }

    #[test]
    fn a_whole_cycle_takes_its_quick_seconds_and_the_roast_the_game_speed() {
        for dt in [0.1, 1.0 / 60.0, 1.0 / 144.0] {
            for v in GAME_SPEEDS {
                for (p, secs) in play(v, true, dt).0 {
                    let want = match p {
                        Roast => 540.0 / v,
                        Done => continue,
                        p => quick_secs(p).unwrap(),
                    };
                    let off = (secs - want).abs();
                    assert!(off < 2.0 * dt + 0.05, "{p:?} at {v}x: {secs} for {want}");
                }
            }
        }
    }

    /// Steered or auto, quick or not, at any speed and frame rate: the same roast.
    #[test]
    fn the_curve_is_the_same_at_every_speed_quick_or_not() {
        let roast = |auto: bool, v: f32, quick: bool, dt: f32| {
            let mut c = RoastCycle::default();
            (c.auto, c.gas) = (auto, 62.0);
            c.press_enter();
            while c.phase != Drop {
                c.step_paced(dt, |p| pace(p, v, quick));
                if !auto && c.heat.elapsed() >= 540.0 {
                    c.press_drop();
                }
            }
            c.heat.curve().to_vec()
        };
        for auto in [false, true] {
            // As the game played it before: 3x throughout.
            let base = roast(auto, 3.0, false, 1.0 / 60.0);
            for v in GAME_SPEEDS {
                for quick in [false, true] {
                    for dt in [1.0 / 60.0, 1.0 / 144.0] {
                        let got = roast(auto, v, quick, dt);
                        assert!(got.len() >= 540 && base.len() >= 540);
                        for (a, b) in got.iter().zip(&base) {
                            // A steered roast is exactly the same; the auto recipe reads
                            // its ramps at the frame's moment, worth hundredths.
                            let most = if auto { 0.2 } else { 0.0 };
                            let d = (a.bt - b.bt).abs().max((a.et - b.et).abs());
                            assert!(d <= most, "auto {auto} {v}x quick {quick}: {d}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_time_left_counts_down_to_the_phase_it_skips_to() {
        let s = Settings::new(300, false);
        let mut c = RoastCycle::default();
        c.press_enter();
        let mut last = f32::MAX;
        while c.phase == Preheat {
            let w = wait(&c, &s, QuickWaits(true)).unwrap();
            assert!(w.left <= last && w.left <= 2.2 && (0.0..=1.0).contains(&w.done));
            last = w.left;
            c.step_paced(1.0 / 60.0, |p| pace(p, s.speed, true));
        }
        assert!(last < 0.05);
        assert_eq!(
            wait(&c, &s, QuickWaits(true)).unwrap().skip,
            "Skip to roast"
        );
    }

    /// Follows a steered roast at `s`; returns the speeds it was set to, in order.
    fn follow(c: &mut RoastCycle, s: &mut Settings, slow: &mut CrackSlow, secs: f32) -> Vec<f32> {
        let mut set = vec![];
        for _ in 0..(secs * 2.0) as usize {
            c.step(0.5);
            if let Some(v) = slow.follow(c, s, true) {
                s.speed = v;
                set.push(v);
            }
        }
        set
    }

    fn steered(speed: f32) -> (RoastCycle, Settings, CrackSlow) {
        let mut c = RoastCycle::default();
        (c.auto, c.gas, c.phase) = (false, 65.0, Charge);
        c.press_enter();
        let mut s = Settings::new(300, false);
        s.speed = speed;
        (c, s, CrackSlow::default())
    }

    #[test]
    fn a_fast_steered_roast_slows_once_before_first_crack_and_speeds_up_after_the_drop() {
        let (mut c, mut s, mut slow) = steered(12.0);
        while slow.follow(&c, &s, true).is_none() {
            assert!(c.heat.first_crack_time().is_none(), "before the crack");
            c.step(0.5);
            assert_eq!(c.phase, Roast);
        }
        s.speed = DEFAULT_SPEED;
        assert!(slow.slowed());
        assert!(c.lot.first_crack_temp - c.heat.bt() < CRACK_LEAD);
        // Not again in this roast, and not back up while it lasts.
        assert!(follow(&mut c, &mut s, &mut slow, 60.0).is_empty());
        c.press_drop();
        assert_eq!(slow.follow(&c, &s, true), Some(12.0));
        assert!(!slow.slowed());
        assert_eq!(c.end, Some(RoastEnd::Player));
    }

    #[test]
    fn a_speed_picked_after_the_slowing_is_the_players() {
        let (mut c, mut s, mut slow) = steered(6.0);
        assert_eq!(follow(&mut c, &mut s, &mut slow, 520.0), [DEFAULT_SPEED]);
        s.speed = 12.0;
        assert_eq!(slow.follow(&c, &s, true), None);
        c.press_drop();
        assert_eq!(slow.follow(&c, &s, true), None, "nothing is put back");
    }

    #[test]
    fn it_never_slows_the_demo_auto_roasts_slow_players_or_when_switched_off() {
        let near = |speed, set: &dyn Fn(&mut RoastCycle, &mut Settings), playing| {
            let (mut c, mut s, mut slow) = steered(speed);
            c.step(540.0);
            set(&mut c, &mut s);
            slow.follow(&c, &s, playing)
        };
        let same = |_: &mut RoastCycle, _: &mut Settings| {};
        assert_eq!(near(12.0, &same, true), Some(DEFAULT_SPEED));
        assert_eq!(near(12.0, &same, false), None, "demo");
        assert_eq!(near(12.0, &|c, _| c.auto = true, true), None);
        assert_eq!(near(12.0, &|_, s| s.slow_at_crack = false, true), None);
        for v in [1.0, 3.0, 24.0, 48.0] {
            assert_eq!(near(v, &same, true), None, "{v}x");
        }
    }
}
