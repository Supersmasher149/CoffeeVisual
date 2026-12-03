use super::*;
use crate::game::thermal::TICK;
use crate::game::{BRAZIL, COLOMBIA, SLICE_BRIEF};
use crate::roaster::framing;
use crate::roaster::parts::build_parts;
use bevy::math::{Mat4, Vec3};
use bevy::mesh::{Mesh, VertexAttributeValues};

const ROAST: CameraMode = CameraMode::Station(Station::Roast);

// ---------------------------------------------------------------- visibility

#[test]
fn shows_at_the_roast_station_only_and_in_photo_on_demand() {
    let hud = RoastHud::default();
    assert!(hud.visible(ROAST, false));
    assert!(!hud.visible(ROAST, true), "hidden during a fly-over");
    for s in [
        Station::Buy,
        Station::Bench,
        Station::Cupping,
        Station::Room,
    ] {
        assert!(!hud.visible(CameraMode::Station(s), false), "{s:?}");
    }
    // The start-up mode, and what bench, record and shots runs stay in.
    assert!(!hud.visible(CameraMode::Photo, false));
    let asked = RoastHud { photo: true, ..hud };
    assert!(asked.visible(CameraMode::Photo, false));
    assert!(!asked.visible(CameraMode::Photo, true));
}

#[test]
fn the_settings_switch_hides_it_everywhere() {
    let off = RoastHud {
        enabled: false,
        photo: true,
    };
    assert!(!off.visible(ROAST, false));
    assert!(!off.visible(CameraMode::Photo, false));
}

#[test]
fn the_key_flips_it_where_it_can_show() {
    let mut hud = RoastHud::default();
    hud.toggle(ROAST);
    assert!(!hud.enabled);
    hud.toggle(CameraMode::Photo);
    assert!(hud.enabled && hud.photo, "asking in Photo switches it on");
    hud.toggle(CameraMode::Photo);
    assert!(hud.enabled && !hud.photo);
    let before = hud;
    hud.toggle(CameraMode::Station(Station::Bench));
    assert_eq!(hud, before);
    assert!(!RoastHud::can_toggle(CameraMode::Station(Station::Room)));
}

#[test]
fn the_start_switch_parses() {
    assert!(!RoastHud::parse(Some("0")).enabled);
    assert!(RoastHud::parse(Some(" Photo ")).photo);
    assert_eq!(RoastHud::parse(None), RoastHud::default());
    assert_eq!(RoastHud::parse(Some("1")), RoastHud::default());
}

// ---------------------------------------------------------------- layout

/// The screen rectangle (logical pixels) of everything under the part called `name`,
/// in the Roast station's framing.
fn on_screen(name: &str, view: Vec2) -> Rect {
    let specs = build_parts();
    let mut world: Vec<Mat4> = Vec::new();
    let mut under = Vec::new();
    for s in &specs {
        let local = s.transform.to_matrix();
        world.push(s.parent.map_or(local, |p| world[p] * local));
        under.push(s.name.starts_with(name) || s.parent.is_some_and(|p| under[p]));
    }
    let pose = framing(Station::Roast);
    let camera = bevy::transform::components::Transform::from_translation(pose.eye())
        .looking_at(pose.focus, Vec3::Y)
        .to_matrix()
        .inverse();
    let half = (pose.fov / 2.0).tan();
    let mut out: Option<Rect> = None;
    for (i, s) in specs.iter().enumerate().filter(|(i, _)| under[*i]) {
        let Some(mesh) = &s.mesh else { continue };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            continue;
        };
        for p in positions {
            let c = camera.transform_point3(world[i].transform_point3(Vec3::from_array(*p)));
            let ndc = Vec2::new(c.x, c.y) / (-c.z * half);
            let at = Vec2::new(
                view.x / 2.0 + ndc.x * view.y / 2.0,
                view.y / 2.0 - ndc.y * view.y / 2.0,
            );
            out = Some(out.map_or(Rect::from_corners(at, at), |r| r.union_point(at)));
        }
    }
    out.unwrap_or_else(|| panic!("no mesh under {name}"))
}

