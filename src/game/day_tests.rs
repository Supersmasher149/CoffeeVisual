use super::super::lot::{BRAZIL, COLOMBIA};
use super::super::scenarios::scenarios;
use super::super::state::GameCommand::*;
use super::super::state::tests::{Rig, points};
use super::*;
use crate::game::cupping;
use crate::roaster::RoastPhase;

const SCORE: Outcome = Outcome::Cupped {
    roasted_kg: 10.2,
    bags: Bags {
        count: 30,
        left_over_g: 0,
    },
    score: 84.0,
    defect: None,
};

fn loaded() -> Rig {
    let mut r = Rig::new();
    r.send(Play);
    r.send(ChooseLot(COLOMBIA));
    r
}

/// Weighed, bagged and tasted, from the cooled batch at the Bench.
fn finish(r: &mut Rig) {
    r.send(Weighed);
    r.send(Bagged);
    r.send(Cupped);
}

fn entries(r: &Rig) -> &[DayEntry] {
    r.log.entries()
}

fn scrapped(lot: &'static str) -> DayEntry {
    DayEntry {
        lot,
        green_kg: 12.0,
        outcome: Outcome::Scrapped,
    }
}

#[test]
fn a_finished_batch_is_logged_once_when_it_is_tasted() {
    let mut r = loaded();
    r.roast();
    r.cool();
    r.send(Weighed);
    r.send(Bagged);
    assert!(entries(&r).is_empty(), "not before the cupping");
    r.send(Cupped);
    let batch = r.game.batch().unwrap().clone();
    let roast = batch.roast.as_ref().unwrap();
    let want = DayEntry {
        lot: "Colombia",
        green_kg: 12.0,
        outcome: Outcome::Cupped {
            roasted_kg: roast.roasted_kg,
            bags: batch.bags.unwrap(),
            score: cupping(&batch.lot, &roast.quality).score,
            defect: main_defect(&roast.quality),
        },
    };
    assert_eq!(entries(&r), [want]);
    // Nothing that can follow logs it again.
    for cmd in [RoastAgain, ChangeLot, Quit] {
        let mut next = loaded();
        next.roast();
        next.cool();
        finish(&mut next);
        next.send(cmd);
        next.watch();
        assert_eq!(entries(&next).len(), 1, "{cmd:?}");
    }
    assert!(r.game.apply(Cupped).is_err(), "tasted only once");
}

#[test]
fn a_roast_aborted_or_stopped_with_beans_in_the_drum_is_scrapped_once() {
    // Charge and Roast; by Esc and by the emergency stop.
    for nexts in [2, 3] {
        for estop in [false, true] {
            let mut r = loaded();
            for _ in 0..nexts {
                r.next();
            }
            if estop {
                r.game.emergency_stop();
            }
            r.cycle.abort();
            for _ in 0..3 {
                r.watch();
            }
            assert_eq!(entries(&r), [scrapped("Colombia")], "{nexts} {estop}");
            // The reloaded lot roasted to the end is a batch of its own.
            r.roast();
            r.cool();
            finish(&mut r);
            let t = r.log.totals();
            assert_eq!((t.batches, t.cupped, t.scrapped), (2, 1, 1));
            assert!(t.bags > 20 && t.scrapped_kg == 12.0 && t.green_kg == 12.0);
        }
    }
}

#[test]
fn a_cancelled_preheat_is_not_a_batch() {
    for estop in [false, true] {
        let mut r = loaded();
        r.next();
        assert_eq!(r.cycle.phase, RoastPhase::Preheat);
        if estop {
            r.game.emergency_stop();
        }
        r.cycle.abort();
        r.watch();
        assert!(entries(&r).is_empty());
    }
}

#[test]
fn an_abort_while_cooling_keeps_the_batch() {
    let mut r = loaded();
    r.roast();
    r.cycle.abort();
    r.watch();
    assert!(entries(&r).is_empty());
    finish(&mut r);
    assert!(matches!(
        entries(&r),
        [DayEntry {
            outcome: Outcome::Cupped { .. },
            ..
        }]
    ));
}

