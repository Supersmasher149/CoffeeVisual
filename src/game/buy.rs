//! The Buy station's rules (slice task 8), plain data: what is on sale, what a lot
//! card says, which sacks belong to which lot, and the screen's state (the picked and
//! hovered lot, and the short "carry to hopper" cue between buying and the fly-over).
//!
//! `ui/buy.rs` feeds [`BuyScreen`] with [`BuyInput`]s from the mouse and keys and sends
//! the one [`GameCommand::ChooseLot`] it gives back. The lot is bought when the cue
//! ends (or is skipped); what may be bought when stays with [`GameState::check`].

use super::lot::{BRAZIL, COLOMBIA, Lot};
use super::state::{BATCH_KG, GameCommand, GameState};
use bevy::prelude::{Message, Resource};

/// The lots on sale, in card order (Left/Right walk it).
pub const SHELF: [Lot; 2] = [COLOMBIA, BRAZIL];

/// Seconds of the "carry to hopper" cue.
pub const CARRY_SECS: f32 = 1.2;

/// What a lot's card says. Everything comes from the [`Lot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LotCard {
    pub origin: &'static str,
    /// A label only: the slice has no money.
    pub price: String,
    pub score: String,
    /// Moisture and density.
    pub beans: String,
    /// How it roasts, in plain words.
    pub roasts: &'static str,
    pub buy: String,
}

pub fn card(lot: &Lot) -> LotCard {
    LotCard {
        origin: lot.origin,
        price: format!("${:.0}/kg", lot.price_per_kg),
        score: format!("Green score {:.0}", lot.green_score),
        beans: format!(
            "Moisture {:.1}% · {:.2} kg/L",
            lot.moisture * 100.0,
            lot.density
        ),
        roasts: lot.description,
        buy: format!("Buy {}", lot.origin),
    }
}

/// The batch every card sells.
pub fn batch_line() -> String {
    format!("One batch: {BATCH_KG:.0} kg of green beans.")
}

/// The lot a sack belongs to, by the origin stencilled on it. Sacks of other origins
/// are not on sale.
pub fn lot_of_sack(print: &str) -> Option<usize> {
    SHELF
        .iter()
        .position(|l| l.origin.eq_ignore_ascii_case(print))
}

/// What the mouse, the keys and the cards ask of the screen.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuyInput {
    /// The pointer is on a sack of this lot (or on none).
    HoverSack(Option<usize>),
    /// The same for a lot card.
    HoverCard(Option<usize>),
    Select(usize),
    /// Left (-1) or right (+1) along the shelf.
    Step(i32),
    /// Buy this lot, or the picked one.
    Buy(Option<usize>),
    /// Cut the cue short.
    Skip,
}

/// How a lot's sacks and card are lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glow {
    Off,
    Hover,
    Picked,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Carry {
    secs: f32,
    ticks: u32,
}

/// The Buy station's state.
#[derive(Resource, Debug, Default)]
pub struct BuyScreen {
    open: bool,
    picked: usize,
    sack: Option<usize>,
    card: Option<usize>,
    carry: Option<Carry>,
    /// The purchase was sent; nothing more until the screen closes.
    sent: bool,
}

/// Whether the game would take a purchase now (choosing a lot, or swapping the lot of
/// a batch that has not run).
pub fn on_sale(game: &GameState) -> bool {
    game.check(GameCommand::ChooseLot(SHELF[0])).is_ok()
}

impl BuyScreen {
    /// Follows the game and the camera: the screen is open while lots are on sale and
    /// the camera is at (or going to) the Buy station.
    pub fn sync(&mut self, game: &GameState, at_buy: bool) {
        if !on_sale(game) {
            *self = Self::default();
            return;
        }
        if at_buy && !self.open {
            // Start on the loaded lot when swapping, else on the easy one.
            self.picked = game
                .lot()
                .and_then(|l| lot_of_sack(l.origin))
                .unwrap_or_default();
        }
        if !at_buy {
            (self.sack, self.card, self.sent) = (None, None, false);
        }
        self.open = at_buy;
    }

