//! The roasting game's rules as plain data (no ECS, no Bevy systems). Slice task 1 of
//! `docs/game-design.md` section 6.1: the thermal model;
//! slice task 2: roast quality, defects, cup score and tasting notes. Not wired into the cycle yet.
//!
//! - `lot.rs`: [`Lot`], one lot of green coffee (origin, moisture, density, first-crack
//!   temperature, score) and the slice's two lots.
//! - `thermal.rs`: [`ThermalModel`], [`Recipe`] and the recorded curve.
//! - `brief.rs`: [`Brief`] and the slice's one fixed brief.
//! - `quality.rs`: `roast_quality` (components, defects, the 0.6 cap), `cup_score`, tasting
//!   notes and the advice line.

pub mod brief;
pub mod lot;
pub mod quality;
pub mod thermal;

#[allow(unused_imports)]
pub use brief::{Brief, SLICE_BRIEF};
#[allow(unused_imports)] // re-exports for the later slice tasks
pub use lot::{BRAZIL, COLOMBIA, Lot};
#[allow(unused_imports)]
pub use quality::{CupResult, DefectKind, QualityReport, cup_score, cupping, roast_quality};
#[allow(unused_imports)]
pub use thermal::{CurveSample, Recipe, ThermalModel};