#[test]
fn the_panel_keeps_clear_of_the_console_drum_and_trier() {
    for view in [
        Vec2::new(1280.0, 720.0),
        Vec2::new(1920.0, 1080.0),
        Vec2::new(1280.0, 800.0),
        Vec2::new(2560.0, 1440.0),
    ] {
        let panel = panel_rect(view);
        assert!(
            panel.min.x > 0.0 && panel.max.x <= view.x && panel.max.y <= view.y - BOTTOM + 40.0
        );
        // The game's panel steps to the left while the graph shows; the
        // tallest it gets at the Roast station.
        let aside = Rect::new(10.0, TOP, 10.0 + 290.0, TOP + 200.0);
        for part in [
            "Console",
            "Drum",
            "Trier",
            "CoolingPan",
            "GasDial",
            "AirDial",
        ] {
            let r = on_screen(part, view);
            assert!(r.max.x > 0.0 && r.min.x < view.x, "{part} in view");
            assert!(
                r.intersect(panel).is_empty(),
                "the panel {panel:?} covers {part} {r:?} at {view}"
            );
            assert!(
                r.intersect(aside).is_empty(),
                "the game panel covers {part} {r:?} at {view}"
            );
        }
    }
}

#[test]
fn the_plots_fit_inside_the_graph_without_overlapping() {
    for size in [Vec2::new(348.0, 215.0), Vec2::new(500.0, 400.0)] {
        let (temp, ror) = panes(size);
        assert!(temp.min.x >= GUTTER && temp.max.x < size.x);
        assert!(temp.max.y < ror.min.y && ror.max.y < size.y);
        assert!(temp.height() > ror.height() && ror.height() > 30.0);
        assert_eq!((temp.min.x, temp.max.x), (ror.min.x, ror.max.x));
    }
}

// ---------------------------------------------------------------- axes

#[test]
fn values_map_to_pixels_with_low_at_the_bottom_and_stay_inside() {
    let pane = Rect::new(30.0, 10.0, 230.0, 110.0);
    let axes = Axes {
        t_max: 600.0,
        temp: (50.0, 300.0),
    };
    assert_eq!(x_of(pane, &axes, 0.0), 30.0);
    assert_eq!(x_of(pane, &axes, 300.0), 130.0);
    assert_eq!(x_of(pane, &axes, 9_000.0), 230.0);
    assert_eq!(y_of(pane, axes.temp, 50.0), 110.0);
    assert_eq!(y_of(pane, axes.temp, 300.0), 10.0);
    assert_eq!(y_of(pane, axes.temp, 175.0), 60.0);
    assert_eq!(y_of(pane, ROR_RANGE, -80.0), 110.0, "clamped");
}

fn sample(t: f32, bt: f32, et: f32) -> CurveSample {
    CurveSample {
        t,
        bt,
        et,
        ror: 0.0,
    }
}

#[test]
fn axes_start_at_ten_minutes_and_grow_in_steps() {
    let a = Axes::fit(&[]);
    assert_eq!((a.t_max, a.temp), (600.0, (50.0, 300.0)));
    assert_eq!(a.time_ticks(), [0.0, 120.0, 240.0, 360.0, 480.0, 600.0]);
    assert_eq!(a.temp_ticks(), [50.0, 100.0, 150.0, 200.0, 250.0, 300.0]);
    let t = |last: f32| Axes::fit(&[sample(last, 200.0, 220.0)]).t_max;
    assert_eq!(t(540.0), 600.0, "the auto roast fits without moving");
    assert_eq!(t(580.0), 720.0);
    assert_eq!(t(700.0), 840.0);
    assert_eq!(t(1_200.0), 1_320.0);
    assert!(
        Axes::fit(&[sample(1_200.0, 200.0, 220.0)])
            .time_ticks()
            .len()
            <= 7
    );
    let hot = Axes::fit(&[sample(10.0, 30.0, 340.0)]);
    assert_eq!(hot.temp, (0.0, 350.0));
}

#[test]
fn the_auto_roast_fits_the_default_axes() {
    for lot in [COLOMBIA, BRAZIL] {
        let m = ghost(&Recipe::default_auto(), &lot);
        let a = Axes::fit(m.curve());
        assert_eq!((a.t_max, a.temp), (600.0, (50.0, 300.0)), "{}", lot.origin);
        let (tp, _) = m.turning_point().unwrap();
        for s in m.curve().iter().filter(|s| s.t > tp + 30.0) {
            assert!(s.ror > ROR_RANGE.0 && s.ror < ROR_RANGE.1, "{}", s.ror);
        }
    }
}