    pub fn open(&self) -> bool {
        self.open
    }

    pub fn picked(&self) -> usize {
        self.picked
    }

    /// The lot being carried to the hopper, and how far (0..1).
    pub fn carrying(&self) -> Option<(usize, f32)> {
        self.carry.map(|c| (self.picked, c.secs / CARRY_SECS))
    }

    /// Whether a key or click may skip the cue: not the one that started it.
    pub fn skippable(&self) -> bool {
        self.carry.is_some_and(|c| c.ticks > 0)
    }

    pub fn glow(&self, lot: usize) -> Glow {
        if !self.open && self.carry.is_none() {
            Glow::Off
        } else if lot == self.picked {
            Glow::Picked
        } else if self.card.or(self.sack) == Some(lot) {
            Glow::Hover
        } else {
            Glow::Off
        }
    }

    /// Takes one input; returns the purchase when this input completes it.
    pub fn input(&mut self, input: BuyInput) -> Option<GameCommand> {
        use BuyInput::*;
        if self.carry.is_some() {
            return (input == Skip).then(|| self.finish()).flatten();
        }
        if !self.open || self.sent {
            return None;
        }
        let known = |l: Option<usize>| l.filter(|i| *i < SHELF.len());
        match input {
            HoverSack(l) => self.sack = known(l),
            HoverCard(l) => self.card = known(l),
            Select(i) => self.picked = known(Some(i)).unwrap_or(self.picked),
            Step(d) => {
                let n = SHELF.len() as i32;
                self.picked = (self.picked as i32 + d).rem_euclid(n) as usize;
            }
            Buy(l) => {
                self.picked = known(l).unwrap_or(self.picked);
                self.carry = Some(Carry {
                    secs: 0.0,
                    ticks: 0,
                });
            }
            Skip => {}
        }
        None
    }

    /// Advances the cue; returns the purchase when it runs out.
    pub fn tick(&mut self, dt: f32) -> Option<GameCommand> {
        let c = self.carry.as_mut()?;
        c.secs += dt;
        c.ticks += 1;
        (c.secs >= CARRY_SECS).then(|| self.finish()).flatten()
    }

