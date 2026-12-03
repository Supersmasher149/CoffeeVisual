//! What the cycle, the scripted beans and the physics all depend on, so none of them
//! has to import another: the phase enum, the demo time scale, the discharge door, the
//! hash, the bean count, the physics switch and its timing counters.

use bevy::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// The reference demo speed: simulated seconds per wall-clock second at the default
/// setting. A 9-minute roast takes 45 s. Every scripted timing below (gate delays, the
/// pour, the trier samples) is written in seconds at this speed, so they scale with the
/// phase when the speed setting changes ([`Settings::speed`], applied in [`drive_cycle`]):
/// the whole choreography just plays faster or slower, and a speed change mid-phase
/// never makes anything jump.
pub const TIME_SCALE: f32 = 12.0;

/// Where the beans leave the discharge door.
pub const DOOR_POS: Vec3 = Vec3::new(0.0, 1.07, 0.43);

/// Default number of beans (a demo-scale batch; a real 12 kg one is ~80,000).
/// Beans in the hidden drum are simply hidden.
pub const DEFAULT_BEAN_COUNT: usize = 3_000;
/// Hard ceiling for `COFFEEVISUAL_BEANS`, so a typo cannot spawn millions.
pub const MAX_BEAN_COUNT: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RoastPhase {
    #[default]
    Idle,
    Preheat,
    Charge,
    Roast,
    Drop,
    Cool,
    Done,
}

impl RoastPhase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Preheat => "PREHEAT",
            Self::Charge => "CHARGE",
            Self::Roast => "ROAST",
            Self::Drop => "DROP",
            Self::Cool => "COOL",
            Self::Done => "DONE",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Idle => Self::Preheat,
            Self::Preheat => Self::Charge,
            Self::Charge => Self::Roast,
            Self::Roast => Self::Drop,
            Self::Drop => Self::Cool,
            Self::Cool => Self::Done,
            Self::Done => Self::Idle,
        }
    }
}

pub fn hash01(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Bean count from the `COFFEEVISUAL_BEANS` value: the default when unset,
/// invalid or 0, otherwise clamped to [`MAX_BEAN_COUNT`].
pub fn parse_bean_count(raw: Option<&str>) -> usize {
    match raw.and_then(|v| v.trim().parse::<usize>().ok()) {
        None | Some(0) => DEFAULT_BEAN_COUNT,
        Some(n) => n.min(MAX_BEAN_COUNT),
    }
}

pub fn bean_count() -> usize {
    parse_bean_count(std::env::var("COFFEEVISUAL_BEANS").ok().as_deref())
}

/// Above this many beans the physics is switched off (the funnel cannot hold
/// more, and the cost grows past a smooth frame rate); the scripted beans
/// take over.
pub const PHYSICS_MAX_BEANS: usize = 8_000;

/// Which bean model is active.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PhysicsMode {
    Off,
    #[default]
    Custom,
}

impl PhysicsMode {
    /// `None` (unset) and anything unrecognised give the default, `Custom`.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("off") => Self::Off,
            Some("engine") => {
                eprintln!("COFFEEVISUAL_PHYSICS=engine is no longer supported; using custom");
                Self::Custom
            }
            Some("custom") | None => Self::Custom,
            Some(other) => {
                eprintln!("COFFEEVISUAL_PHYSICS={other:?} not understood; using custom");
                Self::Custom
            }
        }
    }

    pub fn from_env() -> Self {
        Self::parse(std::env::var("COFFEEVISUAL_PHYSICS").ok().as_deref())
    }

    /// Whether the simulation (not the script) poses the beans in `phase`.
    pub fn governs(self, phase: RoastPhase) -> bool {
        match self {
            Self::Off => false,
            Self::Custom => phase != RoastPhase::Roast,
        }
    }
}

// ------------------------------------------------------------ statistics

static PHYS_NANOS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn add_physics_time(d: std::time::Duration) {
    PHYS_NANOS.fetch_add(d.as_nanos() as u64, Ordering::Relaxed);
}

/// Total wall milliseconds spent in physics since the last reset.
pub fn physics_ms() -> f64 {
    PHYS_NANOS.load(Ordering::Relaxed) as f64 / 1e6
}

pub fn reset_physics_stats() {
    PHYS_NANOS.store(0, Ordering::Relaxed);
}

/// Where a station's own keys are taken before anyone else reads them (the Buy
/// station's arrows and Enter): after the camera has seen the keyboard, before the
/// machine and the roast cycle do. Systems here may `clear_just_pressed`.
#[derive(bevy::prelude::SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClaimKeys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bean_count_parsing_and_clamping() {
        assert_eq!(parse_bean_count(None), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("abc")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("-5")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("0")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("3000")), 3000);
        assert_eq!(parse_bean_count(Some(" 1000 ")), 1000);
        assert_eq!(parse_bean_count(Some("200000")), MAX_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("99999999")), MAX_BEAN_COUNT);
        assert_eq!(
            parse_bean_count(Some("99999999999999999999999")),
            DEFAULT_BEAN_COUNT
        );
    }

    #[test]
    fn mode_parsing() {
        assert_eq!(PhysicsMode::parse(None), PhysicsMode::Custom);
        assert_eq!(PhysicsMode::parse(Some("off")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some(" OFF ")), PhysicsMode::Off);
        assert_eq!(PhysicsMode::parse(Some("nonsense")), PhysicsMode::Custom);
        assert_eq!(PhysicsMode::parse(Some(" Custom ")), PhysicsMode::Custom);
        // The removed `engine` mode warns and falls back to custom.
        assert_eq!(PhysicsMode::parse(Some("engine")), PhysicsMode::Custom);
        assert_eq!(PhysicsMode::parse(Some(" Engine ")), PhysicsMode::Custom);
    }

    #[test]
    fn custom_simulates_every_phase_but_roast() {
        use RoastPhase::*;
        for p in [Idle, Preheat, Charge, Drop, Cool, Done] {
            assert!(PhysicsMode::Custom.governs(p), "{p:?}");
            assert!(!PhysicsMode::Off.governs(p));
        }
        assert!(!PhysicsMode::Custom.governs(Roast));
    }
}