/// Quit throws the batch in hand away: scrapped once its beans were in the drum, nothing
/// before that, and nothing more once it is on the log.
#[test]
fn a_quit_batch() {
    type Go = fn(&mut Rig);
    let steps: [(&str, Go, usize); 8] = [
        ("loaded", |_| {}, 0),
        (
            "preheat",
            |r| {
                r.next();
            },
            0,
        ),
        (
            "charge",
            |r| {
                r.next();
                r.next();
            },
            1,
        ),
        (
            "roast",
            |r| {
                for _ in 0..3 {
                    r.next();
                }
            },
            1,
        ),
        ("cooling", |r| r.roast(), 1),
        (
            "bench",
            |r| {
                r.roast();
                r.cool();
            },
            1,
        ),
        (
            "cup",
            |r| {
                r.roast();
                r.cool();
                r.send(Weighed);
                r.send(Bagged);
            },
            1,
        ),
        (
            "choose",
            |r| {
                r.send(ChangeLot);
            },
            0,
        ),
    ];
    for (name, go, lines) in steps {
        let mut r = loaded();
        go(&mut r);
        r.send(Quit);
        r.watch();
        let want = vec![scrapped("Colombia"); lines];
        assert_eq!(entries(&r), want, "{name}");
        // The log outlasts the playthrough; a new one starts by adding to it.
        r.send(Play);
        assert_eq!(entries(&r), want, "{name}");
    }
    let mut r = loaded();
    r.roast();
    r.cool();
    finish(&mut r);
    r.send(Quit);
    assert_eq!(entries(&r).len(), 1);
    assert!(r.log.totals().scrapped == 0, "cupped, not scrapped");
}

#[test]
fn changing_the_lot_before_the_roast_logs_nothing() {
    let mut r = loaded();
    r.send(ChooseLot(BRAZIL));
    r.send(ChangeLot);
    assert!(entries(&r).is_empty());
}

/// Every scripted roast ends as one line with its own score and worst defect.
#[test]
fn the_six_scripted_roasts() {
    let want = [
        ("great", None),
        ("baked", Some(DefectKind::Baked)),
        ("underdeveloped", Some(DefectKind::Underdeveloped)),
        ("scorched", Some(DefectKind::Scorching)),
        ("timed_out", Some(DefectKind::OverRoasted)),
    ];
    for s in scenarios() {
        let mut game = s.poured();
        let entry = game.apply(Cupped).unwrap().log.expect("a line");
        let batch = game.batch().unwrap();
        let Outcome::Cupped {
            score,
            bags,
            defect,
            roasted_kg,
        } = entry.outcome
        else {
            panic!("{} was scrapped", s.name)
        };
        assert_eq!(score, batch.cup.as_ref().unwrap().score, "{}", s.name);
        assert_eq!(Some(bags), batch.bags);
        assert!(roasted_kg < entry.green_kg);
        let q = &batch.roast.as_ref().unwrap().quality;
        assert_eq!(defect.is_none(), q.defects.is_empty());
        if let Some(d) = defect {
            let worst = q.defects.iter().map(|d| d.severity).fold(0.0, f32::max);
            let at = q.defects.iter().find(|x| x.kind == d).unwrap();
            assert_eq!(at.severity, worst, "{}", s.name);
        }
        if let Some((_, d)) = want.iter().find(|(n, _)| *n == s.name) {
            assert_eq!(defect, *d, "{}", s.name);
        }
    }
}

#[test]
fn totals_of_an_empty_and_a_mixed_day() {
    let mut log = DayLog::default();
    assert_eq!(log.totals(), Totals::default());
    assert_eq!(log.totals().loss(), None);
    log.add(scrapped("Brazil"));
    let t = log.totals();
    assert_eq!((t.batches, t.cupped, t.scrapped, t.bags), (1, 0, 1, 0));
    assert_eq!((t.best, t.loss()), (None, None), "nothing was tasted");
    for (lot, kg, count, score) in [
        ("Colombia", 10.0, 29, 84.0),
        ("Brazil", 10.5, 30, 86.5),
        ("Colombia", 9.5, 27, 86.5),
    ] {
        log.add(DayEntry {
            lot,
            green_kg: 12.0,
            outcome: Outcome::Cupped {
                roasted_kg: kg,
                bags: Bags {
                    count,
                    left_over_g: 100,
                },
                score,
                defect: None,
            },
        });
    }
    let t = log.totals();
    assert_eq!((t.batches, t.cupped, t.scrapped, t.bags), (4, 3, 1, 86));
    assert_eq!(
        (t.green_kg, t.roasted_kg, t.scrapped_kg),
        (36.0, 30.0, 12.0)
    );
    assert_eq!(t.best, Some((86.5, "Brazil")), "the first to reach it");
    // The mean of the three losses, the scrapped batch left out.
    let mean = (2.0 + 1.5 + 2.5) / 36.0;
    assert!((t.loss().unwrap() - mean).abs() < 1e-6);
}

// ------------------------------------------------------------------ End day

