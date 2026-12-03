//! The Bench station's rules as plain data (slice task 9 of `docs/game-design.md` 6.1):
//! the three confirm steps (Weigh, Bag it, Done), the count-up of the scale, the
//! plain-word verdict on the weight loss and how many filled bags stand on the bench.
//!
//! The loop itself stays in [`GameState`]: Weigh sends [`GameCommand::Weighed`] and
//! Done sends [`GameCommand::Bagged`]. In between, "Bag it" only fills the bags on
//! the bench ([`BenchDesk`]), so the player sees them before the camera moves on.
//! The desk holds nothing about a batch that the game does not: it empties itself
//! whenever the game is not at a weighed Bench.

use super::state::{Bags, Batch, GameCommand, GameState, Stage};
use bevy::prelude::Resource;

/// Seconds the scale takes to count up to the roasted weight.
pub const COUNT_SECS: f32 = 1.5;
/// Seconds the shown bags take to appear on the bench.
pub const FILL_SECS: f32 = 0.9;
/// The most filled bags drawn on the bench; the count text is always exact.
pub const STACK_MAX: u32 = 12;
/// A normal roast loses this share of its green weight, in percent.
pub const NORMAL_LOSS: (f32, f32) = (12.0, 20.0);

/// What the Bench waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchStep {
    /// The tub is on the scale.
    Weigh,
    /// The readout is counting up.
    Weighing,
    /// The weight is in; fill the bags.
    BagIt,
    /// The bags stand on the bench; confirm and go to the cupping table.
    Done,
}

/// The weight loss in tenths of a percent, as it is shown.
fn loss_tenths(loss: f32) -> i32 {
    (loss * 1000.0).round() as i32
}

/// The weight loss in plain words. It judges the number as shown (one decimal).
pub fn verdict(loss: f32) -> &'static str {
    let shown = loss_tenths(loss);
    if shown < (NORMAL_LOSS.0 * 10.0) as i32 {
        "Light loss: a very light roast"
    } else if shown > (NORMAL_LOSS.1 * 10.0) as i32 {
        "Heavy loss: less coffee to sell"
    } else {
        "Normal loss for a roast"
    }
}

/// The numbers of the weigh-in, from the batch's roast record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeighIn {
    pub green_kg: f32,
    pub roasted_kg: f32,
    /// 0..1.
    pub loss: f32,
}

impl WeighIn {
    pub fn of(batch: &Batch) -> Option<Self> {
        batch.roast.as_ref().map(|r| Self {
            green_kg: batch.green_kg,
            roasted_kg: r.roasted_kg,
            loss: r.weight_loss,
        })
    }

    pub fn green_line(&self) -> String {
        format!("Green in     {:.2} kg", self.green_kg)
    }

    pub fn roasted_line(&self) -> String {
        format!("Roasted      {:.2} kg", self.roasted_kg)
    }

    pub fn loss_line(&self) -> String {
        format!("Weight loss  {:.1}%", loss_tenths(self.loss) as f32 / 10.0)
    }

    pub fn verdict_line(&self) -> String {
        format!(
            "{} ({:.0}-{:.0}% is normal).",
            verdict(self.loss),
            NORMAL_LOSS.0,
            NORMAL_LOSS.1
        )
    }
}

/// "30 bags of 340 g, 12 g left over".
pub fn bags_line(bags: Bags) -> String {
    let noun = if bags.count == 1 { "bag" } else { "bags" };
    format!(
        "{} {noun} of {:.0} g, {} g left over",
        bags.count,
        super::state::BAG_GRAMS,
        bags.left_over_g
    )
}

/// The Bench's own progress between the two game commands.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct BenchDesk {
    /// The batch this progress belongs to.
    batch: u32,
    /// Seconds since the weigh-in.
    counted: f32,
    /// Seconds since "Bag it"; `None` before it.
    filled: Option<f32>,
}

/// The batch on the bench: playing, at the Bench stage.
fn at_bench(game: &GameState) -> Option<&Batch> {
    game.batch()
        .filter(|_| game.playing() && game.stage() == Stage::Bench)
}

impl BenchDesk {
    /// Whether this progress is about the weighed batch now on the bench.
    fn current(&self, game: &GameState) -> bool {
        at_bench(game).is_some_and(|b| b.weighed && b.number == self.batch)
    }

