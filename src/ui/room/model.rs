//! What the Room's day summary says, as plain data: the batches of the day, the totals
//! over all of them, the way back and End day.

use crate::game::day::{DayEntry, DayLog, EndDay, Outcome};
use crate::game::{GameState, RoomVisit, Stage};
use crate::roaster::CameraMode;

/// One batch, as two lines of a left and a right part.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub score: String,
    pub weights: String,
    /// The main defect, "clean", or nothing for a scrapped batch.
    pub verdict: &'static str,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Clean,
    Defect,
    Scrapped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoomPanel {
    pub title: String,
    /// In place of the list on an empty day.
    pub empty: Option<String>,
    /// The newest batches, newest first.
    pub rows: Vec<Row>,
    /// What the list leaves out.
    pub earlier: Option<String>,
    pub totals: Vec<String>,
    pub back: String,
    /// Why the day cannot end, or the question a second press answers.
    pub note: Option<String>,
    pub asking: bool,
    pub can_end: bool,
}

/// The panel with at most `room` batches listed.
pub fn panel_model(
    game: &GameState,
    log: &DayLog,
    end: &EndDay,
    visit: &RoomVisit,
    room: usize,
) -> RoomPanel {
    let entries = log.entries();
    let left_out = entries.len().saturating_sub(room);
    let rows = entries
        .iter()
        .enumerate()
        .skip(left_out)
        .rev()
        .map(|(i, e)| row(i + 1, e))
        .collect();
    let refusal = log.end_refusal(game);
    let asking = end.asking();
    RoomPanel {
        title: format!("Day {} summary", log.day()),
        empty: entries.is_empty().then(|| empty_line(log.day())),
        rows,
        earlier: (left_out > 0).then(|| {
            format!(
                "and {left_out} earlier {}, in the totals",
                plural(left_out, "batch", "batches")
            )
        }),
        totals: totals(log),
        back: back_label(visit.back(game)),
        note: if asking {
            Some(question(game, entries.len()))
        } else {
            refusal
                .filter(|_| !entries.is_empty())
                .map(|why| format!("End day: {}", lower_first(why)))
        },
        asking,
        can_end: refusal.is_none(),
    }
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

fn empty_line(day: u32) -> String {
    let list = "Each batch is listed here once it has been cupped, or thrown out.";
    if day > 1 {
        format!("Day {} is closed. No batches yet today. {list}", day - 1)
    } else {
        format!("No batches yet. {list}")
    }
}

fn row(number: usize, e: &DayEntry) -> Row {
    let name = format!("{number}. {}", e.lot);
    match e.outcome {
        Outcome::Cupped {
            roasted_kg,
            bags,
            score,
            defect,
        } => Row {
            name,
            score: format!("{score:.1}"),
            weights: format!(
                "{:.2} → {roasted_kg:.2} kg, {} {}",
                e.green_kg,
                bags.count,
                plural(bags.count as usize, "bag", "bags")
            ),
            verdict: defect.map_or("clean", |d| d.label()),
            tone: if defect.is_some() {
                Tone::Defect
            } else {
                Tone::Clean
            },
        },
        Outcome::Scrapped => Row {
            name,
            score: "scrapped".to_owned(),
            weights: format!("{:.2} kg green lost, no bags", e.green_kg),
            verdict: "",
            tone: Tone::Scrapped,
        },
    }
}

fn totals(log: &DayLog) -> Vec<String> {
    let t = log.totals();
    if t.batches == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!(
        "{} {}: {} cupped, {} scrapped",
        t.batches,
        plural(t.batches, "batch", "batches"),
        t.cupped,
        t.scrapped
    )];
    if let Some((score, lot)) = t.best {
        lines.push(format!("Best cup {score:.1} ({lot})"));
    }
    if let Some(loss) = t.loss() {
        lines.push(format!("Average weight loss {:.1}%", loss * 100.0));
        lines.push(format!(
            "{:.2} kg in, {:.2} kg out, {} {}",
            t.green_kg,
            t.roasted_kg,
            t.bags,
            plural(t.bags as usize, "bag", "bags")
        ));
    }
    if t.scrapped > 0 {
        lines.push(format!("Scrapped: {:.2} kg of green lost", t.scrapped_kg));
    }
    lines
}

fn back_label(to: CameraMode) -> String {
    match to {
        CameraMode::Station(s) => format!("Back to {} ({})", s.name(), s.index() + 1),
        CameraMode::Photo => "Back to Photo (P)".to_owned(),
    }
}

