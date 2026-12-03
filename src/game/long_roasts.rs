//! Tests of the scoring past the best point of a roast: too dark, too long, too slow, and
//! every other way of roasting badly. Roasts run the plain model with the cycle's two
//! safety limits; `cargo test print_bad_roasts -- --ignored --nocapture` prints them.

use super::quality::*;
use super::thermal::{Recipe, TICK, ThermalModel, loss_ceiling};
use super::{BRAZIL, COLOMBIA, Lot, SLICE_BRIEF};

const SAFETY_BT: f32 = 235.0;
const SAFETY_SECS: f32 = 1_200.0;

/// Gas and airflow from the roast so far.
type Plan = Box<dyn Fn(&ThermalModel) -> (f32, f32)>;

struct Roaster {
    lot: Lot,
    model: ThermalModel,
    plan: Plan,
}

impl Roaster {
    fn new(lot: Lot, charge: f32, plan: Plan) -> Self {
        let mut model = ThermalModel::preheated(charge);
        let gas = plan(&model).0;
        model.set_burner(gas);
        model.charge(&lot, 12.0);
        Self { lot, model, plan }
    }
    /// Roasts on to `secs`; false once a safety limit has dropped the beans.
    fn to(&mut self, secs: f32) -> bool {
        while self.model.elapsed() < secs {
            if self.model.bt() >= SAFETY_BT || self.model.elapsed() >= SAFETY_SECS {
                return false;
            }
            let (gas, air) = (self.plan)(&self.model);
            self.model.step(TICK, gas, air);
        }
        true
    }
    fn report(&self) -> QualityReport {
        roast_quality(&self.model, &self.lot, &SLICE_BRIEF)
    }
}

fn held(gas: f32, air: f32) -> Plan {
    Box::new(move |_| (gas, air))
}
/// The auto recipe played `k` times as fast, with `k` times the gas.
fn auto_at(k: f32) -> Plan {
    let r = Recipe::default_auto();
    Box::new(move |m| ((r.gas_at(m.elapsed() * k) * k).min(100.0), 50.0))
}
/// The auto recipe with this much gas added.
fn auto_plus(d: f32) -> Plan {
    let r = Recipe::default_auto();
    Box::new(move |m| ((r.gas_at(m.elapsed()) + d).clamp(0.0, 100.0), 50.0))
}
/// The auto recipe to first crack, then this gas.
fn eased(gas: f32) -> Plan {
    let r = Recipe::default_auto();
    Box::new(move |m| match m.first_crack_time() {
        Some(_) => (gas, 50.0),
        None => (r.gas_at(m.elapsed()), 50.0),
    })
}

fn roast(lot: Lot, charge: f32, plan: Plan, drop: f32) -> QualityReport {
    let mut r = Roaster::new(lot, charge, plan);
    r.to(drop);
    r.report()
}
fn kinds(q: &QualityReport) -> Vec<DefectKind> {
    q.defects.iter().map(|d| d.kind).collect()
}
fn score(lot: &Lot, q: &QualityReport) -> f32 {
    cupping(lot, q).score
}

/// A well-steered Brazil: a hotter charge and a little more gas, dropped at 8:40.
fn good(lot: Lot) -> QualityReport {
    if lot == COLOMBIA {
        roast(lot, 200.0, auto_plus(0.0), 540.0)
    } else {
        roast(lot, 210.0, auto_plus(8.0), 520.0)
    }
}

/// Ways of roasting that never turn the gas up or down sharply: name, charge, plan.
fn smooth_plans() -> Vec<(String, f32, Plan)> {
    let mut all: Vec<(String, f32, Plan)> = Vec::new();
    for k in [0.75, 0.85, 0.95, 1.0, 1.05, 1.15, 1.25] {
        all.push((format!("auto x{k}"), 200.0, auto_at(k)));
    }
    for charge in [180.0, 190.0, 210.0, 220.0] {
        all.push((format!("charge {charge}"), charge, auto_plus(0.0)));
    }
    for d in [-8.0, -4.0, 4.0, 8.0] {
        all.push((format!("auto {d:+}"), 205.0, auto_plus(d)));
    }
    for (g, a) in [
        (40.0, 0.0),
        (40.0, 50.0),
        (45.0, 50.0),
        (50.0, 50.0),
        (60.0, 50.0),
        (70.0, 100.0),
        (80.0, 100.0),
    ] {
        all.push((format!("gas {g} air {a}"), 200.0, held(g, a)));
    }
    for g in [24.0, 28.0, 32.0, 38.0] {
        all.push((format!("eased to {g}"), 200.0, eased(g)));
    }
    all
}

