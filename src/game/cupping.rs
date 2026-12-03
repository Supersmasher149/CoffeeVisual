//! The Cupping station's rules (slice task 10 of `docs/game-design.md` 6.1) as plain
//! data: what stands on the tray, which cup the player has picked, when the score may
//! be revealed and when the station borrows the arrow keys. It scores nothing: the
//! score, notes and advice are the [`CupResult`](super::quality::CupResult) that
//! `GameCommand::Cupped` makes in `state.rs`.

use super::state::{GameCommand, GameState, Stage};
use crate::roaster::{CameraMode, Station};
use bevy::prelude::{Message, Resource};

/// Cups on the tray, numbered 0.. from its left end.
pub const CUPS: usize = 6;
/// The cup the new batch is poured into.
pub const BATCH_CUP: usize = 2;
/// Beside it: a reference cup roasted to the brief's target colour.
pub const TARGET_CUP: usize = 3;

/// What is in a cup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CupKind {
    Batch,
    Target,
    Empty,
}

pub fn cup_kind(cup: usize) -> CupKind {
    match cup {
        BATCH_CUP => CupKind::Batch,
        TARGET_CUP => CupKind::Target,
        _ => CupKind::Empty,
    }
}

/// What the player does at the tray (a cup, a panel button or a key).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CupAction {
    /// Pick this cup.
    Pick(usize),
    /// Left / Right: the next cup that way; the first press lands on the batch's cup.
    Step(i32),
    /// Enter: pick the batch's cup if none is picked, otherwise reveal.
    Confirm,
    /// The Reveal button.
    Reveal,
}

/// Where the player is with the cups of the current batch.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tasting {
    picked: Option<usize>,
    /// `Cupped` has gone out for this batch.
    sent: bool,
}

impl Tasting {
    pub fn picked(&self) -> Option<usize> {
        self.picked
    }

    /// Forgets everything once the game has left the cups: nothing of one batch
    /// reaches the next.
    pub fn follow(&mut self, game: &GameState) {
        if !poured(game) {
            *self = Self::default();
        }
    }

    pub fn may_reveal(&self, game: &GameState) -> bool {
        !self.sent && self.picked == Some(BATCH_CUP) && game.check(GameCommand::Cupped).is_ok()
    }

    /// Carries out an action. Returns `Cupped` at most once per batch, and only with
    /// the batch's own cup picked.
    pub fn apply(&mut self, action: CupAction, game: &GameState) -> Option<GameCommand> {
        if self.sent || game.stage() != Stage::Cup {
            return None;
        }
        match action {
            CupAction::Pick(cup) if cup < CUPS => self.picked = Some(cup),
            CupAction::Pick(_) => {}
            CupAction::Step(by) => {
                self.picked = Some(match self.picked {
                    None => BATCH_CUP,
                    Some(cup) => (cup as i32 + by).rem_euclid(CUPS as i32) as usize,
                });
            }
            CupAction::Confirm if self.picked.is_none() => self.picked = Some(BATCH_CUP),
            CupAction::Confirm | CupAction::Reveal => {
                if self.may_reveal(game) {
                    self.sent = true;
                    return Some(GameCommand::Cupped);
                }
            }
        }
        None
    }
}

/// The batch is in the cups: bagged and waiting to be tasted, or tasted.
pub fn poured(game: &GameState) -> bool {
    game.playing() && matches!(game.stage(), Stage::Cup | Stage::Result)
}

/// Whether Left, Right and Enter work the cups: only at the Cupping station, landed,
/// with an untasted batch.
pub fn cup_keys(game: &GameState, camera: CameraMode, flying: bool) -> bool {
    !flying && game.stage() == Stage::Cup && at_the_tray(game, camera)
}

/// Whether the station has the arrow keys, so they must not turn the gas and airflow
/// dials. `camera` is where the camera is or is flying to.
pub fn holds_arrows(game: &GameState, camera: CameraMode) -> bool {
    at_the_tray(game, camera)
}

fn at_the_tray(game: &GameState, camera: CameraMode) -> bool {
    poured(game) && camera == CameraMode::Station(Station::Cupping)
}

