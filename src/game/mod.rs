//! The roasting game. The rules are plain data (no ECS) except for `plugin.rs`.
//!
//! - `lot.rs`: [`Lot`], one lot of green coffee (origin, moisture, density, first-crack
//!   temperature, score) and the slice's two lots.
//! - `thermal.rs`: [`ThermalModel`], [`Recipe`] and the recorded curve.
//! - `bench.rs`: the Bench station's steps (weigh, bag, done), the scale's count-up, the
//!   weight-loss verdict and the filled bags on the bench (slice task 9).
//! - `buy.rs`: the Buy station: lot cards, which sacks are which lot, picking and the
//!   carry-to-hopper cue (slice task 8).
//! - `brief.rs`: [`Brief`] and the slice's one fixed brief.
//! - `quality.rs`: `roast_quality` (components, defects, the 0.6 cap), `cup_score`, tasting
//!   notes and the advice line.
//! - `state.rs`: [`GameState`], the loop (choose lot, roast, weigh and bag, cup, result):
//!   legal moves, station gating and what an abort does (slice task 7).
//! - `cupping.rs`: the Cupping station's tray: cups, the pick-then-reveal rule and when
//!   it borrows the arrow keys.
//! - `result.rs`: the result card's text and when its keys may act (slice task 11).
//! - `day.rs`: the day's log (one line per cupped or scrapped batch), its totals and the
//!   two presses of End day (slice task 12).
//! - `room.rs`: the Room station: what a click on its objects does and the way back.
//! - `scenarios.rs`: scripted roasts (great, baked, ..., too hot, timed out) that the
//!   headless card tour and the tests share.
//! - `plugin.rs`: [`GamePlugin`], which wires the state to the roast cycle and the cameras.
//! - `tour.rs`: `COFFEEVISUAL_GAME_TOUR`, a headless walk of the loop with screenshots.

pub mod bench;
pub mod brief;
pub mod buy;
pub mod cupping;
pub mod day;
#[cfg(test)]
mod long_roasts;
pub mod lot;
pub(crate) mod plugin;
#[allow(dead_code)] // some readings are for the station tasks
pub mod quality;
pub mod result;
pub mod room;
pub mod scenarios;
pub mod state;
#[allow(dead_code)] // some readings are for the HUD and station tasks
pub mod thermal;
mod tour;
#[cfg(test)]
mod walk;

#[allow(unused_imports)] // for the station tasks
pub use brief::{Brief, SLICE_BRIEF};
pub use buy::{BuyInput, BuyScreen};
pub use cupping::{CupAction, Tasting};
#[allow(unused_imports)] // the tests use them all
pub use day::{DayEntry, DayLog, EndDay, EndPress, Outcome, Totals};
#[allow(unused_imports)] // for the station tasks
pub use lot::{BRAZIL, COLOMBIA, Lot};
pub use plugin::GamePlugin;
#[allow(unused_imports)] // for the station tasks
pub use quality::{CupResult, DefectKind, QualityReport, cup_score, cupping, roast_quality};
pub use result::{CardGate, ResultAction, ResultCard, result_card};
pub use room::{RoomInput, RoomVisit};
#[allow(unused_imports)]
pub use state::{
    BAG_GRAMS, Bags, Batch, Effect, GameCommand, GameState, Notice, PastCup, Refusal, RoastRecord,
    RoastStep, Stage,
};
#[allow(unused_imports)]
pub use thermal::{CurveSample, Recipe, ThermalModel};
