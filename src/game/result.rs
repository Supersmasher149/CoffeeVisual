//! The result card (slice task 11 of `docs/game-design.md` 6.1) as plain data: what it
//! says about the finished batch and when its keys may act. Every number is read from
//! the [`GameState`]'s batch (its [`RoastRecord`](super::state::RoastRecord), bags and
//! [`CupResult`](super::quality::CupResult)); nothing is scored here.

use super::bench::{WeighIn, bags_line};
use super::lot::Lot;
use super::quality::{Defect, QualityReport, fmt_time};
use super::state::{GameCommand, GameState, PastCup, Stage};
use super::thermal::CurveSample;
use bevy::prelude::{Message, Resource};

/// One part of the roast quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub label: &'static str,
    /// 0..1.
    pub value: f32,
    /// The measurement behind it, when there is one to show.
    pub detail: Option<String>,
}

/// The recorded roast, for the small graph.
#[derive(Clone, Debug, PartialEq)]
pub struct CardCurve {
    pub samples: Vec<CurveSample>,
    pub turning_point: Option<(f32, f32)>,
    pub first_crack: Option<f32>,
    pub defects: Vec<Defect>,
}

/// Everything the card says.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultCard {
    pub number: u32,
    pub lot: Lot,
    pub title: String,
    /// How the roast ended, when and how hot.
    pub ended: String,
    /// "What to change next time": the card's headline.
    pub advice: String,
    pub score: String,
    pub green: String,
    /// The last batch of the same lot tasted in this playthrough.
    pub previous: Option<String>,
    pub quality: String,
    pub parts: [Part; 4],
    /// Roast colour (progress 0..1) of this batch and of the brief's target.
    pub colour: f32,
    pub target_colour: f32,
    /// First crack and the development after it.
    pub development: String,
    /// Weight in, weight out, loss and its verdict.
    pub weights: [String; 4],
    pub bags: String,
    pub notes: String,
    /// One line per defect, in plain words; "No defects." when there is none.
    pub defects: Vec<String>,
    pub clean: bool,
    pub curve: CardCurve,
}

/// Roast colour on a 0 to 100 scale.
pub fn colour_points(progress: f32) -> f32 {
    (progress * 100.0).round()
}

/// The card for the batch in hand: only at the result, with everything recorded.
pub fn result_card(game: &GameState) -> Option<ResultCard> {
    if !game.playing() || game.stage() != Stage::Result {
        return None;
    }
    let batch = game.batch()?;
    let roast = batch.roast.as_ref()?;
    let cup = batch.cup.as_ref()?;
    let bags = batch.bags?;
    let q = &roast.quality;
    let weigh = WeighIn::of(batch)?;
    let drop_bt = roast.curve.last().map_or(0.0, |s| s.bt);
    let development = match q.first_crack {
        Some(t) => format!(
            "First crack {}, then {} of development ({:.0}%)",
            fmt_time(t),
            fmt_time(q.drop_time - t),
            q.development_ratio * 100.0
        ),
        None => "No first crack: there was no development".to_owned(),
    };
    Some(ResultCard {
        number: batch.number,
        lot: batch.lot,
        title: format!("Result: batch {}, {}", batch.number, batch.lot.origin),
        ended: format!(
            "{}. In the drum {}, out at {:.0} °C.",
            roast.end.message(),
            fmt_time(q.drop_time),
            drop_bt
        ),
        advice: cup.advice.clone(),
        score: format!("{:.1}", cup.score),
        green: format!(
            "green {:.1}, roast −{:.1}",
            batch.lot.green_score,
            batch.lot.green_score - cup.score
        ),
        previous: batch.previous.map(|p| previous_line(p, cup.score)),
        quality: quality_line(q),
        parts: parts(q),
        colour: q.progress,
        target_colour: q.brief_colour,
        development,
        weights: [
            weigh.green_line(),
            weigh.roasted_line(),
            weigh.loss_line(),
            weigh.verdict_line(),
        ],
        bags: bags_line(bags),
        notes: format!("Notes: {}", cup.notes.join(", ")),
        defects: if q.defects.is_empty() {
            vec!["No defects.".to_owned()]
        } else {
            q.defects
                .iter()
                .map(|d| format!("{}: {}.", d.kind.label(), d.reason))
                .collect()
        },
        clean: q.defects.is_empty(),
        curve: CardCurve {
            samples: roast.curve.clone(),
            turning_point: roast.turning_point,
            first_crack: q.first_crack,
            defects: q.defects.clone(),
        },
    })
}

