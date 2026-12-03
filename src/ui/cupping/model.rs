//! What the cupping panel says, as plain data: the tray's cups before the reveal. The
//! score and everything else after it is the result card's (`game/result.rs`).

use crate::game::cupping::{CUPS, CupKind, TARGET_CUP, brew_colour, cup_kind};
use crate::game::result::colour_points as points;
use crate::game::{GameState, QualityReport, Stage, Tasting};
use crate::roaster::{CameraMode, Station};

/// One of the two cups compared: its caption and brew colour (sRGB).
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub caption: String,
    pub colour: [f32; 3],
}

/// A cup as a button in the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: &'static str,
    pub colour: Option<[f32; 3]>,
    pub picked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// Poured, but the camera is somewhere else.
    Away,
    /// At the tray, before the reveal.
    Taste {
        chips: Vec<Chip>,
        prompt: &'static str,
        can_reveal: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CupPanel {
    pub title: String,
    /// The batch's cup and the target's; empty when away.
    pub swatches: Vec<Swatch>,
    pub view: View,
}

pub const AWAY: &str = "Your coffee is poured. Press 4 (the Cupping tab) to taste it.";

/// The panel for this point of the game with the camera at (or flying to) `camera`.
pub fn panel_model(game: &GameState, tasting: &Tasting, camera: CameraMode) -> Option<CupPanel> {
    if !game.playing() {
        return None;
    }
    let batch = game.batch()?;
    let quality = &batch.roast.as_ref()?.quality;
    let here = camera == CameraMode::Station(Station::Cupping);
    let title = format!("Cupping batch {}: {}", batch.number, batch.lot.origin);
    let view = match game.stage() {
        Stage::Cup if !here => View::Away,
        Stage::Cup => View::Taste {
            chips: chips(quality, tasting.picked()),
            prompt: prompt(tasting.picked()),
            can_reveal: tasting.may_reveal(game),
        },
        // Once tasted, the result card has everything.
        _ => return None,
    };
    let swatches = if view == View::Away {
        Vec::new()
    } else {
        swatches(quality)
    };
    Some(CupPanel {
        title,
        swatches,
        view,
    })
}

fn swatches(q: &QualityReport) -> Vec<Swatch> {
    vec![
        Swatch {
            caption: format!("Your cup: colour {:.0}", points(q.progress)),
            colour: brew_colour(q.progress),
        },
        Swatch {
            caption: format!("Target: colour {:.0}", points(q.brief_colour)),
            colour: brew_colour(q.brief_colour),
        },
    ]
}

fn chips(q: &QualityReport, picked: Option<usize>) -> Vec<Chip> {
    (0..CUPS)
        .map(|cup| {
            let (label, colour) = match cup_kind(cup) {
                CupKind::Batch => ("yours", Some(brew_colour(q.progress))),
                CupKind::Target => ("target", Some(brew_colour(q.brief_colour))),
                CupKind::Empty => ("empty", None),
            };
            Chip {
                label,
                colour,
                picked: picked == Some(cup),
            }
        })
        .collect()
}

pub fn prompt(picked: Option<usize>) -> &'static str {
    match picked.map(cup_kind) {
        None => "Pick your cup: click it, or use Left / Right and Enter.",
        Some(CupKind::Batch) => "Your batch. Press Enter to reveal the score.",
        Some(CupKind::Target) => {
            debug_assert_eq!(picked, Some(TARGET_CUP));
            "That is the target, there to compare. Pick the cup marked yours."
        }
        Some(CupKind::Empty) => "That cup is empty. Pick the cup marked yours.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::cupping::BATCH_CUP;
    use crate::game::scenarios::scenarios;
    use crate::game::{CupAction, GameCommand};

    const TRAY: CameraMode = CameraMode::Station(Station::Cupping);

    /// The scenario roasted, bagged and poured through the real cycle and game.
    fn poured(name: &str) -> GameState {
        scenarios()
            .into_iter()
            .find(|s| s.name == name)
            .unwrap()
            .poured()
    }

    #[test]
    fn the_cups_are_compared_with_the_target() {
        let great = panel_model(&poured("great"), &Tasting::default(), TRAY).unwrap();
        assert_eq!(great.title, "Cupping batch 1: Colombia");
        assert_eq!(great.swatches[1].caption, "Target: colour 85");
        // An underdeveloped cup is plainly paler than the target beside it.
        let pale = panel_model(&poured("underdeveloped"), &Tasting::default(), TRAY).unwrap();
        let (yours, target) = (pale.swatches[0].colour, pale.swatches[1].colour);
        assert!(
            yours[0] + yours[1] > target[0] + target[1] + 0.15,
            "{pale:?}"
        );
    }

    #[test]
    fn before_the_reveal_nothing_is_given_away() {
        let game = poured("baked");
        let mut tasting = Tasting::default();
        let view = |t: &Tasting| panel_model(&game, t, TRAY).unwrap().view;
        let View::Taste {
            chips,
            prompt: p,
            can_reveal,
        } = view(&tasting)
        else {
            panic!()
        };
        assert!(!can_reveal && p.starts_with("Pick your cup"));
        let labels: Vec<_> = chips.iter().map(|c| c.label).collect();
        assert_eq!(
            labels,
            ["empty", "empty", "yours", "target", "empty", "empty"]
        );
        assert!(chips.iter().all(|c| !c.picked));
        for (cup, start) in [(TARGET_CUP, "That is the target"), (0, "That cup is empty")] {
            tasting.apply(CupAction::Pick(cup), &game);
            let View::Taste {
                chips,
                prompt: p,
                can_reveal,
            } = view(&tasting)
            else {
                panic!()
            };
            assert!(
                !can_reveal && p.starts_with(start) && chips[cup].picked,
                "{p}"
            );
        }
        tasting.apply(CupAction::Pick(BATCH_CUP), &game);
        assert!(matches!(
            view(&tasting),
            View::Taste {
                can_reveal: true,
                ..
            }
        ));
    }

    #[test]
    fn where_the_panel_shows() {
        let mut t = Tasting::default();
        assert_eq!(panel_model(&GameState::default(), &t, TRAY), None);
        let mut game = poured("great");
        let away = panel_model(&game, &t, CameraMode::Photo).unwrap();
        assert_eq!(away.view, View::Away);
        assert!(away.swatches.is_empty());
        t.apply(CupAction::Confirm, &game);
        let cmd = t.apply(CupAction::Confirm, &game).expect("revealed");
        game.apply(cmd).unwrap();
        // Once tasted, the result card has the screen, wherever the camera is.
        assert_eq!(panel_model(&game, &t, TRAY), None);
        assert_eq!(panel_model(&game, &t, CameraMode::Photo), None);
        game.apply(GameCommand::RoastAgain).unwrap();
        assert_eq!(panel_model(&game, &t, TRAY), None, "nothing carried over");
    }
}