/// Everything below in one sweep: many recipes, both lots, every drop time there is.
#[test]
fn past_its_best_point_a_roast_only_gets_worse_and_never_by_a_cliff() {
    let mut falls = 0;
    for lot in [COLOMBIA, BRAZIL] {
        for (name, charge, plan) in smooth_plans() {
            let mut r = Roaster::new(lot, charge, plan);
            let what = format!("{name} on {}", lot.origin);
            let (mut loss, mut last): (f32, Option<f32>) = (0.0, None);
            let mut t = 60.0;
            let mut more = true;
            while more {
                more = r.to(t);
                let q = r.report();
                let at = fmt_time(q.drop_time);
                assert!((0.0..=1.0).contains(&q.total), "{what} at {at}: {q:?}");
                assert!(q.weight_loss >= loss, "{what} at {at}");
                assert!(
                    q.weight_loss <= loss_ceiling(&lot, 240.0),
                    "{what} at {at}: {}",
                    q.weight_loss
                );
                loss = q.weight_loss;
                // Past the best point: as dark as asked and developed enough. A crash
                // (which caps at a stroke) is another fault.
                let past = r.model.degree() > SLICE_BRIEF.colour + SLICE_BRIEF.colour_tolerance
                    && q.development_ratio >= SLICE_BRIEF.dtr_min
                    && !q.has(DefectKind::Baked);
                if past {
                    if let Some(before) = last {
                        let step = before - q.total;
                        assert!(step >= -0.002, "{what}: better at {at}, {before} {q:?}");
                        // 0.08 of quality is 0.64 cup points.
                        assert!(step <= 0.08, "{what}: {step} in 5 s at {at} {q:?}");
                        falls += 1;
                    }
                    last = Some(q.total);
                } else {
                    last = None;
                }
                t += 5.0;
            }
            // Whatever the safety limits drop is a spoiled batch and says so.
            let q = r.report();
            assert!(!q.defects.is_empty(), "{what}: {q:?}");
            assert!(q.total <= DEFECT_CAP + 0.01, "{what}: {}", q.total);
        }
    }
    assert!(
        falls > 1_000,
        "the sweep reached past the best point: {falls}"
    );
}

#[test]
fn weight_loss_and_progress_level_off_however_long_the_roast() {
    for lot in [COLOMBIA, BRAZIL] {
        for (gas, air) in [
            (20.0, 0.0),
            (30.0, 20.0),
            (40.0, 50.0),
            (50.0, 50.0),
            (100.0, 0.0),
        ] {
            let mut m = ThermalModel::preheated(200.0);
            m.charge(&lot, 12.0);
            for _ in 0..3 {
                m.step(3_600.0, gas, air);
            }
            let (w, p) = (m.weight_loss(), m.progress());
            assert!(w < 0.245, "{} gas {gas}: {w}", lot.origin);
            assert!((0.0..=1.0).contains(&p), "{p}");
            let degree = m.degree();
            m.step(3_600.0, gas, air);
            assert!(m.weight_loss() - w < 0.001, "still losing: {w}");
            assert!(m.degree() - degree < 0.01, "still darkening: {degree}");
        }
        // Twenty minutes at gas 40, the roast that lost 41%.
        let q = roast(lot, 200.0, held(40.0, 50.0), 1_200.0);
        assert!((0.19..0.22).contains(&q.weight_loss), "{}", q.weight_loss);
    }
}