fn previous_line(p: PastCup, now: f32) -> String {
    // Compare what is printed, so equal scores never read as a change.
    let tenths = |v: f32| (v * 10.0).round() as i32;
    let change = match tenths(now) - tenths(p.score) {
        0 => "same".to_owned(),
        d if d > 0 => format!("now +{:.1}", d as f32 / 10.0),
        d => format!("now −{:.1}", -d as f32 / 10.0),
    };
    format!("Batch {} of this lot: {:.1} ({change})", p.number, p.score)
}

fn quality_line(q: &QualityReport) -> String {
    let cap = match q.capped_by {
        Some(kind) => format!(" (capped: {})", kind.label().to_lowercase()),
        None => String::new(),
    };
    format!("Roast quality {:.0}%{cap}", q.total * 100.0)
}

fn parts(q: &QualityReport) -> [Part; 4] {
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
    [
        part(
            "Colour",
            q.colour,
            Some(format!(
                "{:.0}, target {:.0}",
                colour_points(q.progress),
                colour_points(q.brief_colour)
            )),
        ),
        part("Development", q.development, Some(development)),
        part("Smooth rate of rise", q.smooth_ror, None),
        part("No scorch", q.no_scorch, None),
    ]
}

// ------------------------------------------------------------------ keys

/// What the player does with the card (a button or a key).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultAction {
    RoastAgain,
    ChangeLot,
}

impl ResultAction {
    fn command(self) -> GameCommand {
        match self {
            Self::RoastAgain => GameCommand::RoastAgain,
            Self::ChangeLot => GameCommand::ChangeLot,
        }
    }
}

/// Seconds the card must have been up before it takes anything.
pub const ARM_SECS: f32 = 1.0;
/// Seconds without a press of its keys before a key acts: someone still tapping Enter
/// from the cups does not skip the card.
pub const QUIET_SECS: f32 = 0.6;

/// When the card's keys and buttons may act.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct CardGate {
    /// The batch the card is for; `None` while there is no result.
    batch: Option<u32>,
    age: f32,
    quiet: f32,
    sent: bool,
}

impl Default for CardGate {
    fn default() -> Self {
        Self {
            batch: None,
            age: 0.0,
            quiet: QUIET_SECS,
            sent: false,
        }
    }
}

impl CardGate {
    /// Follows the game by `dt` real seconds. `settled`: the camera is still and no
    /// pop-up covers the card; only then does it count as being read.
    pub fn follow(&mut self, game: &GameState, dt: f32, settled: bool) {
        let batch = game
            .batch()
            .filter(|_| game.playing() && game.stage() == Stage::Result)
            .map(|b| b.number);
        if batch != self.batch {
            *self = Self {
                batch,
                ..Self::default()
            };
            return;
        }
        if batch.is_some() && settled {
            self.age = (self.age + dt.max(0.0)).min(ARM_SECS);
            self.quiet = (self.quiet + dt.max(0.0)).min(QUIET_SECS);
        }
    }

    /// Whether the buttons are live.
    pub fn armed(&self) -> bool {
        self.batch.is_some() && !self.sent && self.age >= ARM_SECS
    }

    /// A button was pressed. At most one command per card.
    pub fn press(&mut self, action: ResultAction, game: &GameState) -> Option<GameCommand> {
        let command = action.command();
        if !self.armed() || game.stage() != Stage::Result || game.check(command).is_err() {
            return None;
        }
        self.sent = true;
        Some(command)
    }