// ---------------------------------------------------------------- downsampling

#[test]
fn downsampling_thins_but_keeps_ends_order_and_spikes() {
    let mut pts: Vec<Vec2> = (0..1_000)
        .map(|i| Vec2::new(i as f32 * 0.25, 5.0))
        .collect();
    pts[401].y = 100.0;
    pts[703].y = -40.0;
    let thin = downsample(&pts, 1.0);
    assert!(thin.len() < 520, "{}", thin.len());
    assert_eq!(thin[0], pts[0]);
    assert_eq!(*thin.last().unwrap(), *pts.last().unwrap());
    assert!(thin.contains(&pts[401]) && thin.contains(&pts[703]));
    assert!(thin.windows(2).all(|w| w[0].x <= w[1].x));
}

#[test]
fn a_short_or_sparse_curve_is_left_alone() {
    let pts: Vec<Vec2> = (0..50)
        .map(|i| Vec2::new(i as f32 * 3.0, i as f32))
        .collect();
    assert_eq!(downsample(&pts, 1.0), pts);
    assert_eq!(downsample(&pts[..1], 1.0), pts[..1]);
    assert!(downsample(&[], 1.0).is_empty());
}

// ---------------------------------------------------------------- ghost

fn auto_cycle(lot: Lot, secs: f32) -> RoastCycle {
    let mut c = RoastCycle::default();
    c.lot = lot;
    c.press_enter(); // Preheat
    c.press_enter(); // Charge
    c.press_enter(); // Roast
    c.step(secs);
    c
}

#[test]
fn the_ghost_is_exactly_the_auto_roast_of_the_lot() {
    let recipe = Recipe::default_auto();
    for lot in [COLOMBIA, BRAZIL] {
        let target = ghost(&recipe, &lot);
        assert_eq!(target.curve().last().unwrap().t, 540.0);
        let c = auto_cycle(lot, 400.0);
        let live = c.heat.curve();
        assert_eq!(live.len(), 401);
        assert_eq!(live, &target.curve()[..401], "{}", lot.origin);
    }
    assert_ne!(
        ghost(&recipe, &COLOMBIA).curve(),
        ghost(&recipe, &BRAZIL).curve()
    );
}

#[test]
fn the_finished_roast_is_kept_until_the_next_charge() {
    let mut c = RoastCycle::default();
    let mut t = Tracker::default();
    t.follow(&c);
    assert_eq!(t.status, Status::Waiting);
    c = auto_cycle(COLOMBIA, 100.0);
    t.follow(&c);
    assert_eq!(t.status, Status::Live);
    c.press_enter(); // drop
    for _ in 0..6 {
        t.follow(&c);
        assert_eq!(t.status, Status::Dropped, "{:?}", c.phase);
        assert!(c.heat.curve().len() > 90);
        c.press_enter(); // Cool, Done, Idle, Preheat, Charge, Roast
    }
    t.follow(&c);
    assert_eq!(t.status, Status::Live);
    c.step(30.0);
    c.abort();
    t.follow(&c);
    assert_eq!(t.status, Status::Aborted);
}

#[test]
fn the_graph_keeps_the_roasted_lot() {
    let mut t = Tracker::default();
    let mut c = auto_cycle(BRAZIL, 100.0);
    t.follow(&c);
    c.press_enter();
    c.lot = COLOMBIA; // the next lot is chosen while the beans cool
    t.follow(&c);
    assert_eq!(t.lot, Some(BRAZIL));
}

// ---------------------------------------------------------------- warnings

type Plan = fn(f32) -> (f32, f32);

fn auto_plan(t: f32) -> (f32, f32) {
    let r = Recipe::default_auto();
    (r.gas_at(t), r.air_at(t))
}
/// A gas cut at about 3:30, then more gas to catch up.
fn baked(t: f32) -> (f32, f32) {
    let (g, a) = auto_plan(t);
    let g = match t {
        180.0..240.0 => g * (t - 210.0).abs() / 30.0,
        270.0.. => g + 15.0,
        _ => g,
    };
    (g, a)
}
fn scorched(_: f32) -> (f32, f32) {
    (90.0, 10.0)
}
/// The auto recipe with its gas knots at 7:30 and 8:00 turned up: a late spike.
fn flicked(t: f32) -> (f32, f32) {
    let mut r = Recipe::default_auto();
    for k in r.gas.iter_mut().filter(|k| (450.0..=480.0).contains(&k.0)) {
        k.1 = 80.0;
    }
    (r.gas_at(t), r.air_at(t))
}
fn early_flick(t: f32) -> (f32, f32) {
    let (g, a) = auto_plan(t);
    (
        if (200.0..=230.0).contains(&t) {
            85.0
        } else {
            g
        },
        a,
    )
}
fn gas_off(t: f32) -> (f32, f32) {
    let (g, a) = auto_plan(t);
    (if t > 300.0 { 0.0 } else { g }, a)
}