#[test]
fn ordinary_roasts_are_untouched_by_the_ceilings() {
    // Plain sums, as before the ceilings: the auto roast and the steered Brazil.
    let sums = |lot: &Lot, charge: f32, d: f32, secs: f32| {
        let mut r = Roaster::new(*lot, charge, auto_plus(d));
        r.to(secs);
        (r.model.weight_loss(), r.model.progress())
    };
    let near = |got: (f32, f32), want: (f32, f32)| {
        assert!((got.0 - want.0).abs() < 5e-4, "{got:?} {want:?}");
        assert!((got.1 - want.1).abs() < 5e-3, "{got:?} {want:?}");
    };
    near(sums(&COLOMBIA, 200.0, 0.0, 540.0), (0.157, 0.840));
    near(sums(&BRAZIL, 200.0, 0.0, 540.0), (0.159, 0.700));
    near(sums(&COLOMBIA, 210.0, 8.0, 480.0), (0.151, 0.8455));
    near(sums(&BRAZIL, 210.0, 8.0, 520.0), (0.180, 0.854));
}

#[test]
fn good_roasts_keep_their_scores() {
    let c = good(COLOMBIA);
    assert!((score(&COLOMBIA, &c) - 83.75).abs() < 0.1, "{c:?}");
    let b = good(BRAZIL);
    assert!((score(&BRAZIL, &b) - 82.0).abs() < 0.1, "{b:?}");
    assert!(c.defects.is_empty() && b.defects.is_empty());
}

#[test]
fn a_small_mistake_costs_a_little() {
    for (lot, charge, d, secs) in [(COLOMBIA, 200.0, 0.0, 550.0), (BRAZIL, 210.0, 8.0, 525.0)] {
        let best = score(&lot, &roast(lot, charge, auto_plus(d), secs));
        for (off, at_most) in [(-10.0, 0.6), (10.0, 0.6), (20.0, 1.2), (30.0, 2.0)] {
            let q = roast(lot, charge, auto_plus(d), secs + off);
            let lost = best - score(&lot, &q);
            assert!(lost <= at_most, "{} {off}: lost {lost}", lot.origin);
            assert!(q.defects.is_empty(), "{:?}", q.defects);
        }
    }
}

#[test]
fn the_timed_out_and_too_hot_roasts_are_flagged() {
    for lot in [COLOMBIA, BRAZIL] {
        let best = score(&lot, &good(lot));
        let slow = roast(lot, 200.0, held(40.0, 50.0), 1_200.0);
        assert_eq!(
            kinds(&slow),
            [DefectKind::Stalled, DefectKind::OverRoasted],
            "{:?}",
            slow.defects
        );
        let reason = &slow.defect(DefectKind::Stalled).unwrap().reason;
        assert!(reason.starts_with("No first crack by 12:00"), "{reason}");
        assert!(advice(&slow).contains("more gas from the start"));
        assert!(best - score(&lot, &slow) > 3.0, "{slow:?}");
        assert!(slow.capped && slow.capped_by.is_some());

        let hot = roast(lot, 200.0, held(100.0, 0.0), 1_200.0);
        assert!(hot.has(DefectKind::OverRoasted) && hot.has(DefectKind::Scorching));
        let d = hot.defect(DefectKind::OverRoasted).unwrap();
        assert!(d.reason.contains("225 °C (second crack) at 4:"), "{d:?}");
        assert_eq!(hot.level, RoastLevel::Dark);
        assert!(advice(&hot).contains("too much heat"), "{}", advice(&hot));
        assert!(best - score(&lot, &hot) > 5.0, "{hot:?}");
    }
}