fn log_of(n: usize) -> DayLog {
    let mut log = DayLog::default();
    for _ in 0..n {
        log.add(DayEntry {
            outcome: SCORE,
            ..scrapped("Colombia")
        });
    }
    log
}

#[test]
fn end_day_takes_two_presses() {
    let (_, game) = points().remove(1);
    let mut log = log_of(3);
    let mut end = EndDay::default();
    assert_eq!(end.press(&mut log, &game), EndPress::Asked);
    assert!(end.asking());
    assert_eq!((log.entries().len(), log.day()), (3, 1), "only asked");
    // A double click is one press.
    end.follow(&log, &game, true, CONFIRM_AFTER / 2.0);
    assert_eq!(end.press(&mut log, &game), EndPress::TooSoon);
    assert_eq!(log.entries().len(), 3);
    end.follow(&log, &game, true, CONFIRM_AFTER);
    assert_eq!(end.press(&mut log, &game), EndPress::Ended);
    assert_eq!((log.entries().len(), log.day()), (0, 2));
    assert!(!end.asking());
    // The press after it neither asks nor ends: there is nothing to clear.
    assert!(matches!(
        end.press(&mut log, &game),
        EndPress::Refused(why) if why.starts_with("Nothing to clear")
    ));
    assert_eq!(log.day(), 2);
}

#[test]
fn the_question_is_taken_back() {
    let (_, game) = points().remove(1);
    let heating = points().remove(3).1;
    let asked = || {
        let mut log = log_of(2);
        let mut end = EndDay::default();
        end.press(&mut log, &game);
        (log, end)
    };
    // Time runs out.
    let (log, mut end) = asked();
    end.follow(&log, &game, true, CONFIRM_WITHIN - 0.1);
    assert!(end.asking());
    end.follow(&log, &game, true, 0.2);
    assert!(!end.asking());
    // The camera leaves, or a pop-up opens.
    let (log, mut end) = asked();
    end.follow(&log, &game, false, 0.01);
    assert!(!end.asking());
    // Another batch is logged: the question was about fewer.
    let (mut log, mut end) = asked();
    log.add(scrapped("Brazil"));
    end.follow(&log, &game, true, 0.01);
    assert!(!end.asking());
    // A roast starts.
    let (mut log, mut end) = asked();
    end.follow(&log, &heating, true, 1.0);
    assert!(!end.asking());
    assert!(matches!(
        end.press(&mut log, &heating),
        EndPress::Refused(_)
    ));
    // Also when it starts between two frames, with the question still up.
    let (mut log, mut end) = asked();
    end.follow(&log, &game, true, 1.0);
    assert!(matches!(
        end.press(&mut log, &heating),
        EndPress::Refused(_)
    ));
    assert_eq!(log.entries().len(), 2);
    assert!(!end.asking());
}

/// Refused mid-roast with a reason, allowed at every other point of the loop.
#[test]
fn end_day_is_refused_mid_roast() {
    let want = [
        ("demo", Some("Play the game first.")),
        ("choose", None),
        ("loaded", None),
        (
            "heating",
            Some("A roast is running: finish or abort it first."),
        ),
        ("cooling", Some("The beans are still cooling.")),
        ("bench", None),
        ("weighed", None),
        ("cup", None),
        ("result", None),
    ];
    for ((name, game), (want_name, why)) in points().into_iter().zip(want) {
        assert_eq!(name, want_name);
        let mut log = log_of(1);
        assert_eq!(log.end_refusal(&game), why, "{name}");
        let mut end = EndDay::default();
        let first = end.press(&mut log, &game);
        assert_eq!(
            first,
            why.map_or(EndPress::Asked, EndPress::Refused),
            "{name}"
        );
        if why.is_some() {
            end.follow(&log, &game, true, 1.0);
            end.press(&mut log, &game);
            assert_eq!(log, log_of(1), "{name}: nothing cleared");
        }
        assert!(DayLog::default().end_refusal(&game).is_some(), "{name}");
    }
}

/// A batch past the roast when the day ends is logged on the next one.
#[test]
fn an_unfinished_batch_counts_for_the_next_day() {
    let mut r = loaded();
    r.roast();
    r.cool();
    r.log = log_of(2);
    let mut end = EndDay::default();
    end.press(&mut r.log, &r.game);
    end.follow(&r.log, &r.game, true, 1.0);
    assert_eq!(end.press(&mut r.log, &r.game), EndPress::Ended);
    finish(&mut r);
    assert_eq!((entries(&r).len(), r.log.day()), (1, 2));
}