    /// Follows the game and lets the animations run. Anything but a weighed batch at
    /// the Bench (a new batch, Done, abort, quit) empties the desk.
    pub fn advance(&mut self, game: &GameState, dt: f32) {
        let Some(batch) = at_bench(game).filter(|b| b.weighed) else {
            *self = Self::default();
            return;
        };
        if self.batch != batch.number {
            *self = Self {
                batch: batch.number,
                ..Self::default()
            };
            return;
        }
        let dt = dt.max(0.0);
        self.counted = (self.counted + dt).min(COUNT_SECS);
        if let Some(t) = &mut self.filled {
            *t = (*t + dt).min(FILL_SECS);
        }
    }

    /// What the Bench waits for; `None` away from the Bench stage.
    pub fn step(&self, game: &GameState) -> Option<BenchStep> {
        let batch = at_bench(game)?;
        Some(if !batch.weighed {
            BenchStep::Weigh
        } else if !self.current(game) || self.counted < COUNT_SECS {
            BenchStep::Weighing
        } else if self.filled.is_none() {
            BenchStep::BagIt
        } else {
            BenchStep::Done
        })
    }

    /// One confirm (Enter or a click on the scale): the next step. Returns the game
    /// command to send, if this step is one.
    pub fn confirm(&mut self, game: &GameState) -> Option<GameCommand> {
        match self.step(game)? {
            BenchStep::Weigh => Some(GameCommand::Weighed),
            // A second confirm does not wait for the count.
            BenchStep::Weighing => {
                if self.current(game) {
                    self.counted = COUNT_SECS;
                }
                None
            }
            BenchStep::BagIt => {
                self.bag_it(game);
                None
            }
            BenchStep::Done => Some(GameCommand::Bagged),
        }
    }

    /// "Bag it": fills the bags. Does nothing before the weight is in.
    pub fn bag_it(&mut self, game: &GameState) {
        if self.step(game) == Some(BenchStep::BagIt) {
            self.filled = Some(0.0);
        }
    }

    /// What the scale reads, in kg: nothing before the weigh-in, counting up after
    /// it, then the roasted weight until the batch leaves the loop. `None` when there
    /// is no roasted batch.
    pub fn reading(&self, game: &GameState) -> Option<f32> {
        let batch = game.batch().filter(|_| game.playing())?;
        let roasted = batch.roast.as_ref()?.roasted_kg;
        match game.stage() {
            Stage::Bench if !batch.weighed || !self.current(game) => Some(0.0),
            Stage::Bench => {
                let t = (self.counted / COUNT_SECS).clamp(0.0, 1.0);
                // Fast at first, settling at the end, like a real scale.
                let eased = 1.0 - (1.0 - t).powi(3);
                Some(if t >= 1.0 { roasted } else { roasted * eased })
            }
            Stage::Cup | Stage::Result => Some(roasted),
            Stage::ChooseLot | Stage::Roast => None,
        }
    }

    /// The filled bags of the batch in hand: after "Bag it" at the Bench, and from
    /// then on until the next batch.
    pub fn bags(&self, game: &GameState) -> Option<Bags> {
        let batch = game.batch().filter(|_| game.playing())?;
        if let Some(bags) = batch.bags {
            return Some(bags);
        }
        (self.current(game) && self.filled.is_some())
            .then(|| batch.roast.as_ref().map(|r| Bags::from_kg(r.roasted_kg)))
            .flatten()
    }

