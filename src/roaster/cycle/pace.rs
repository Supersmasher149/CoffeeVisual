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
/// Measured with the bean physics (`driver.rs`): the hopper's 3,000 beans are through the
/// gate 3.6 s after it opens (5,000 in 4.0 s), and the gate shuts at 87% of the charge;
/// the pour runs at the 830 beans a second the discharge door lets out, so 3,000 are out
/// in 4.2 s, as the door shuts. Shorter would cut falling beans off.
pub fn quick_secs(phase: RoastPhase) -> Option<f32> {
    match phase {
        RoastPhase::Preheat => Some(2.5),
        RoastPhase::Charge => Some(5.0),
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