    /// One of the card's keys went down. `ignored`: it landed a fly-over or a pop-up
    /// is open. Every press, taken or not, restarts the quiet time.
    pub fn key(
        &mut self,
        action: ResultAction,
        game: &GameState,
        ignored: bool,
    ) -> Option<GameCommand> {
        let rested = self.quiet >= QUIET_SECS;
        self.quiet = 0.0;
        if ignored || !rested {
            return None;
        }
        self.press(action, game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::cupping::BATCH_CUP;
    use crate::game::scenarios::{Scenario, scenarios};
    use crate::game::{BRAZIL, COLOMBIA, CupAction, Tasting, cupping};

    fn tasted(name: &str) -> GameState {
        let scenario: Scenario = scenarios().into_iter().find(|s| s.name == name).unwrap();
        let mut game = scenario.poured();
        taste(&mut game);
        game
    }

    fn taste(game: &mut GameState) {
        let mut tasting = Tasting::default();
        tasting.apply(CupAction::Pick(BATCH_CUP), game);
        let cmd = tasting.apply(CupAction::Reveal, game).expect("revealed");
        game.apply(cmd).unwrap();
    }

    /// The card, checked line by line against the record it is read from.
    fn card(game: &GameState) -> ResultCard {
        let card = result_card(game).expect("a card");
        let batch = game.batch().unwrap();
        let roast = batch.roast.as_ref().unwrap();
        let q = &roast.quality;
        let cup = batch.cup.as_ref().unwrap();
        assert_eq!(*cup, cupping(&batch.lot, q));
        assert!(card.title.contains(batch.lot.origin));
        assert_eq!(card.advice, cup.advice);
        assert_eq!(card.score, format!("{:.1}", cup.score));
        assert!(
            card.ended.starts_with(roast.end.message()),
            "{}",
            card.ended
        );
        assert_eq!(
            card.parts.each_ref().map(|p| p.value),
            [q.colour, q.development, q.smooth_ror, q.no_scorch]
        );
        assert_eq!(card.curve.samples, roast.curve);
        assert_eq!(card.curve.first_crack, q.first_crack);
        assert_eq!(card.curve.defects, q.defects);
        assert_eq!(card.curve.turning_point, roast.turning_point);
        assert!(card.curve.turning_point.is_some());
        for note in &cup.notes {
            assert!(card.notes.contains(note), "{note} in {}", card.notes);
        }
        for d in &q.defects {
            assert!(card.defects.iter().any(|l| l.contains(&d.reason)), "{d:?}");
        }
        assert_eq!(card.clean, q.defects.is_empty());
        assert!(
            card.weights[0].starts_with("Green in"),
            "{:?}",
            card.weights
        );
        assert!(card.weights[0].ends_with("12.00 kg"), "{:?}", card.weights);
        let out = format!("{:.2} kg", roast.roasted_kg);
        assert!(card.weights[1].ends_with(&out), "{:?}", card.weights);
        let loss = format!("{:.1}%", roast.weight_loss * 100.0);
        assert!(card.weights[2].ends_with(&loss), "{:?}", card.weights);
        assert_eq!(card.bags, bags_line(batch.bags.unwrap()));
        card
    }

    #[test]
    fn a_great_roast() {
        let c = card(&tasted("great"));
        assert_eq!(c.title, "Result: batch 1, Colombia");
        assert_eq!(c.defects, ["No defects."]);
        assert!(c.quality.starts_with("Roast quality 9"), "{}", c.quality);
        assert!(c.ended.starts_with("Auto roast dropped"), "{}", c.ended);
        assert!(c.ended.contains("9:00"), "{}", c.ended);
        assert!(c.notes.contains("caramel and nut"), "{}", c.notes);
        assert!(c.green.starts_with("green 84.0, roast −0."), "{}", c.green);
        assert!(
            c.development.starts_with("First crack 7:"),
            "{}",
            c.development
        );
        assert_eq!(c.previous, None);
    }

    #[test]
    fn a_baked_roast() {
        let c = card(&tasted("baked"));
        assert_eq!(c.quality, "Roast quality 60% (capped: baked)");
        assert!(
            c.defects[0].starts_with("Baked: RoR crashed at 3:"),
            "{c:?}"
        );
        assert!(c.advice.starts_with("Hold the gas"), "{}", c.advice);
        assert!(c.ended.starts_with("You dropped"), "{}", c.ended);
    }

    #[test]
    fn an_underdeveloped_roast() {
        let c = card(&tasted("underdeveloped"));
        assert!(
            c.defects.iter().any(|d| d.starts_with("Underdeveloped: ")),
            "{c:?}"
        );
        assert!(c.notes.contains("grassy, sour, bready"), "{}", c.notes);
        assert!(c.colour + 0.1 < c.target_colour, "paler than the target");
    }

    #[test]
    fn a_scorched_roast() {
        let c = card(&tasted("scorched"));
        assert!(
            c.defects.iter().any(|d| d.starts_with("Scorching: ")),
            "{c:?}"
        );
        assert!(c.notes.contains("burnt, ashy edges"), "{}", c.notes);
    }

    #[test]
    fn a_roast_dropped_too_hot() {
        let c = card(&tasted("too_hot"));
        assert!(
            c.ended.starts_with("Auto-dropped: beans reached 235°C"),
            "{}",
            c.ended
        );
        assert!(c.ended.ends_with("235 °C."), "{}", c.ended);
        assert!(
            c.defects.iter().any(|d| d.starts_with("Over-roasted: ")),
            "{c:?}"
        );
        assert!(c.advice.starts_with("Far too much heat"), "{}", c.advice);
        assert!(!c.clean);
    }

    #[test]
    fn a_roast_that_ran_out_of_time() {
        let c = card(&tasted("timed_out"));
        assert!(
            c.ended
                .starts_with("Auto-dropped: 20 minute limit. In the drum 20:00"),
            "{}",
            c.ended
        );
        assert!(
            c.defects[0].starts_with("Stalled: No first crack by 12:00"),
            "{c:?}"
        );
        assert!(c.defects[1].starts_with("Over-roasted: "), "{c:?}");
        assert!(
            c.quality.ends_with("(capped: over-roasted)"),
            "{}",
            c.quality
        );
        assert!(c.advice.starts_with("Give more gas"), "{}", c.advice);
        assert!(!c.notes.contains("sweet"), "{}", c.notes);
        assert!(c.score.parse::<f32>().unwrap() < 79.0, "{}", c.score);
    }

    /// The long text the layout has to hold: the worst roasts say a lot.
    #[test]
    fn the_longest_cards_stay_within_bounds() {
        for s in scenarios() {
            let c = card(&tasted(s.name));
            assert!(c.advice.chars().count() <= 120, "{}", c.advice);
            assert!(c.ended.chars().count() <= 90, "{}", c.ended);
            assert!(c.notes.chars().count() <= 130, "{}", c.notes);
            assert!(c.defects.len() <= 5);
            for d in &c.defects {
                assert!(d.chars().count() <= 110, "{d}");
            }
        }
    }

    #[test]
    fn only_the_result_has_a_card() {
        assert_eq!(result_card(&GameState::default()), None);
        let poured = scenarios()[0].poured();
        assert_eq!(result_card(&poured), None, "not tasted yet");
        let mut game = tasted("great");
        game.apply(GameCommand::RoastAgain).unwrap();
        assert_eq!(result_card(&game), None, "nothing carried over");
    }

    #[test]
    fn the_last_score_of_the_same_lot_stands_beside_the_new_one() {
        let all = scenarios();
        let by = |name: &str| all.iter().find(|s| s.name == name).unwrap();
        let mut game = by("great").poured();
        taste(&mut game);
        let first = game.batch().unwrap().cup.clone().unwrap().score;
        // Another lot: nothing of Colombia beside it.
        game.apply(GameCommand::ChangeLot).unwrap();
        by("great").roast_next(&mut game, Some(BRAZIL));
        taste(&mut game);
        assert_eq!(result_card(&game).unwrap().previous, None);
        // Back to Colombia, roasted badly.
        game.apply(GameCommand::ChangeLot).unwrap();
        by("underdeveloped").roast_next(&mut game, Some(COLOMBIA));
        taste(&mut game);
        let c = result_card(&game).unwrap();
        let line = c.previous.unwrap();
        assert!(
            line.starts_with(&format!("Batch 1 of this lot: {first:.1} (now −")),
            "{line}"
        );
        // Roast again compares with the batch just before it.
        game.apply(GameCommand::RoastAgain).unwrap();
        by("great").roast_next(&mut game, None);
        taste(&mut game);
        let line = result_card(&game).unwrap().previous.unwrap();
        assert!(line.starts_with("Batch 3 of this lot: "), "{line}");
        assert!(line.contains("now +"), "{line}");
        // Quit forgets the session.
        game.apply(GameCommand::Quit).unwrap();
        game.apply(GameCommand::Play).unwrap();
        by("great").roast_next(&mut game, Some(COLOMBIA));
        taste(&mut game);
        assert_eq!(result_card(&game).unwrap().previous, None);
    }

    #[test]
    fn equal_scores_read_as_the_same() {
        let p = PastCup {
            number: 2,
            score: 82.41,
        };
        assert_eq!(previous_line(p, 82.38), "Batch 2 of this lot: 82.4 (same)");
    }

    #[test]
    fn the_card_reads_the_record_and_scores_nothing_again() {
        // A record that disagrees with its own curve is shown as recorded.
        let mut game = tasted("great");
        game.tamper(|batch| {
            batch.roast.as_mut().unwrap().quality.colour = 0.25;
            batch.cup.as_mut().unwrap().score = 12.3;
        });
        let card = result_card(&game).unwrap();
        assert_eq!(card.parts[0].value, 0.25);
        assert_eq!(card.score, "12.3");
    }

    const STEP: f32 = 0.1;

    fn wait(gate: &mut CardGate, game: &GameState, secs: f32) {
        for _ in 0..(secs / STEP).round() as u32 {
            gate.follow(game, STEP, true);
        }
    }

    fn up(game: &GameState) -> CardGate {
        let mut gate = CardGate::default();
        gate.follow(game, STEP, true);
        gate
    }

    #[test]
    fn keys_act_only_at_the_result() {
        use ResultAction::*;
        let mut choosing = GameState::default();
        choosing.apply(GameCommand::Play).unwrap();
        let mut loaded = choosing.clone();
        loaded.apply(GameCommand::ChooseLot(COLOMBIA)).unwrap();
        // ChangeLot is legal for a loaded batch, but not from the card.
        for (name, game) in [
            ("demo", GameState::default()),
            ("choosing", choosing),
            ("loaded", loaded),
            ("bench", crate::game::bench::tests::at_the_bench(COLOMBIA)),
            ("cup", scenarios()[0].poured()),
        ] {
            let mut gate = up(&game);
            wait(&mut gate, &game, 5.0);
            assert!(!gate.armed(), "{name}");
            for a in [RoastAgain, ChangeLot] {
                assert_eq!(gate.key(a, &game, false), None, "{name}");
                assert_eq!(gate.press(a, &game), None, "{name}");
                wait(&mut gate, &game, 1.0);
            }
        }
        let game = tasted("great");
        for (a, cmd) in [
            (RoastAgain, GameCommand::RoastAgain),
            (ChangeLot, GameCommand::ChangeLot),
        ] {
            let mut gate = up(&game);
            wait(&mut gate, &game, 1.1);
            assert_eq!(gate.key(a, &game, false), Some(cmd));
            // Once only, however long after.
            wait(&mut gate, &game, 2.0);
            assert_eq!(gate.key(a, &game, false), None);
        }
    }

    #[test]
    fn a_fresh_card_cannot_be_skipped() {
        use ResultAction::RoastAgain;
        let game = tasted("great");
        let mut gate = up(&game);
        // The very next press after the reveal.
        assert_eq!(gate.key(RoastAgain, &game, false), None);
        assert_eq!(gate.press(RoastAgain, &game), None);
        // Hammering Enter for five seconds.
        for _ in 0..20 {
            wait(&mut gate, &game, 0.3);
            assert_eq!(gate.key(RoastAgain, &game, false), None);
        }
        // After a rest it works.
        wait(&mut gate, &game, QUIET_SECS + STEP);
        assert!(gate.key(RoastAgain, &game, false).is_some());
    }

    #[test]
    fn time_in_flight_or_behind_a_pop_up_does_not_count() {
        use ResultAction::RoastAgain;
        let game = tasted("great");
        let mut gate = up(&game);
        for _ in 0..100 {
            gate.follow(&game, STEP, false);
        }
        assert!(!gate.armed());
        wait(&mut gate, &game, 1.1);
        // The press that lands a fly-over does nothing, nor the next one right away.
        assert_eq!(gate.key(RoastAgain, &game, true), None);
        assert_eq!(gate.key(RoastAgain, &game, false), None);
        wait(&mut gate, &game, 0.7);
        assert!(gate.key(RoastAgain, &game, false).is_some());
    }

    #[test]
    fn each_batch_gets_a_fresh_gate() {
        use ResultAction::RoastAgain;
        let mut game = tasted("great");
        let mut gate = up(&game);
        wait(&mut gate, &game, 1.1);
        let cmd = gate.press(RoastAgain, &game).unwrap();
        game.apply(cmd).unwrap();
        gate.follow(&game, STEP, true);
        assert_eq!(gate, CardGate::default());
        scenarios()[0].roast_next(&mut game, None);
        taste(&mut game);
        gate.follow(&game, STEP, true);
        assert!(!gate.armed(), "armed afresh");
        wait(&mut gate, &game, 1.1);
        assert!(gate.armed());
    }
}