/// Charged and left alone: no first crack by 12:00, then far too dark.
fn slow(_: f32) -> (f32, f32) {
    (40.0, 50.0)
}
/// So slow there may be no first crack at all.
fn slower(_: f32) -> (f32, f32) {
    (35.0, 50.0)
}
/// The auto recipe eased off at first crack and held.
fn held_cool(t: f32) -> (f32, f32) {
    let (g, a) = auto_plan(t);
    (if t > 464.0 { 28.0 } else { g }, a)
}
/// Cut just before the stall limit, so the crash and the stall come together.
fn cut_late(t: f32) -> (f32, f32) {
    let (g, a) = slow(t);
    (if t > 640.0 { 0.0 } else { g + 4.0 }, a)
}

/// Roasts `plan` to `drop` seconds, collecting every warning shown on the way.
fn watch(lot: &Lot, plan: Plan, drop: f32) -> (Vec<Warning>, Vec<Warning>) {
    let mut m = ThermalModel::preheated(200.0);
    m.set_burner(plan(0.0).0);
    m.charge(lot, 12.0);
    let mut shown: Vec<Warning> = Vec::new();
    while m.elapsed() < drop {
        let (g, a) = plan(m.elapsed());
        m.step(TICK, g, a);
        if m.elapsed().fract() == 0.0 {
            for w in warnings(&m, lot, &SLICE_BRIEF, true, planned_secs()) {
                if !shown.iter().any(|s| s.kind == w.kind) {
                    shown.push(w);
                }
            }
        }
    }
    let last = warnings(&m, lot, &SLICE_BRIEF, false, planned_secs());
    (shown, last)
}

#[test]
fn live_warnings_never_flag_what_the_final_report_would_not() {
    let plans: [(&str, Plan); 10] = [
        ("slow", slow),
        ("slower", slower),
        ("held cool", held_cool),
        ("cut late", cut_late),
        ("auto", auto_plan),
        ("baked", baked),
        ("scorched", scorched),
        ("flicked", flicked),
        ("early flick", early_flick),
        ("gas off", gas_off),
    ];
    for (name, plan) in plans {
        for lot in [COLOMBIA, BRAZIL] {
            for drop in [300.0, 420.0, 480.0, 540.0, 700.0, 725.0, 900.0, 1_200.0] {
                let (shown, last) = watch(&lot, plan, drop);
                for w in &shown {
                    assert!(
                        last.iter().any(|f| f.kind == w.kind && f.time == w.time),
                        "{name} on {} dropped at {drop}: showed {w:?}, report {last:?}",
                        lot.origin
                    );
                }
            }
        }
    }
}

#[test]
fn live_warnings_name_a_crash_a_scorch_and_a_flick_before_the_drop() {
    for (plan, kind, word, drop) in [
        (baked as Plan, DefectKind::Baked, "RoR CRASH", 520.0),
        (scorched, DefectKind::Scorching, "SCORCHING", 420.0),
        (flicked, DefectKind::Flick, "FLICK", 540.0),
    ] {
        let (shown, _) = watch(&COLOMBIA, plan, drop);
        let w = shown
            .iter()
            .find(|w| w.kind == kind)
            .unwrap_or_else(|| panic!("no live {kind:?}: {shown:?}"));
        assert!(w.text.starts_with(word), "{}", w.text);
        assert!(w.time.unwrap() < drop);
    }
}