/// Name, charge, plan, and the drop time (none: any drop time, the best is taken).
fn bad_roasts() -> Vec<(&'static str, f32, Plan, Option<f32>)> {
    let limit = Some(SAFETY_SECS);
    vec![
        ("charge and wait", 200.0, held(40.0, 50.0), limit),
        ("slow: gas 30", 200.0, held(30.0, 20.0), limit),
        ("gas 35", 200.0, held(35.0, 50.0), limit),
        ("gas 45", 200.0, held(45.0, 50.0), limit),
        ("gas 50", 200.0, held(50.0, 50.0), limit),
        ("gas off", 200.0, held(0.0, 50.0), None),
        ("gas off, no air", 200.0, held(0.0, 0.0), None),
        ("gas 20, no air", 200.0, held(20.0, 0.0), None),
        ("max air, gas 50", 200.0, held(50.0, 100.0), None),
        ("max air, gas 70", 200.0, held(70.0, 100.0), limit),
        ("full gas, no air", 200.0, held(100.0, 0.0), None),
        ("full gas", 200.0, held(100.0, 50.0), None),
        ("full gas, max air", 200.0, held(100.0, 100.0), None),
        ("hot charge, gas 80", 232.0, held(80.0, 50.0), None),
        ("hot charge, full gas", 232.0, held(100.0, 0.0), None),
        ("auto, forgotten", 200.0, auto_plus(0.0), limit),
        ("auto, two minutes late", 200.0, auto_plus(0.0), Some(700.0)),
        ("held after crack", 200.0, eased(28.0), Some(900.0)),
        ("held hot after crack", 200.0, eased(38.0), Some(900.0)),
        ("cold charge, gas 40", 120.0, held(40.0, 50.0), limit),
        ("raw", 200.0, auto_plus(0.0), Some(150.0)),
        ("out at first crack", 200.0, auto_plus(0.0), Some(440.0)),
        ("cut at 4:00", 200.0, cut_at(240.0), limit),
    ]
}
/// The auto recipe until `t`, then gas 30.
fn cut_at(t: f32) -> Plan {
    let r = Recipe::default_auto();
    Box::new(move |m| {
        let e = m.elapsed();
        (if e < t { r.gas_at(e) } else { 30.0 }, 50.0)
    })
}

/// The report of a bad roast at its drop, or the best over all drop times.
fn worst_case(lot: Lot, charge: f32, plan: Plan, drop: Option<f32>) -> QualityReport {
    let mut r = Roaster::new(lot, charge, plan);
    if let Some(t) = drop {
        r.to(t);
        return r.report();
    }
    let mut best = r.report();
    let mut t = 120.0;
    while r.to(t) {
        let q = r.report();
        if q.total > best.total {
            best = q;
        }
        t += 5.0;
    }
    best
}

#[test]
fn no_way_of_roasting_badly_pays() {
    for lot in [COLOMBIA, BRAZIL] {
        let best = score(&lot, &good(lot));
        for (name, charge, plan, drop) in bad_roasts() {
            let q = worst_case(lot, charge, plan, drop);
            let lost = best - score(&lot, &q);
            assert!(lost >= 1.5, "{name} on {}: lost {lost} {q:?}", lot.origin);
            assert!(!q.defects.is_empty(), "{name} on {}", lot.origin);
            assert!(!advice(&q).contains("Nothing to change"), "{name}");
        }
    }
}

#[test]
fn raw_beans_are_the_worst_not_a_tidy_roast() {
    let raw = roast(COLOMBIA, 200.0, held(0.0, 50.0), 600.0);
    assert_eq!(kinds(&raw), [DefectKind::Underdeveloped]);
    assert!((raw.total - SEVERE_CAP).abs() < 1e-4, "{raw:?}");
    // Left in for twenty minutes it is one fault still, by another name.
    let raw = roast(COLOMBIA, 200.0, held(0.0, 50.0), 1_200.0);
    assert_eq!(kinds(&raw), [DefectKind::Stalled]);
    assert!((raw.total - SEVERE_CAP).abs() < 1e-4, "{raw:?}");
    // The step from one name to the other is not a step in the score.
    let a = roast(COLOMBIA, 200.0, held(35.0, 50.0), STALL_SECS - 1.0);
    let b = roast(COLOMBIA, 200.0, held(35.0, 50.0), STALL_SECS + 1.0);
    assert!(a.has(DefectKind::Underdeveloped) && b.has(DefectKind::Stalled));
    assert!((a.total - b.total).abs() < 0.02, "{} {}", a.total, b.total);
}