fn question(game: &GameState, batches: usize) -> String {
    let all = if batches == 1 {
        "the 1 batch".to_owned()
    } else {
        format!("all {batches} batches")
    };
    let mut s = format!("Press E or the button again to clear {all}.");
    if let (Stage::Bench | Stage::Cup, Some(b)) = (game.stage(), game.batch()) {
        s.push_str(&format!(
            " Batch {} is not cupped yet: it counts for the next day.",
            b.number
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::state::tests::points;
    use crate::game::{Bags, DefectKind};
    use crate::roaster::Station;

    fn cupped(lot: &'static str, kg: f32, defect: Option<DefectKind>) -> DayEntry {
        DayEntry {
            lot,
            green_kg: 12.0,
            outcome: Outcome::Cupped {
                roasted_kg: kg,
                bags: Bags::from_kg(kg),
                score: 80.0 + kg / 10.0,
                defect,
            },
        }
    }

    const SCRAPPED: DayEntry = DayEntry {
        lot: "Brazil",
        green_kg: 12.0,
        outcome: Outcome::Scrapped,
    };

    fn model(log: &DayLog, room: usize) -> RoomPanel {
        let (_, game) = points().remove(1);
        panel_model(&game, log, &EndDay::default(), &RoomVisit::default(), room)
    }

    #[test]
    fn an_empty_day() {
        let m = model(&DayLog::default(), 5);
        assert_eq!(m.title, "Day 1 summary");
        assert!(m.empty.unwrap().starts_with("No batches yet."));
        assert!(m.rows.is_empty() && m.totals.is_empty() && m.earlier.is_none());
        assert!(!m.can_end);
        assert_eq!(m.back, "Back to Buy (1)");
    }

    #[test]
    fn one_batch() {
        let mut log = DayLog::default();
        log.add(cupped("Colombia", 10.2, None));
        let m = model(&log, 5);
        assert_eq!(m.empty, None);
        assert_eq!(
            m.rows,
            [Row {
                name: "1. Colombia".into(),
                score: "81.0".into(),
                weights: "12.00 → 10.20 kg, 30 bags".into(),
                verdict: "clean",
                tone: Tone::Clean,
            }]
        );
        assert_eq!(
            m.totals,
            [
                "1 batch: 1 cupped, 0 scrapped",
                "Best cup 81.0 (Colombia)",
                "Average weight loss 15.0%",
                "12.00 kg in, 10.20 kg out, 30 bags",
            ]
        );
        assert!(m.can_end && m.note.is_none());
    }

    #[test]
    fn many_batches_are_cut_newest_first_with_exact_totals() {
        let mut log = DayLog::default();
        for i in 0..20 {
            log.add(if i % 5 == 4 {
                SCRAPPED
            } else {
                cupped("Colombia", 10.0, Some(DefectKind::Baked))
            });
        }
        let m = model(&log, 6);
        assert_eq!(m.rows.len(), 6);
        assert_eq!(m.rows[0].name, "20. Brazil");
        assert_eq!(m.rows[0].score, "scrapped");
        assert!(m.rows[0].weights.contains("no bags") && m.rows[0].verdict.is_empty());
        assert_eq!(m.rows[5].name, "15. Brazil");
        assert_eq!(m.rows[1].verdict, "Baked");
        assert_eq!(
            m.earlier.as_deref(),
            Some("and 14 earlier batches, in the totals")
        );
        assert_eq!(m.totals[0], "20 batches: 16 cupped, 4 scrapped");
        assert_eq!(m.totals[3], "192.00 kg in, 160.00 kg out, 464 bags");
        assert_eq!(m.totals[4], "Scrapped: 48.00 kg of green lost");
        // Just enough room: nothing left out.
        assert_eq!(model(&log, 20).earlier, None);
    }

    #[test]
    fn a_day_of_scrapped_batches_has_no_score_or_loss() {
        let mut log = DayLog::default();
        log.add(SCRAPPED);
        let m = model(&log, 5);
        assert_eq!(
            m.totals,
            [
                "1 batch: 0 cupped, 1 scrapped",
                "Scrapped: 12.00 kg of green lost"
            ]
        );
    }

    #[test]
    fn end_day_asks_and_refuses_in_words() {
        let mut log = DayLog::default();
        log.add(SCRAPPED);
        let at = |n: usize| points().remove(n).1;
        let mut end = EndDay::default();
        let visit = RoomVisit::default();
        let heating = panel_model(&at(3), &log, &end, &visit, 5);
        assert_eq!(
            heating.note.as_deref(),
            Some("End day: a roast is running: finish or abort it first.")
        );
        assert!(!heating.can_end && heating.back.starts_with("Back to Roast"));
        end.press(&mut log, &at(1));
        let asked = panel_model(&at(1), &log, &end, &visit, 5);
        assert!(asked.asking && asked.can_end);
        assert_eq!(
            asked.note.as_deref(),
            Some("Press E or the button again to clear the 1 batch.")
        );
        let bench = panel_model(&at(5), &log, &end, &visit, 5);
        assert!(bench.note.unwrap().ends_with("counts for the next day."));
    }

    #[test]
    fn the_way_back_is_named_with_its_key() {
        for s in Station::ALL {
            let label = back_label(CameraMode::Station(s));
            let digit = format!("{:?}", s.key()).replace("Digit", "");
            assert_eq!(label, format!("Back to {} ({digit})", s.name()));
        }
        assert_eq!(back_label(CameraMode::Photo), "Back to Photo (P)");
    }
}