#[test]
fn a_roast_going_too_far_is_warned_of_while_it_does() {
    for (plan, kind, word, drop) in [
        (slow as Plan, DefectKind::Stalled, "STALLED", 900.0),
        (slow, DefectKind::OverRoasted, "OVER-ROASTED", 1_200.0),
        (auto_plan, DefectKind::OverRoasted, "OVER-ROASTED", 700.0),
        (
            held_cool,
            DefectKind::OverDeveloped,
            "OVER-DEVELOPED",
            800.0,
        ),
    ] {
        let (shown, last) = watch(&COLOMBIA, plan, drop);
        let w = shown
            .iter()
            .find(|w| w.kind == kind)
            .unwrap_or_else(|| panic!("no live {kind:?}: {shown:?}"));
        assert!(w.text.starts_with(word), "{}", w.text);
        assert!(w.time.unwrap() < drop);
        assert!(last.contains(w), "{last:?}");
    }
}

#[test]
fn a_good_roast_shows_no_warning() {
    let (shown, last) = watch(&COLOMBIA, auto_plan, 540.0);
    assert!(shown.is_empty() && last.is_empty(), "{shown:?} {last:?}");
}

#[test]
fn underdeveloped_is_said_only_after_the_drop() {
    let (shown, last) = watch(&COLOMBIA, auto_plan, 360.0);
    assert!(shown.is_empty(), "{shown:?}");
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].text, "UNDERDEVELOPED: no first crack");
}

#[test]
fn the_final_strip_is_the_final_report() {
    let m = {
        let mut m = ThermalModel::preheated(200.0);
        m.charge(&COLOMBIA, 12.0);
        while m.elapsed() < 520.0 {
            let (g, a) = baked(m.elapsed());
            m.step(TICK, g, a);
        }
        m
    };
    let strip: Vec<_> = warnings(&m, &COLOMBIA, &SLICE_BRIEF, false, 540.0)
        .iter()
        .map(|w| (w.kind, w.time))
        .collect();
    let report: Vec<_> = roast_quality(&m, &COLOMBIA, &SLICE_BRIEF)
        .defects
        .iter()
        .map(|d| (d.kind, d.time))
        .collect();
    assert_eq!(strip, report);
    assert!(!strip.is_empty());
}

#[test]
fn every_warning_fits_one_line_of_the_narrowest_panel() {
    let width = panel_rect(Vec2::new(1280.0, 720.0)).width() - 22.0;
    for kind in [
        DefectKind::Scorching,
        DefectKind::Baked,
        DefectKind::Flick,
        DefectKind::Underdeveloped,
        DefectKind::OverRoasted,
        DefectKind::OverDeveloped,
        DefectKind::Stalled,
    ] {
        for fc in [None, Some(1.0)] {
            let line = format!("! {}", words(kind, Some(1_199.0), fc));
            assert!(line.chars().count() as f32 * 6.6 <= width, "{line}");
        }
    }
}

// ---------------------------------------------------------------- development

#[test]
fn development_is_read_against_the_briefs_window() {
    let run = |secs: f32| Recipe::default_auto().run(&COLOMBIA, secs);
    let d = development(&run(300.0), &SLICE_BRIEF, Status::Live);
    assert_eq!(d.window, Window::Waiting);
    assert_eq!(d.text, "after first crack · target 15-25%");
    let d = development(&run(480.0), &SLICE_BRIEF, Status::Live);
    assert_eq!(d.window, Window::Below, "{}", d.text);
    assert!(d.text.contains("below target"), "{}", d.text);
    let d = development(&run(560.0), &SLICE_BRIEF, Status::Live);
    assert_eq!(d.window, Window::Inside, "{}", d.text);
    let d = development(&run(700.0), &SLICE_BRIEF, Status::Dropped);
    assert_eq!(d.window, Window::Above, "{}", d.text);
    let d = development(&run(300.0), &SLICE_BRIEF, Status::Dropped);
    assert!(d.text.starts_with("no first crack"), "{}", d.text);
}

// ---------------------------------------------------------------- redraw gate

#[test]
fn redraws_only_on_change_and_at_most_ten_times_a_second() {
    let mut g = Gate::default();
    assert!(g.due(0.0, 1));
    assert!(!g.due(5.0, 1), "nothing changed");
    assert!(g.due(5.0, 2));
    assert!(!g.due(5.05, 3), "too soon");
    assert!(g.due(5.1, 3), "the held change gets through");
    g.reset();
    assert!(g.due(5.1, 3), "shown again at once");
    // A value changing every frame for a second at 200 fps.
    let mut g = Gate::default();
    let drawn = (0..200).filter(|i| g.due(*i as f32 * 0.005, *i)).count();
    assert!((9..=11).contains(&drawn), "{drawn}");
}