#[test]
fn dropping_too_late_is_one_defect_by_the_name_that_came_first() {
    // Hot: too dark long before it is too long.
    let dark = roast(COLOMBIA, 200.0, auto_plus(0.0), 780.0);
    assert_eq!(kinds(&dark), [DefectKind::OverRoasted]);
    // Held cool: the colour hardly moves, the time does.
    let long = roast(COLOMBIA, 200.0, eased(26.0), 900.0);
    let k = kinds(&long);
    assert!(k.contains(&DefectKind::OverDeveloped), "{:?}", long.defects);
    assert!(!k.contains(&DefectKind::OverRoasted), "{:?}", long.defects);
    let d = long.defect(DefectKind::OverDeveloped).unwrap();
    assert!(d.reason.starts_with("Held "), "{}", d.reason);
    assert!(advice(&long).starts_with("Drop much sooner: within "));
    // Then pushed until it burns: still one, and as bad as the worse.
    let r = Recipe::default_auto();
    let pushed: Plan = Box::new(move |m| match m.first_crack_time() {
        Some(t) if m.elapsed() < t + 330.0 => (26.0, 50.0),
        Some(_) => (60.0, 50.0),
        None => (r.gas_at(m.elapsed()), 50.0),
    });
    let q = roast(COLOMBIA, 200.0, pushed, 1_200.0);
    let late = [DefectKind::OverDeveloped, DefectKind::OverRoasted];
    let named: Vec<_> = kinds(&q).into_iter().filter(|k| late.contains(k)).collect();
    assert_eq!(named, [DefectKind::OverDeveloped], "{:?}", q.defects);
    assert!(q.total <= SEVERE_CAP + 1e-4, "{q:?}");
}

#[test]
fn a_crash_that_stalls_the_roast_is_baked_not_stalled() {
    let q = roast(COLOMBIA, 200.0, cut_at(240.0), 1_200.0);
    assert!(q.has(DefectKind::Baked) && !q.has(DefectKind::Stalled));
    assert!(advice(&q).starts_with("Hold the gas"), "{}", advice(&q));
    assert!(q.total < DEFECT_CAP, "its twenty minutes count: {q:?}");
}

#[test]
fn a_hot_drum_at_the_charge_is_not_an_over_roast() {
    // The probe reads 250 °C until the beans cool it.
    let q = roast(COLOMBIA, 230.0, auto_plus(-5.0), 480.0);
    assert!(!q.has(DefectKind::OverRoasted), "{:?}", q.defects);
    let mut r = Roaster::new(COLOMBIA, 250.0, auto_plus(0.0));
    r.model.step(2.0, 0.0, 50.0);
    assert!(r.model.bt() > SECOND_CRACK);
    assert!(!r.report().has(DefectKind::OverRoasted));
}

#[test]
fn the_notes_say_what_the_new_defects_taste_of() {
    let notes = |q: &QualityReport| tasting_notes(&COLOMBIA, q).join(", ");
    let dark = notes(&roast(COLOMBIA, 200.0, auto_plus(0.0), 780.0));
    assert!(dark.starts_with("dark chocolate, smoky"), "{dark}");
    assert!(dark.contains("bitter, charred"), "{dark}");
    let long = notes(&roast(COLOMBIA, 200.0, eased(26.0), 900.0));
    assert!(long.contains("hollow, woody"), "{long}");
    let slow = notes(&roast(COLOMBIA, 200.0, held(40.0, 50.0), 1_200.0));
    assert!(slow.contains("dull, stewed"), "{slow}");
    for n in [dark, long, slow] {
        assert!(!n.contains("sweet"), "{n}");
    }
}

#[test]
fn the_slope_cap_has_no_step() {
    assert_eq!(slope_cap(0.0), 1.0);
    assert!((slope_cap(0.5) - DEFECT_CAP).abs() < 1e-6);
    assert!((slope_cap(1.0) - SEVERE_CAP).abs() < 1e-6);
    assert_eq!(slope_cap(-3.0), 1.0);
    let mut last = 1.0;
    for i in 0..=1_000 {
        let c = slope_cap(i as f32 / 1_000.0);
        assert!(c <= last && last - c < 0.002, "{i}");
        last = c;
    }
}

#[test]
#[ignore]
fn print_bad_roasts() {
    for lot in [COLOMBIA, BRAZIL] {
        let g = good(lot);
        println!("GOOD|{}|{:.1}", lot.origin, score(&lot, &g));
        for (name, charge, plan, drop) in bad_roasts() {
            let q = worst_case(lot, charge, plan, drop);
            let defects: Vec<_> = q
                .defects
                .iter()
                .map(|d| format!("{}: {}", d.kind.label(), d.reason))
                .collect();
            println!(
                "BAD|{}|{name}|{}|{:.1}|{:.3}|{:.2}|{}|{}",
                lot.origin,
                fmt_time(q.drop_time),
                score(&lot, &q),
                q.weight_loss,
                q.progress,
                defects.join("; "),
                advice(&q)
            );
        }
    }
}