    fn finish(&mut self) -> Option<GameCommand> {
        self.carry.take()?;
        self.sent = true;
        Some(GameCommand::ChooseLot(SHELF[self.picked]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BuyInput::*;

    fn choosing() -> GameState {
        let mut g = GameState::default();
        g.apply(GameCommand::Play).unwrap();
        g
    }

    fn open(g: &GameState) -> BuyScreen {
        let mut s = BuyScreen::default();
        s.sync(g, true);
        s
    }

    #[test]
    fn cards_are_read_from_the_lots() {
        let c = card(&COLOMBIA);
        assert_eq!(c.origin, "Colombia");
        assert_eq!(c.price, "$9/kg");
        assert_eq!(c.score, "Green score 84");
        assert_eq!(c.beans, "Moisture 10.5% · 0.72 kg/L");
        assert_eq!(c.roasts, COLOMBIA.description);
        assert_eq!(c.buy, "Buy Colombia");
        let b = card(&BRAZIL);
        assert_eq!((b.price.as_str(), b.roasts), ("$7/kg", BRAZIL.description));
        assert_eq!(b.beans, "Moisture 12.2% · 0.76 kg/L");
        // A changed lot changes its card: nothing is written twice.
        let mut other = BRAZIL;
        other.price_per_kg = 11.0;
        other.description = "Different.";
        assert_eq!(card(&other).price, "$11/kg");
        assert_eq!(card(&other).roasts, "Different.");
        assert!(batch_line().contains("12 kg"));
    }

    #[test]
    fn sacks_map_to_lots_by_their_print() {
        assert_eq!(lot_of_sack("COLOMBIA"), Some(0));
        assert_eq!(lot_of_sack("BRAZIL"), Some(1));
        assert_eq!(lot_of_sack("ETHIOPIA"), None);
        assert_eq!(lot_of_sack("GUATEMALA"), None);
    }

    #[test]
    fn the_screen_is_open_only_at_buy_while_lots_are_on_sale() {
        let demo = GameState::default();
        let mut s = BuyScreen::default();
        s.sync(&demo, true);
        assert!(!s.open(), "not in the demo");
        assert_eq!(s.glow(0), Glow::Off);
        assert_eq!(s.input(Buy(None)), None);
        assert_eq!(s.carrying(), None);

        let mut g = choosing();
        s.sync(&g, false);
        assert!(!s.open(), "not away from Buy");
        s.input(Buy(None));
        assert_eq!(s.carrying(), None);
        s.sync(&g, true);
        assert!(s.open());

        // A loaded batch can still be swapped; the screen starts on its lot.
        g.apply(GameCommand::ChooseLot(BRAZIL)).unwrap();
        let s = open(&g);
        assert!(s.open());
        assert_eq!(s.picked(), 1);
        // A running roast sells nothing.
        let mut cycle = crate::roaster::RoastCycle::default();
        cycle.phase = crate::roaster::RoastPhase::Preheat;
        g.observe(&cycle).unwrap();
        assert!(!open(&g).open());
    }

    #[test]
    fn left_right_select_and_hover() {
        let mut s = open(&choosing());
        assert_eq!(s.picked(), 0, "the easy lot first");
        s.input(Step(1));
        assert_eq!(s.picked(), 1);
        s.input(Step(1));
        assert_eq!(s.picked(), 0, "wraps");
        s.input(Step(-1));
        assert_eq!(s.picked(), 1);
        s.input(Select(0));
        s.input(Select(7));
        assert_eq!(s.picked(), 0);
        s.input(HoverSack(Some(1)));
        assert_eq!((s.glow(0), s.glow(1)), (Glow::Picked, Glow::Hover));
        // The card's own hover wins and leaving it falls back to the sack.
        s.input(HoverCard(Some(0)));
        assert_eq!(s.glow(1), Glow::Off);
        s.input(HoverCard(None));
        assert_eq!(s.glow(1), Glow::Hover);
    }

    #[test]
    fn buying_gives_exactly_one_command() {
        let mut s = open(&choosing());
        assert_eq!(s.input(Buy(Some(1))), None, "the cue comes first");
        assert!(!s.skippable(), "the buying press does not skip");
        // Nothing else changes the purchase while it is carried.
        for i in [Buy(None), Buy(Some(0)), Select(0), Step(1)] {
            assert_eq!(s.input(i), None);
        }
        let mut sent = Vec::new();
        for _ in 0..40 {
            sent.extend(s.tick(0.1));
            sent.extend(s.input(Buy(None)));
        }
        assert_eq!(sent, [GameCommand::ChooseLot(BRAZIL)]);
        assert_eq!(s.input(Skip), None);
        assert_eq!(s.input(Buy(None)), None);
        assert_eq!(s.tick(9.0), None);
        assert_eq!(s.carrying(), None, "and no second cue");
    }

    #[test]
    fn skipping_buys_at_once_and_only_once() {
        let mut s = open(&choosing());
        s.input(Buy(None));
        assert_eq!(s.tick(0.01), None);
        assert!(s.skippable());
        assert_eq!(s.input(Skip), Some(GameCommand::ChooseLot(COLOMBIA)));
        assert_eq!(s.input(Skip), None);
        assert_eq!(s.tick(9.0), None);
    }

    #[test]
    fn quitting_drops_a_carried_sack() {
        let mut g = choosing();
        let mut s = open(&g);
        s.input(Buy(None));
        g.apply(GameCommand::Quit).unwrap();
        s.sync(&g, false);
        assert_eq!(s.carrying(), None);
        assert_eq!(s.tick(9.0), None);
        assert_eq!(s.glow(0), Glow::Off);
    }
}
