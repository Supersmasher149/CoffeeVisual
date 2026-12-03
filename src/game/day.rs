//! The day's log and End day (slice task 12 of `docs/game-design.md` 6.1) as plain
//! data: one line per batch that left the loop, cupped or thrown out, the totals over
//! them, and when the log may be cleared. Nothing is scored here: every number is copied
//! from the batch when the [`Effect`](super::state::Effect) that ends it is applied.
//!
//! The log lives as long as the app: it outlasts Quit and Play, and only End day clears
//! it. Nothing is saved.

use super::quality::{DefectKind, QualityReport};
use super::state::{Bags, Batch, GameState, RoastStep, Stage};
use bevy::prelude::Resource;

/// What became of a batch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Roasted, bagged and tasted.
    Cupped {
        roasted_kg: f32,
        bags: Bags,
        score: f32,
        /// The worst defect; `None` is a clean roast.
        defect: Option<DefectKind>,
    },
    /// Thrown out once its beans were in the drum: no bags, no score.
    Scrapped,
}

/// One line of the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayEntry {
    /// The lot's origin.
    pub lot: &'static str,
    pub green_kg: f32,
    pub outcome: Outcome,
}

impl DayEntry {
    /// The line of a batch that has just been tasted; `None` before that.
    pub fn cupped(batch: &Batch) -> Option<Self> {
        let roast = batch.roast.as_ref()?;
        Some(Self {
            lot: batch.lot.origin,
            green_kg: batch.green_kg,
            outcome: Outcome::Cupped {
                roasted_kg: roast.roasted_kg,
                bags: batch.bags?,
                score: batch.cup.as_ref()?.score,
                defect: main_defect(&roast.quality),
            },
        })
    }

    pub fn scrapped(batch: &Batch) -> Self {
        Self {
            lot: batch.lot.origin,
            green_kg: batch.green_kg,
            outcome: Outcome::Scrapped,
        }
    }
}

/// The worst defect of a roast; the first reported one on a tie.
pub fn main_defect(q: &QualityReport) -> Option<DefectKind> {
    q.defects
        .iter()
        .reduce(|a, b| if b.severity > a.severity { b } else { a })
        .map(|d| d.kind)
}

/// Sums over the whole log, however much of it is on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub batches: usize,
    pub cupped: usize,
    pub scrapped: usize,
    /// Green and roasted weight of the cupped batches, and their bags.
    pub green_kg: f32,
    pub roasted_kg: f32,
    pub bags: u32,
    /// Green weight thrown out with the scrapped ones.
    pub scrapped_kg: f32,
    /// The best cup score and its lot; the earlier batch on a tie.
    pub best: Option<(f32, &'static str)>,
}

impl Totals {
    /// Weight loss over the cupped batches, 0..1.
    pub fn loss(&self) -> Option<f32> {
        (self.green_kg > 0.0).then(|| 1.0 - self.roasted_kg / self.green_kg)
    }
}

/// The batches of the day, oldest first.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct DayLog {
    day: u32,
    entries: Vec<DayEntry>,
}

impl Default for DayLog {
    fn default() -> Self {
        Self {
            day: 1,
            entries: Vec::new(),
        }
    }
}

impl DayLog {
    /// 1 until the first End day.
    pub fn day(&self) -> u32 {
        self.day
    }

    pub fn entries(&self) -> &[DayEntry] {
        &self.entries
    }

    pub fn add(&mut self, entry: DayEntry) {
        self.entries.push(entry);
    }

    pub fn totals(&self) -> Totals {
        let mut t = Totals::default();
        for e in &self.entries {
            t.batches += 1;
            match e.outcome {
                Outcome::Cupped {
                    roasted_kg,
                    bags,
                    score,
                    ..
                } => {
                    t.cupped += 1;
                    t.green_kg += e.green_kg;
                    t.roasted_kg += roasted_kg;
                    t.bags += bags.count;
                    if t.best.is_none_or(|(best, _)| score > best) {
                        t.best = Some((score, e.lot));
                    }
                }
                Outcome::Scrapped => {
                    t.scrapped += 1;
                    t.scrapped_kg += e.green_kg;
                }
            }
        }
        t
    }

    /// Why the day cannot end now; `None` when it can. A batch that is past the roast
    /// but not tasted yet does not hold it up: it is logged on the next day.
    pub fn end_refusal(&self, game: &GameState) -> Option<&'static str> {
        if !game.playing() {
            return Some("Play the game first.");
        }
        if game.stage() == Stage::Roast {
            match game.step() {
                RoastStep::Heating { .. } => {
                    return Some("A roast is running: finish or abort it first.");
                }
                RoastStep::Cooling => return Some("The beans are still cooling."),
                RoastStep::Loaded => {}
            }
        }
        self.entries
            .is_empty()
            .then_some("Nothing to clear: no batches yet.")
    }

    fn end(&mut self) {
        self.day += 1;
        self.entries.clear();
    }
}

/// The second press of End day counts from this long after the first (a double click
/// is one press), and for this long.
pub const CONFIRM_AFTER: f32 = 0.5;
pub const CONFIRM_WITHIN: f32 = 6.0;

/// What a press of End day did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndPress {
    Refused(&'static str),
    /// The first press: a second one ends the day.
    Asked,
    /// Too soon after the first one to be meant.
    TooSoon,
    Ended,
}

/// The wait for the second press.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct EndDay {
    /// Seconds since the first press, and how many batches it was about.
    asked: Option<(f32, usize)>,
}

impl EndDay {
    /// Whether a second press is being waited for.
    pub fn asking(&self) -> bool {
        self.asked.is_some()
    }

    /// Follows the game by `dt` real seconds. `here`: the camera is at the Room with
    /// nothing open over it. Leaving, a new batch in the log, a roast starting or time
    /// running out takes the question back.
    pub fn follow(&mut self, log: &DayLog, game: &GameState, here: bool, dt: f32) {
        self.asked = self.asked.and_then(|(age, batches)| {
            let age = age + dt.max(0.0);
            let same = batches == log.entries.len() && log.end_refusal(game).is_none();
            (here && same && age <= CONFIRM_WITHIN).then_some((age, batches))
        });
    }

    /// The button or the key.
    pub fn press(&mut self, log: &mut DayLog, game: &GameState) -> EndPress {
        if let Some(why) = log.end_refusal(game) {
            self.asked = None;
            return EndPress::Refused(why);
        }
        match self.asked {
            None => {
                self.asked = Some((0.0, log.entries.len()));
                EndPress::Asked
            }
            Some((age, _)) if age < CONFIRM_AFTER => EndPress::TooSoon,
            Some(_) => {
                self.asked = None;
                log.end();
                EndPress::Ended
            }
        }
    }
}

#[cfg(test)]
#[path = "day_tests.rs"]
mod tests;
