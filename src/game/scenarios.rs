//! Scripted roasts as plain data: the kinds of batch the Cupping station and the
//! result card have to read well. The headless tour (`ui/cupping/tour.rs`) plays them
//! in the real app; the tests drive the game and cycle by hand.

use super::thermal::Recipe;
use crate::roaster::RoastCycle;

/// When a scenario's beans are dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropAt {
    /// Roast seconds.
    Time(f32),
    /// Seconds after first crack.
    AfterCrack(f32),
    /// Nobody drops them: the safety limits do.
    Never,
}

/// One way of roasting the batch.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: &'static str,
    pub recipe: Recipe,
    /// Gas and airflow held by hand with Auto roast off, instead of the recipe.
    pub manual: Option<(f32, f32)>,
    pub drop: DropAt,
}

/// Gas and airflow low enough that twenty minutes pass without reaching 235 °C.
const TIMED_OUT: (f32, f32) = (40.0, 50.0);

fn map_gas(f: impl Fn(f32, f32) -> f32) -> Recipe {
    let auto = Recipe::default_auto();
    Recipe {
        gas: auto.gas.iter().map(|&(t, g)| (t, f(t, g))).collect(),
        ..auto
    }
}

/// The four kinds of cup, then the two roasts the safety limits end.
pub fn scenarios() -> Vec<Scenario> {
    let auto = |name, recipe, drop| Scenario {
        name,
        recipe,
        manual: None,
        drop,
    };
    let by_hand = |name, (gas, air): (f32, f32)| Scenario {
        name,
        recipe: Recipe::default_auto(),
        manual: Some((gas, air)),
        drop: DropAt::Never,
    };
    vec![
        auto("great", Recipe::default_auto(), DropAt::Time(540.0)),
        // The gas is cut for a minute in the middle, then pushed to catch up.
        auto(
            "baked",
            map_gas(|t, g| match t {
                210.0 => 0.0,
                270.0.. => g + 15.0,
                _ => g,
            }),
            DropAt::Time(520.0),
        ),
        auto(
            "underdeveloped",
            Recipe::default_auto(),
            DropAt::AfterCrack(5.0),
        ),
        // A hot charge with the airflow shut and the gas held high, then cut. (The
        // charge stays under the 235 °C at which the beans are dropped for you.)
        auto(
            "scorched",
            Recipe {
                charge_temp: 232.0,
                air: vec![(0.0, 0.0)],
                gas: vec![(0.0, 80.0), (200.0, 80.0), (240.0, 30.0)],
                ..Recipe::default_auto()
            },
            DropAt::Time(380.0),
        ),
        by_hand("too_hot", (100.0, 0.0)),
        by_hand("timed_out", TIMED_OUT),
    ]
}

impl Scenario {
    /// Whether it is time to drop the beans of a running roast.
    pub fn ripe(&self, cycle: &RoastCycle) -> bool {
        let t = cycle.heat.elapsed();
        match self.drop {
            DropAt::Time(at) => t >= at,
            DropAt::AfterCrack(after) => cycle
                .heat
                .first_crack_time()
                .is_some_and(|c| t >= c + after),
            DropAt::Never => false,
        }
    }
}

#[cfg(test)]
mod drive {
    use super::*;
    use crate::game::{COLOMBIA, GameCommand, GameState, Lot};
    use crate::roaster::RoastPhase;

    impl Scenario {
        /// The game with this scenario's first batch bagged and poured, driven by hand.
        pub fn poured(&self) -> GameState {
            let mut game = GameState::default();
            game.apply(GameCommand::Play).unwrap();
            self.roast_next(&mut game, Some(COLOMBIA));
            game
        }

        /// Roasts, weighs and bags the next batch: `lot` is bought first when given,
        /// otherwise the loaded one is used.
        pub fn roast_next(&self, game: &mut GameState, lot: Option<Lot>) {
            if let Some(lot) = lot {
                game.apply(GameCommand::ChooseLot(lot)).unwrap();
            }
            let mut cycle = RoastCycle::default();
            cycle.lot = game.lot().expect("a loaded batch");
            cycle.recipe = self.recipe.clone();
            if let Some((gas, air)) = self.manual {
                cycle.auto = false;
                (cycle.gas, cycle.air) = (gas, air);
            }
            for _ in 0..3 {
                cycle.press_enter();
                game.observe(&cycle);
            }
            while cycle.phase == RoastPhase::Roast && !self.ripe(&cycle) {
                cycle.step(0.25);
            }
            if cycle.phase == RoastPhase::Roast {
                cycle.press_enter();
            }
            game.observe(&cycle);
            cycle.step(400.0);
            game.observe(&cycle);
            game.apply(GameCommand::Weighed).unwrap();
            game.apply(GameCommand::Bagged).unwrap();
        }
    }
}