    /// How many bags stand on the bench now: at most [`STACK_MAX`], appearing one by
    /// one after "Bag it".
    pub fn stacked(&self, game: &GameState) -> u32 {
        let Some(bags) = self.bags(game) else {
            return 0;
        };
        let shown = bags.count.min(STACK_MAX);
        match self.filled {
            Some(t) if self.current(game) && t < FILL_SECS => {
                (shown as f32 * t / FILL_SECS).ceil() as u32
            }
            _ => shown,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::lot::{BRAZIL, COLOMBIA, Lot};
    use super::super::thermal::Recipe;
    use super::*;
    use crate::roaster::{RoastCycle, RoastPhase};
    use GameCommand::*;

    /// A game with a cooled, unweighed batch at the Bench, roasted by the real cycle.
    pub(crate) fn at_the_bench(lot: Lot) -> GameState {
        let mut game = GameState::default();
        game.apply(Play).unwrap();
        game.apply(ChooseLot(lot)).unwrap();
        roast(&mut game);
        game
    }

    fn roast(game: &mut GameState) {
        let mut cycle = RoastCycle::default();
        cycle.lot = game.lot().unwrap();
        cycle.recipe = Recipe::default_auto();
        cycle.press_enter();
        for _ in 0..4000 {
            cycle.step(1.0);
            game.observe(&cycle);
            if cycle.phase == RoastPhase::Done {
                break;
            }
        }
        assert_eq!(game.stage(), Stage::Bench);
    }

    fn step(desk: &BenchDesk, game: &GameState) -> BenchStep {
        desk.step(game).unwrap()
    }

    /// Confirms as the app does: the desk, then the game applies what comes out.
    fn confirm(desk: &mut BenchDesk, game: &mut GameState) -> Option<GameCommand> {
        let cmd = desk.confirm(game);
        if let Some(cmd) = cmd {
            game.apply(cmd).unwrap();
        }
        desk.advance(game, 0.0);
        cmd
    }

    #[test]
    fn the_verdict_follows_the_shown_number() {
        assert!(verdict(0.151).starts_with("Normal"));
        assert!(verdict(0.12).starts_with("Normal"));
        assert!(verdict(0.20).starts_with("Normal"));
        assert!(verdict(0.11).starts_with("Light"));
        assert!(verdict(0.23).starts_with("Heavy"));
        // 11.96% shows as 12.0% and reads as normal; 20.06% shows as 20.1%.
        assert!(verdict(0.1196).starts_with("Normal"));
        assert!(verdict(0.2006).starts_with("Heavy"));
    }

    #[test]
    fn the_numbers_are_the_games() {
        for lot in [COLOMBIA, BRAZIL] {
            let game = at_the_bench(lot);
            let b = game.batch().unwrap();
            let r = b.roast.as_ref().unwrap();
            let w = WeighIn::of(b).unwrap();
            assert_eq!(
                (w.green_kg, w.roasted_kg, w.loss),
                (b.green_kg, r.roasted_kg, r.weight_loss)
            );
            assert_eq!(w.green_line(), "Green in     12.00 kg");
            assert!(
                w.roasted_line()
                    .contains(&format!("{:.2} kg", r.roasted_kg))
            );
            assert!(
                w.loss_line()
                    .contains(&format!("{:.1}%", r.weight_loss * 100.0))
            );
            assert!((w.roasted_kg - w.green_kg * (1.0 - w.loss)).abs() < 1e-3);
            assert!(w.verdict_line().ends_with("(12-20% is normal)."));
        }
        let line = bags_line(Bags {
            count: 29,
            left_over_g: 330,
        });
        assert_eq!(line, "29 bags of 340 g, 330 g left over");
        assert!(
            bags_line(Bags {
                count: 1,
                left_over_g: 0
            })
            .starts_with("1 bag of")
        );
    }

    #[test]
    fn weigh_bag_it_done_in_that_order() {
        let mut game = at_the_bench(COLOMBIA);
        let mut desk = BenchDesk::default();
        desk.advance(&game, 1.0);
        assert_eq!(step(&desk, &game), BenchStep::Weigh);
        assert_eq!(desk.reading(&game), Some(0.0));
        assert_eq!((desk.bags(&game), desk.stacked(&game)), (None, 0));
        // "Bag it" before the weigh-in does nothing.
        desk.bag_it(&game);
        assert_eq!(desk.bags(&game), None);

        assert_eq!(confirm(&mut desk, &mut game), Some(Weighed));
        assert_eq!(step(&desk, &game), BenchStep::Weighing);
        desk.bag_it(&game);
        assert_eq!(desk.bags(&game), None, "not while counting");
        let roasted = game.batch().unwrap().roast.as_ref().unwrap().roasted_kg;
        let mut last = 0.0;
        for _ in 0..14 {
            desk.advance(&game, 0.1);
            let now = desk.reading(&game).unwrap();
            assert!(now > last && now < roasted, "{now}");
            last = now;
        }
        desk.advance(&game, 0.2);
        assert_eq!(desk.reading(&game), Some(roasted));
        assert_eq!(step(&desk, &game), BenchStep::BagIt);

        assert_eq!(confirm(&mut desk, &mut game), None, "Bag it is the desk's");
        assert_eq!(step(&desk, &game), BenchStep::Done);
        assert_eq!(game.stage(), Stage::Bench);
        let bags = desk.bags(&game).unwrap();
        assert_eq!(bags, Bags::from_kg(roasted));
        assert!(bags.count > STACK_MAX);
        let mut seen = vec![desk.stacked(&game)];
        for _ in 0..10 {
            desk.advance(&game, 0.1);
            seen.push(desk.stacked(&game));
        }
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert_eq!((seen[0], *seen.last().unwrap()), (0, STACK_MAX));

        assert_eq!(confirm(&mut desk, &mut game), Some(Bagged));
        assert_eq!(game.stage(), Stage::Cup);
        assert_eq!(desk.step(&game), None);
        assert_eq!(desk.confirm(&game), None, "nothing to confirm elsewhere");
        // The bags stay on the bench and the weight on the scale.
        assert_eq!(game.batch().unwrap().bags, Some(bags));
        assert_eq!(desk.bags(&game), Some(bags));
        assert_eq!(desk.stacked(&game), STACK_MAX);
        assert_eq!(desk.reading(&game), Some(roasted));
        game.apply(Cupped).unwrap();
        desk.advance(&game, 0.1);
        assert_eq!(desk.stacked(&game), STACK_MAX);
    }

    #[test]
    fn a_second_confirm_skips_the_count() {
        let mut game = at_the_bench(COLOMBIA);
        let mut desk = BenchDesk::default();
        confirm(&mut desk, &mut game);
        assert_eq!(confirm(&mut desk, &mut game), None);
        assert_eq!(step(&desk, &game), BenchStep::BagIt);
    }

    #[test]
    fn nothing_to_confirm_before_the_bench() {
        let mut desk = BenchDesk::default();
        let mut game = GameState::default();
        assert_eq!(desk.confirm(&game), None);
        game.apply(Play).unwrap();
        assert_eq!(desk.confirm(&game), None);
        game.apply(ChooseLot(COLOMBIA)).unwrap();
        desk.advance(&game, 1.0);
        assert_eq!((desk.step(&game), desk.confirm(&game)), (None, None));
        assert_eq!((desk.reading(&game), desk.stacked(&game)), (None, 0));
    }

    #[test]
    fn the_desk_empties_for_the_next_batch_and_on_quit() {
        let bagged = |game: &mut GameState, desk: &mut BenchDesk| {
            confirm(desk, game);
            confirm(desk, game);
            confirm(desk, game);
            desk.advance(game, FILL_SECS);
            assert_eq!(desk.stacked(game), STACK_MAX);
        };
        let mut game = at_the_bench(COLOMBIA);
        let mut desk = BenchDesk::default();
        bagged(&mut game, &mut desk);
        confirm(&mut desk, &mut game);
        game.apply(Cupped).unwrap();
        // Another batch of the same lot, or another lot.
        for next in [RoastAgain, ChangeLot] {
            let mut game = game.clone();
            let mut desk = desk;
            game.apply(next).unwrap();
            desk.advance(&game, 0.1);
            assert_eq!(desk, BenchDesk::default(), "{next:?}");
            assert_eq!((desk.stacked(&game), desk.reading(&game)), (0, None));
        }
        // Quit between Bag it and Done, and from the Bench of a new playthrough.
        let mut game = at_the_bench(BRAZIL);
        let mut desk = BenchDesk::default();
        bagged(&mut game, &mut desk);
        game.apply(Quit).unwrap();
        // Even before the desk has seen it, nothing of the batch shows.
        assert_eq!((desk.stacked(&game), desk.reading(&game)), (0, None));
        desk.advance(&game, 0.1);
        assert_eq!(desk, BenchDesk::default());
        let game = at_the_bench(BRAZIL);
        desk.advance(&game, 0.1);
        assert_eq!(step(&desk, &game), BenchStep::Weigh);
        assert_eq!(desk.stacked(&game), 0);
    }

    #[test]
    fn an_aborted_roast_leaves_no_bags() {
        let mut game = at_the_bench(COLOMBIA);
        let mut desk = BenchDesk::default();
        confirm(&mut desk, &mut game);
        confirm(&mut desk, &mut game);
        confirm(&mut desk, &mut game);
        confirm(&mut desk, &mut game);
        game.apply(Cupped).unwrap();
        game.apply(RoastAgain).unwrap();
        // Abort mid-roast: the batch is scrapped and the lot reloaded.
        let mut cycle = RoastCycle::default();
        cycle.press_enter();
        cycle.step(1.0);
        game.observe(&cycle);
        cycle.abort();
        game.observe(&cycle);
        desk.advance(&game, 0.1);
        assert_eq!((desk.stacked(&game), desk.reading(&game)), (0, None));
        roast(&mut game);
        desk.advance(&game, 0.1);
        assert_eq!(step(&desk, &game), BenchStep::Weigh);
        assert_eq!(desk.stacked(&game), 0);
    }
}
