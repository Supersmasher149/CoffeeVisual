//! What the cupping panel says, as plain data. Every score, note, defect and the advice
//! line is read from the batch's [`CupResult`](crate::game::CupResult) and
//! [`QualityReport`]; the only arithmetic here is formatting (and the points the roast
//! cost, which is the green score minus the cup score).

use crate::game::cupping::{CUPS, CupKind, TARGET_CUP, brew_colour, cup_kind};
use crate::game::{Batch, DefectKind, GameState, QualityReport, Stage, Tasting};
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

/// One part of the roast quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub label: &'static str,
    /// 0..1.
    pub value: f32,
    /// The measurement behind it, when there is one to show.
    pub detail: Option<String>,
}

/// The revealed score.
#[derive(Clone, Debug, PartialEq)]
pub struct Revealed {
    pub score: String,
    pub green: String,
    pub quality: String,
    pub parts: [Part; 4],
    pub notes: String,
    /// One line per defect, in plain words.
    pub defects: Vec<String>,
    pub advice: String,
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
    Result(Box<Revealed>),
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
        Stage::Result if here => View::Result(Box::new(revealed(batch, quality)?)),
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

/// Roast colour on a 0 to 100 scale.
fn points(progress: f32) -> f32 {
    (progress * 100.0).round()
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

fn revealed(batch: &Batch, q: &QualityReport) -> Option<Revealed> {
    let cup = batch.cup.as_ref()?;
    let lost = batch.lot.green_score - cup.score;
    let cap = if q.capped {
        let why = if q.has(DefectKind::Baked) {
            "baked"
        } else {
            "underdeveloped"
        };
        format!(" (capped: {why})")
    } else {
        String::new()
    };
    let development = match q.first_crack {
        Some(_) => format!(
            "{:.0}% after first crack, target {:.0}-{:.0}%",
            q.development_ratio * 100.0,
            q.brief_dtr.0 * 100.0,
            q.brief_dtr.1 * 100.0
        ),
        None => "dropped before first crack".to_owned(),
    };
    let part = |label, value, detail| Part {
        label,
        value,
        detail,
    };
    Some(Revealed {
        score: format!("{:.1}", cup.score),
        green: format!("green {:.1}, roast −{:.1}", batch.lot.green_score, lost),
        quality: format!("Roast quality {:.0}%{cap}", q.total * 100.0),
        parts: [
            part(
                "Colour",
                q.colour,
                Some(format!(
                    "{:.0}, target {:.0}",
                    points(q.progress),
                    points(q.brief_colour)
                )),
            ),
            part("Development", q.development, Some(development)),
            part("Smooth rate of rise", q.smooth_ror, None),
            part("No scorch", q.no_scorch, None),
        ],
        notes: format!("Notes: {}", cup.notes.join(", ")),
        defects: if q.defects.is_empty() {
            vec!["No defects.".to_owned()]
        } else {
            q.defects
                .iter()
                .map(|d| format!("{}: {}.", d.kind.label(), d.reason))
                .collect()
        },
        advice: cup.advice.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::cupping::BATCH_CUP;
    use crate::game::{CupAction, GameCommand, cupping};
    use crate::ui::cupping::tour::{Scenario, scenarios};

    const TRAY: CameraMode = CameraMode::Station(Station::Cupping);

    fn scenario(name: &str) -> Scenario {
        scenarios().into_iter().find(|s| s.name == name).unwrap()
    }

    /// The scenario roasted, bagged and poured through the real cycle and game.
    fn poured(name: &str) -> GameState {
        scenario(name).poured()
    }

    fn taste(game: &mut GameState) -> (CupPanel, Revealed) {
        let mut tasting = Tasting::default();
        tasting.apply(CupAction::Confirm, game);
        let cmd = tasting.apply(CupAction::Confirm, game).expect("revealed");
        game.apply(cmd).unwrap();
        let panel = panel_model(game, &tasting, TRAY).expect("a panel");
        let View::Result(r) = panel.view.clone() else {
            panic!("not revealed: {panel:?}");
        };
        // Everything shown is the batch's own result.
        let batch = game.batch().unwrap();
        let q = &batch.roast.as_ref().unwrap().quality;
        let cup = batch.cup.as_ref().unwrap();
        assert_eq!(*cup, cupping(&batch.lot, q));
        assert_eq!(r.score, format!("{:.1}", cup.score));
        assert_eq!(r.advice, cup.advice);
        for note in &cup.notes {
            assert!(r.notes.contains(note), "{note} in {}", r.notes);
        }
        let values = r.parts.each_ref().map(|p| p.value);
        assert_eq!(values, [q.colour, q.development, q.smooth_ror, q.no_scorch]);
        for d in &q.defects {
            assert!(r.defects.iter().any(|l| l.contains(&d.reason)), "{d:?}");
        }
        (panel, *r)
    }

    #[test]
    fn a_great_roast() {
        let (panel, r) = taste(&mut poured("great"));
        assert_eq!(panel.title, "Cupping batch 1: Colombia");
        assert_eq!(r.defects, ["No defects."]);
        assert!(r.quality.starts_with("Roast quality 9"), "{}", r.quality);
        assert!(!r.quality.contains("capped"));
        assert!(r.notes.contains("caramel and nut"), "{}", r.notes);
        assert!(r.notes.contains("sweet, clean, long finish"), "{}", r.notes);
        assert!(r.green.starts_with("green 84.0, roast −0."), "{}", r.green);
        assert_eq!(panel.swatches[1].caption, "Target: colour 85");
    }

    #[test]
    fn a_baked_roast() {
        let (_, r) = taste(&mut poured("baked"));
        assert_eq!(r.quality, "Roast quality 60% (capped: baked)");
        assert!(
            r.defects[0].starts_with("Baked: RoR crashed at 3:"),
            "{r:?}"
        );
        assert!(r.notes.contains("flat, papery"), "{}", r.notes);
        assert!(r.advice.starts_with("Hold the gas"), "{}", r.advice);
    }

    #[test]
    fn an_underdeveloped_roast() {
        let (panel, r) = taste(&mut poured("underdeveloped"));
        assert!(
            r.defects.iter().any(|d| d.starts_with("Underdeveloped: ")),
            "{r:?}"
        );
        assert!(r.notes.contains("grassy, sour, bready"), "{}", r.notes);
        let dev = r.parts[1].detail.as_ref().unwrap();
        assert!(dev.ends_with("after first crack, target 15-25%"), "{dev}");
        // Plainly paler than the target beside it.
        let (yours, target) = (panel.swatches[0].colour, panel.swatches[1].colour);
        assert!(
            yours[0] + yours[1] > target[0] + target[1] + 0.15,
            "{panel:?}"
        );
    }

    #[test]
    fn a_scorched_roast() {
        let (_, r) = taste(&mut poured("scorched"));
        assert!(
            r.defects
                .iter()
                .any(|d| d.starts_with("Scorching: Drum air passed 240 °C by ")),
            "{r:?}"
        );
        assert!(r.notes.contains("burnt, ashy edges"), "{}", r.notes);
        assert!(r.parts[3].value < 0.8, "{r:?}");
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
        let t = Tasting::default();
        assert_eq!(panel_model(&GameState::default(), &t, TRAY), None);
        let mut game = poured("great");
        let away = panel_model(&game, &t, CameraMode::Photo).unwrap();
        assert_eq!(away.view, View::Away);
        assert!(away.swatches.is_empty());
        taste(&mut game);
        // Off the tray the result card has the screen.
        assert_eq!(panel_model(&game, &t, CameraMode::Photo), None);
        game.apply(GameCommand::RoastAgain).unwrap();
        assert_eq!(panel_model(&game, &t, TRAY), None, "nothing carried over");
    }
}