/// The colour of the brew in a cup, sRGB, from roast progress (the number the brief's
/// target colour uses): pale straw when light, red-brown at medium, near black dark.
/// Steeper than the bean ramp, so a miss is plain to see beside the target.
pub fn brew_colour(progress: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 6] = [
        (0.0, [0.68, 0.66, 0.36]),
        (0.45, [0.76, 0.56, 0.22]),
        (0.65, [0.66, 0.37, 0.12]),
        (0.85, [0.40, 0.18, 0.07]),
        (0.95, [0.23, 0.10, 0.05]),
        (1.0, [0.12, 0.06, 0.035]),
    ];
    let s = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    for w in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if s <= b {
            let k = (s - a) / (b - a);
            return [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * k);
        }
    }
    STOPS[STOPS.len() - 1].1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::lot::COLOMBIA;
    use crate::roaster::RoastCycle;
    use CupAction::*;

    /// A game with one batch bagged and poured.
    fn at_cup() -> GameState {
        let mut game = GameState::default();
        let mut cycle = RoastCycle::default();
        game.apply(GameCommand::Play).unwrap();
        game.apply(GameCommand::ChooseLot(COLOMBIA)).unwrap();
        roast(&mut game, &mut cycle);
        game
    }

    /// From a loaded batch to the cups.
    fn roast(game: &mut GameState, cycle: &mut RoastCycle) {
        cycle.abort();
        for _ in 0..3 {
            cycle.press_enter();
            game.observe(cycle);
        }
        for secs in [540.0, 400.0] {
            cycle.step(secs);
            game.observe(cycle);
        }
        game.apply(GameCommand::Weighed).unwrap();
        game.apply(GameCommand::Bagged).unwrap();
    }

    #[test]
    fn one_batch_cup_and_one_target_beside_it() {
        let kinds: Vec<CupKind> = (0..CUPS).map(cup_kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == CupKind::Batch).count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == CupKind::Target).count(), 1);
        assert_eq!(BATCH_CUP.abs_diff(TARGET_CUP), 1);
    }

    #[test]
    fn only_the_batch_cup_reveals_and_cupped_goes_out_once() {
        let game = at_cup();
        let mut t = Tasting::default();
        assert_eq!(t.apply(Reveal, &game), None, "nothing picked");
        for cup in (0..CUPS).filter(|c| *c != BATCH_CUP) {
            t.apply(Pick(cup), &game);
            assert_eq!(t.apply(Reveal, &game), None, "cup {cup}");
            assert_eq!(t.apply(Confirm, &game), None, "cup {cup}");
        }
        t.apply(Pick(BATCH_CUP), &game);
        t.apply(Pick(99), &game);
        assert_eq!(t.picked(), Some(BATCH_CUP));
        assert!(t.may_reveal(&game));
        assert_eq!(t.apply(Reveal, &game), Some(GameCommand::Cupped));
        // The command has not been carried out yet: pressing again sends nothing.
        for a in [Reveal, Confirm, Step(1), Pick(0)] {
            assert_eq!(t.apply(a, &game), None, "{a:?}");
        }
        assert_eq!(t.picked(), Some(BATCH_CUP));
        assert!(!t.may_reveal(&game));
    }

    #[test]
    fn arrows_walk_the_tray_and_enter_picks_then_reveals() {
        let game = at_cup();
        let mut t = Tasting::default();
        t.apply(Step(-1), &game);
        assert_eq!(t.picked(), Some(BATCH_CUP), "the first press");
        t.apply(Step(1), &game);
        assert_eq!(t.picked(), Some(TARGET_CUP));
        for _ in 0..CUPS - TARGET_CUP {
            t.apply(Step(1), &game);
        }
        assert_eq!(t.picked(), Some(0), "wraps");
        t.apply(Step(-1), &game);
        assert_eq!(t.picked(), Some(CUPS - 1));
        let mut t = Tasting::default();
        assert_eq!(t.apply(Confirm, &game), None);
        assert_eq!(t.picked(), Some(BATCH_CUP));
        assert_eq!(t.apply(Confirm, &game), Some(GameCommand::Cupped));
    }

    #[test]
    fn nothing_works_outside_the_cup_stage_and_a_new_batch_starts_clean() {
        let mut game = GameState::default();
        let mut t = Tasting::default();
        assert_eq!(t.apply(Confirm, &game), None);
        assert_eq!(t, Tasting::default());
        game = at_cup();
        t.apply(Confirm, &game);
        let cmd = t.apply(Confirm, &game).unwrap();
        game.apply(cmd).unwrap();
        t.follow(&game);
        assert_eq!(t.picked(), Some(BATCH_CUP), "kept while the result shows");
        assert_eq!(t.apply(Step(1), &game), None);
        assert_eq!(t.picked(), Some(BATCH_CUP));
        for leave in [GameCommand::RoastAgain, GameCommand::Quit] {
            let mut game = game.clone();
            let mut t = t;
            game.apply(leave).unwrap();
            t.follow(&game);
            assert_eq!(t, Tasting::default(), "{leave:?}");
        }
        // The second batch is picked and revealed afresh.
        game.apply(GameCommand::RoastAgain).unwrap();
        t.follow(&game);
        roast(&mut game, &mut RoastCycle::default());
        assert_eq!(t.apply(Reveal, &game), None);
        t.apply(Confirm, &game);
        assert_eq!(t.apply(Confirm, &game), Some(GameCommand::Cupped));
    }

    #[test]
    fn the_keys_belong_to_the_tray_only() {
        use CameraMode::{Photo, Station as At};
        let demo = GameState::default();
        let cup = at_cup();
        let mut result = cup.clone();
        result.apply(GameCommand::Cupped).unwrap();
        let mut choosing = GameState::default();
        choosing.apply(GameCommand::Play).unwrap();
        let tray = At(Station::Cupping);
        let cameras = Station::ALL.map(At).into_iter().chain([Photo]);
        for camera in cameras {
            for (name, game) in [
                ("demo", &demo),
                ("choosing", &choosing),
                ("cup", &cup),
                ("result", &result),
            ] {
                let here = camera == tray;
                assert_eq!(
                    cup_keys(game, camera, false),
                    here && name == "cup",
                    "{name} {camera:?}"
                );
                assert!(!cup_keys(game, camera, true), "not during a fly-over");
                assert_eq!(
                    holds_arrows(game, camera),
                    here && (name == "cup" || name == "result"),
                    "{name} {camera:?}"
                );
            }
        }
    }

    #[test]
    fn the_brew_darkens_with_the_roast() {
        let light = |c: [f32; 3]| 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
        let mut last = f32::MAX;
        for i in 0..=20 {
            let now = light(brew_colour(i as f32 / 20.0));
            assert!(now < last, "step {i}");
            last = now;
        }
        assert_eq!(brew_colour(f32::NAN), brew_colour(0.0));
        assert_eq!(brew_colour(2.0), brew_colour(1.0));
        // An underdeveloped cup is plainly paler than the target's.
        assert!(light(brew_colour(0.6)) > 1.5 * light(brew_colour(0.85)));
    }
}
