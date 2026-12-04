//! The top of the screen as Bevy really lays it out (the headless app, renderer off):
//! the progress strip, the station tabs under it, and the panels and hint around them.

use super::bench::BenchRoot;
use super::controlbar::BarAction;
use super::cupping::CupPanelRoot;
use super::game_panel::{HintBox, PanelRoot};
use super::help::{HelpBackdrop, HelpOpen};
use super::progress::{IdleText, StripPanel, idle_message};
use super::result::{AwayRoot, CardRoot};
use super::room::{DayPanel, RoomSign};
use super::speed::{SpeedButton, SpeedPanel};
use super::stations::StationTab;
use super::waiting::WaitPanel;
use crate::game::bench::tests::at_the_bench;
use crate::game::bench::{BenchDesk, BenchStep};
use crate::game::day::{DayEntry, DayLog, EndDay, Outcome};
use crate::game::quality::{Defect, DefectKind};
use crate::game::room::PLACES;
use crate::game::scenarios::scenarios;
use crate::game::state::tests::{Rig, rigs};
use crate::game::{Bags, COLOMBIA, CupAction, GameCommand, GameState, Stage};
use crate::roaster::{
    BeanSettling, CameraMode, HeadlessTarget, RoastCycle, Station, StationAccess, StationRequest,
    framing, smoke_app,
};
use crate::scenery::extras::cup_at;
use bevy::prelude::*;
use bevy::render::render_resource::Extent3d;
use bevy::ui::UiGlobalTransform;

fn rect_of(app: &mut App, entity: Entity) -> Rect {
    let node = app.world().get::<ComputedNode>(entity).expect("a node");
    let at = app
        .world()
        .get::<UiGlobalTransform>(entity)
        .expect("placed");
    let k = node.inverse_scale_factor();
    Rect::from_center_size(at.affine().translation * k, node.size() * k)
}

fn app_at(width: u32, height: u32) -> App {
    let mut app = smoke_app(false);
    let target = app.world().resource::<HeadlessTarget>().0.clone();
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .get_mut(&target)
        .expect("the off-screen image")
        .resize(Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        });
    for _ in 0..10 {
        app.update();
    }
    app
}

fn strip_and_tabs(app: &mut App) -> (Rect, Rect) {
    let strip = app
        .world_mut()
        .query_filtered::<Entity, With<StripPanel>>()
        .single(app.world())
        .unwrap();
    let tabs = app
        .world_mut()
        .query_filtered::<&ChildOf, With<StationTab>>()
        .iter(app.world())
        .next()
        .unwrap()
        .parent();
    (rect_of(app, strip), rect_of(app, tabs))
}

#[test]
fn the_station_tabs_sit_clear_under_the_strip() {
    for (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        // Idle in the demo, then mid-roast in the game, where the strip is fullest.
        for round in 0..2 {
            let (strip, tabs) = strip_and_tabs(&mut app);
            assert!(strip.height() > 40.0 && tabs.height() > 15.0, "laid out");
            assert!((strip.center().x - w as f32 / 2.0).abs() < 2.0, "{strip:?}");
            assert!(
                tabs.min.y >= strip.max.y,
                "round {round} at {w}x{h}: tabs {tabs:?} cover the strip {strip:?}"
            );
            let hud = super::hud::panel_rect(Vec2::new(w as f32, h as f32));
            assert!(
                tabs.max.x < hud.min.x,
                "tabs {tabs:?} reach the graph {hud:?}"
            );
            app.world_mut().write_message(GameCommand::Play);
            app.world_mut()
                .write_message(GameCommand::ChooseLot(COLOMBIA));
            for _ in 0..3 {
                app.update();
            }
            app.world_mut()
                .write_message(crate::roaster::CycleAction::Next);
            for _ in 0..20 {
                app.update();
            }
        }
    }
}

fn tabs_of(app: &mut App) -> Rect {
    strip_and_tabs(app).1
}

fn only<M: Component>(app: &mut App) -> Rect {
    let e = app
        .world_mut()
        .query_filtered::<Entity, With<M>>()
        .single(app.world())
        .unwrap();
    rect_of(app, e)
}

#[test]
fn the_game_panel_and_hint_cover_neither_strip_nor_tabs() {
    for (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        app.world_mut().write_message(GameCommand::Play);
        for _ in 0..3 {
            app.update();
        }
        // A closed station asked for: its hint appears.
        app.world_mut()
            .write_message(StationRequest(CameraMode::Station(Station::Bench)));
        for _ in 0..3 {
            app.update();
        }
        let (strip, tabs) = strip_and_tabs(&mut app);
        let panel = only::<super::buy::BuyRoot>(&mut app);
        let hint = only::<HintBox>(&mut app);
        assert!(panel.height() > 100.0 && hint.height() > 10.0, "shown");
        // The lot cards stay clear of the control bar and inside the screen.
        let bar = only::<super::controlbar::BarPanel>(&mut app);
        assert!(
            panel.intersect(bar).is_empty(),
            "{panel:?} {bar:?} at {w}x{h}"
        );
        assert!(panel.max.x <= w as f32 && panel.max.y <= h as f32 - 60.0);
        // The carry cue sits above the bar and below the tabs.
        app.world_mut()
            .write_message(StationRequest(CameraMode::Station(Station::Buy)));
        for _ in 0..30 {
            app.update();
        }
        app.world_mut()
            .write_message(crate::game::BuyInput::Buy(None));
        for _ in 0..3 {
            app.update();
        }
        let cue = only::<super::buy::CarryCue>(&mut app);
        let cue_panel = app
            .world_mut()
            .query_filtered::<&Children, With<super::buy::CarryCue>>()
            .single(app.world())
            .unwrap()[0];
        let cue_panel = rect_of(&mut app, cue_panel);
        assert!(cue.height() > 30.0);
        for (other, o) in [("bar", bar), ("cards", panel), ("tabs", tabs_of(&mut app))] {
            assert!(
                cue_panel.intersect(o).is_empty(),
                "at {w}x{h} the cue {cue_panel:?} covers the {other} {o:?}"
            );
        }
        // The roast panel with a loaded batch, at Roast.
        for _ in 0..40 {
            app.update();
        }
        let panel = only::<PanelRoot>(&mut app);
        for (name, r) in [("panel", panel), ("hint", hint)] {
            for (other, o) in [("strip", strip), ("tabs", tabs)] {
                assert!(
                    r.intersect(o).is_empty(),
                    "at {w}x{h} the {name} {r:?} covers the {other} {o:?}"
                );
            }
        }
    }
}

#[test]
fn the_strip_follows_the_game() {
    let mut app = app_at(1280, 720);
    let shown = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&Text, With<IdleText>>()
            .single(app.world())
            .unwrap()
            .0
            .clone()
    };
    assert_eq!(shown(&mut app), "Ready — press Enter or Start");
    app.world_mut().write_message(GameCommand::Play);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(shown(&mut app), "Next: pick a coffee at Buy");
    assert_eq!(
        shown(&mut app),
        idle_message(app.world().resource::<GameState>())
    );
    // One line of the strip, not two.
    let (strip, tabs) = strip_and_tabs(&mut app);
    assert!(tabs.min.y >= strip.max.y);
}

/// Where a world point lands on a `view`-sized screen through a station's framing.
fn on_screen(station: Station, p: Vec3, view: Vec2) -> Vec2 {
    framing(station).on_screen(p, view)
}

#[test]
fn the_bench_panel_covers_neither_the_chrome_nor_the_scale_and_bags() {
    for (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        app.world_mut().write_message(GameCommand::Play);
        app.update();
        app.insert_resource(at_the_bench(COLOMBIA));
        app.world_mut().resource_mut::<StationAccess>().open[Station::Bench.index()] = true;
        app.world_mut()
            .write_message(StationRequest(CameraMode::Station(Station::Bench)));
        for _ in 0..30 {
            app.update();
        }
        // The fullest panel: weighed and bagged.
        for _ in 0..4 {
            let game = app.world().resource::<GameState>().clone();
            let mut desk = *app.world().resource::<BenchDesk>();
            if desk.step(&game) == Some(BenchStep::Done) {
                break;
            }
            if let Some(cmd) = desk.confirm(&game) {
                app.world_mut().write_message(cmd);
            }
            app.insert_resource(desk);
            for _ in 0..20 {
                app.update();
            }
        }
        let (strip, tabs) = strip_and_tabs(&mut app);
        let panel = only::<BenchRoot>(&mut app);
        assert!(panel.height() > 200.0, "shown: {panel:?}");
        let bar = control_bar(&mut app);
        for (name, o) in [("strip", strip), ("tabs", tabs), ("control bar", bar)] {
            assert!(
                panel.intersect(o).is_empty(),
                "at {w}x{h} the panel {panel:?} covers the {name} {o:?}"
            );
        }
        let head = crate::scenery::bench_station::head();
        let mut points: Vec<Vec3> = [
            (-0.135, 0.05),
            (0.135, 0.05),
            (-0.135, -0.05),
            (0.135, -0.05),
        ]
        .map(|(x, y)| head.transform_point(Vec3::new(x, y, 0.012)))
        .to_vec();
        for i in 0..crate::game::bench::STACK_MAX {
            let t = crate::scenery::bench_station::stack_slot(i).translation;
            points.extend([t + Vec3::Y * 0.1, t - Vec3::Y * 0.09]);
        }
        for p in points {
            let at = on_screen(Station::Bench, p, Vec2::new(w as f32, h as f32));
            assert!(
                at.y > tabs.max.y && at.y < bar.min.y && at.x > 0.0 && at.x < panel.min.x,
                "at {w}x{h} {p} is drawn at {at}, under the chrome (panel {panel:?})"
            );
        }
    }
}

fn control_bar(app: &mut App) -> Rect {
    let button = app
        .world_mut()
        .query_filtered::<&ChildOf, With<BarAction>>()
        .iter(app.world())
        .next()
        .unwrap()
        .parent();
    let bar = app.world().get::<ChildOf>(button).unwrap().parent();
    rect_of(app, bar)
}

/// The one child of the entity holding `M`: the panel itself.
fn panel_in<M: Component>(app: &mut App) -> Rect {
    let child = app
        .world_mut()
        .query_filtered::<&Children, With<M>>()
        .single(app.world())
        .unwrap()[0];
    rect_of(app, child)
}

fn apart(what: &str, at: (u32, u32), a: (&str, Rect), others: &[(&str, Rect)]) {
    for (name, o) in others {
        assert!(
            a.1.intersect(*o).is_empty(),
            "{what} at {at:?}: the {} {:?} covers the {name} {o:?}",
            a.0,
            a.1
        );
    }
}

fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        app.update();
    }
}

fn go(app: &mut App, station: Station) {
    app.world_mut()
        .write_message(StationRequest(CameraMode::Station(station)));
    frames(app, 30);
}

fn reveal(app: &mut App) {
    app.world_mut().write_message(CupAction::Confirm);
    app.world_mut().write_message(CupAction::Confirm);
    frames(app, 8);
    assert_eq!(app.world().resource::<GameState>().stage(), Stage::Result);
}

/// The bar's panel takes no room (the full result card has it).
fn bar_hidden(app: &mut App) -> bool {
    let node = app
        .world_mut()
        .query_filtered::<&Node, With<super::controlbar::BarPanel>>()
        .single(app.world())
        .unwrap();
    node.display == Display::None
}

/// Every text under `root` is inside `card`, and no two of them overlap.
fn texts_fit(app: &mut App, root: Entity, card: Rect, what: &str) {
    let mut stack = vec![root];
    let mut found = Vec::new();
    while let Some(e) = stack.pop() {
        if let Some(children) = app.world().get::<Children>(e) {
            stack.extend(children.iter());
        }
        if let Some(t) = app.world().get::<Text>(e) {
            let t = t.0.clone();
            found.push((t, rect_of(app, e)));
        }
    }
    assert!(found.len() > 3, "{what}: {found:?}");
    let slack = card.inflate(0.5);
    for (i, (t, r)) in found.iter().enumerate() {
        assert!(
            r.width() > 0.0 && r.height() > 0.0,
            "{what}: {t:?} has no room"
        );
        assert!(
            slack.contains(r.min) && slack.contains(r.max),
            "{what}: {t:?} at {r:?} leaves the card {card:?}"
        );
        for (u, o) in &found[i + 1..] {
            let both = r.inflate(-1.0).intersect(o.inflate(-1.0));
            // The graph's own labels are placed by the graph, which has its tests.
            let graph = r.height() <= 14.0 && o.height() <= 14.0;
            assert!(
                graph || both.is_empty(),
                "{what}: {t:?} {r:?} overlaps {u:?} {o:?}"
            );
        }
    }
}

/// The cupping panel before the reveal, and the result card after it, of every kind of
/// roast stay on the screen and clear of the strip, tabs, hint and each other.
#[test]
fn the_cupping_panel_and_result_card_fit_every_roast() {
    for size @ (w, h) in [(1280, 720), (1920, 1080)] {
        let view = Vec2::new(w as f32, h as f32);
        let mut app = app_at(w, h);
        for scenario in scenarios() {
            app.world_mut().insert_resource(scenario.poured());
            go(&mut app, Station::Cupping);
            // A closed station asked for: its hint is up too.
            go(&mut app, Station::Bench);
            let what = format!("{} at {size:?}", scenario.name);
            let panel = panel_in::<CupPanelRoot>(&mut app);
            let (strip, tabs) = strip_and_tabs(&mut app);
            let bar = control_bar(&mut app);
            assert!(panel.height() > 100.0, "{what}: shown");
            assert!(
                panel.min.x >= 0.0 && panel.max.x <= view.x && panel.max.y <= view.y,
                "{what}: off screen {panel:?}"
            );
            apart(
                &what,
                size,
                ("cupping panel", panel),
                &[("strip", strip), ("tabs", tabs), ("control bar", bar)],
            );
            for cup in 0..6 {
                for dy in [0.0, 0.056] {
                    let p = on_screen(Station::Cupping, cup_at(cup) + Vec3::Y * dy, view);
                    assert!(
                        !panel.contains(p),
                        "{what}: cup {cup} at {p} under {panel:?}"
                    );
                }
            }
            go(&mut app, Station::Cupping);
            reveal(&mut app);
            // A closed station asked for again, so the hint is up over the card.
            go(&mut app, Station::Roast);
            card_fits(&mut app, size, &what);
            app.world_mut().write_message(GameCommand::Quit);
            frames(&mut app, 30);
            assert!(!bar_hidden(&mut app), "{what}: the bar is back");
        }
    }
}

/// The full card at the tray, and the small one at another station.
fn card_fits(app: &mut App, size @ (w, h): (u32, u32), what: &str) {
    let view = Vec2::new(w as f32, h as f32);
    assert!(bar_hidden(app), "{what}: the card has the bar's room");
    let card = panel_in::<CardRoot>(app);
    let (strip, tabs) = strip_and_tabs(app);
    let hint = only::<HintBox>(app);
    assert!(hint.height() > 10.0, "{what}: the hint is up");
    let fps = fps_rect(app);
    assert!(card.height() > 300.0, "{what}: shown {card:?}");
    assert!(
        card.min.x >= 0.0 && card.max.x <= view.x && card.max.y <= view.y,
        "{what}: off screen {card:?}"
    );
    assert!((card.center().x - view.x / 2.0).abs() < 2.0, "{card:?}");
    apart(
        what,
        size,
        ("result card", card),
        &[
            ("strip", strip),
            ("tabs", tabs),
            ("hint", hint),
            ("FPS counter", fps),
        ],
    );
    let root = app
        .world_mut()
        .query_filtered::<Entity, With<CardRoot>>()
        .single(app.world())
        .unwrap();
    texts_fit(app, root, card, what);
    // Away from the tray: on the left at the Room (the day summary has the right).
    go(app, Station::Room);
    assert!(!bar_hidden(app), "{what}: the bar is back at Room");
    let small = panel_in::<AwayRoot>(app);
    let bar = control_bar(app);
    let (strip, tabs) = strip_and_tabs(app);
    assert!(small.height() > 100.0, "{what}: the small card");
    assert!(
        small.min.x >= 0.0 && small.max.x < view.x / 2.0,
        "{small:?}"
    );
    apart(
        what,
        size,
        ("small card", small),
        &[
            ("strip", strip),
            ("tabs", tabs),
            ("control bar", bar),
            ("FPS counter", fps),
        ],
    );
    let root = app
        .world_mut()
        .query_filtered::<Entity, With<AwayRoot>>()
        .single(app.world())
        .unwrap();
    texts_fit(app, root, small, what);
}

fn fps_rect(app: &mut App) -> Rect {
    let e = app
        .world_mut()
        .query_filtered::<Entity, With<crate::fps::FpsRoot>>()
        .single(app.world())
        .unwrap();
    rect_of(app, e)
}

/// The wordiest card there could be: five defects with long reasons, a previous
/// score and the longest advice.
#[test]
fn the_wordiest_result_card_fits() {
    let long = "Give the beans more time after first crack: drop a little later, \
                or lower the gas so the finish is gentler.";
    for size @ (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        let great = &scenarios()[0];
        let mut game = great.poured();
        game.apply(GameCommand::Cupped).unwrap();
        game.apply(GameCommand::RoastAgain).unwrap();
        great.roast_next(&mut game, None);
        let defects = [
            (
                DefectKind::Scorching,
                "Drum air passed 240 °C by 12:34, the beans scorched",
            ),
            (DefectKind::Baked, "RoR crashed at 13:47"),
            (
                DefectKind::Stalled,
                "No first crack in 20:00 (the beans reached 188 °C of 196 °C)",
            ),
            (
                DefectKind::OverDeveloped,
                "Held 12:36 after first crack (63%), too long from 11:24",
            ),
            (
                DefectKind::Flick,
                "RoR flicked back up late in the roast, at 18:59",
            ),
        ]
        .map(|(kind, reason)| Defect {
            kind,
            time: Some(300.0),
            severity: 1.0,
            reason: reason.to_owned(),
        });
        game.tamper(|batch| {
            batch.roast.as_mut().unwrap().quality.defects = defects.to_vec();
        });
        app.world_mut().insert_resource(game);
        go(&mut app, Station::Cupping);
        reveal(&mut app);
        app.world_mut().resource_mut::<GameState>().tamper(|batch| {
            let cup = batch.cup.as_mut().unwrap();
            cup.advice = long.to_owned();
            cup.notes = vec![
                "dark chocolate, smoky",
                "dull",
                "stewed",
                "bready",
                "flat",
                "papery",
                "bitter",
                "charred",
                "burnt, ashy edges",
                "rough finish",
            ];
        });
        go(&mut app, Station::Roast);
        card_fits(&mut app, size, "wordiest");
    }
}

/// Puts the game and its roast where this rig has them, and the camera at the Room.
fn set_game(app: &mut App, rig: Rig) {
    *app.world_mut().resource_mut::<StationAccess>() = crate::game::plugin::access(&rig.game);
    app.world_mut().insert_resource(rig.game);
    app.world_mut().insert_resource(rig.cycle);
    frames(app, 2);
    go(app, Station::Room);
}

fn wordy(n: usize) -> Vec<DayEntry> {
    (0..n)
        .map(|i| DayEntry {
            lot: "Colombia",
            green_kg: 12.0,
            outcome: if i % 4 == 3 {
                Outcome::Scrapped
            } else {
                Outcome::Cupped {
                    roasted_kg: 10.73,
                    bags: Bags::from_kg(10.73),
                    score: 88.8,
                    defect: Some(DefectKind::OverDeveloped),
                }
            },
        })
        .collect()
}

/// The Room at every point of the game with no, one and many batches: the day summary,
/// the panel moved to its left, the signs and the hint cover nothing and each other.
#[test]
fn the_day_summary_fits_at_every_point_of_the_game() {
    for size @ (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        app.world_mut().write_message(GameCommand::Play);
        // The phases are looked at one by one: they must not run on meanwhile.
        app.world_mut()
            .write_message(crate::roaster::SettingsRequest::QuickWaits(false));
        frames(&mut app, 3);
        go(&mut app, Station::Room);
        go(&mut app, Station::Room);
        for (point, rig) in rigs() {
            if !rig.game.playing() {
                continue;
            }
            let want = (rig.game.stage(), rig.game.step());
            set_game(&mut app, rig);
            for n in [0, 1, 40] {
                let mut log = DayLog::default();
                wordy(n).into_iter().for_each(|e| log.add(e));
                for ask in [false, true] {
                    app.world_mut().insert_resource(log.clone());
                    app.world_mut().insert_resource(EndDay::default());
                    if ask {
                        app.world_mut()
                            .write_message(crate::game::RoomInput::EndDay);
                    }
                    frames(&mut app, 8);
                    let what = format!("{point}, {n} batches, asked: {ask}");
                    room_fits(&mut app, size, &what);
                    let game = app.world().resource::<GameState>();
                    assert_eq!((game.stage(), game.step()), want, "{what}");
                }
            }
        }
        // A closed place hovered: its hint too.
        app.world_mut()
            .write_message(crate::game::RoomInput::Hover(Some(Station::Cupping)));
        frames(&mut app, 8);
        room_fits(&mut app, size, "hover");
    }
}

fn room_fits(app: &mut App, size @ (w, h): (u32, u32), what: &str) {
    let what = &format!("{what} at {w}x{h}");
    let (strip, tabs) = strip_and_tabs(app);
    let root = app
        .world_mut()
        .query_filtered::<Entity, With<DayPanel>>()
        .single(app.world())
        .unwrap();
    let day = panel_in::<DayPanel>(app);
    texts_fit(app, root, day, what);
    let mut parts = vec![
        ("strip", strip),
        ("tabs", tabs),
        ("bar", control_bar(app)),
        ("fps", fps_rect(app)),
        ("hint", only::<HintBox>(app)),
        ("day summary", day),
    ];
    // Whatever other panel is up, moved to the left.
    parts.extend(left_panels(app));
    let signs: Vec<(Station, Entity)> = app
        .world_mut()
        .query::<(Entity, &RoomSign)>()
        .iter(app.world())
        .map(|(e, s)| (s.0, e))
        .collect();
    assert_eq!(signs.len(), PLACES.len());
    for (s, e) in signs {
        parts.push((s.name(), rect_of(app, e)));
        assert!(parts.last().unwrap().1.width() > 40.0, "{what}: {s:?}");
    }
    let screen = Rect::new(0.0, 0.0, w as f32, h as f32);
    for (i, (name, r)) in parts.iter().enumerate() {
        if r.is_empty() {
            continue;
        }
        assert!(
            screen.contains(r.min) && screen.contains(r.max),
            "{what}: {name} {r:?} is off screen"
        );
        apart(what, size, (name, *r), &parts[i + 1..]);
    }
    // The objects are drawn clear of the day summary, and inside the chrome.
    let view = Vec2::new(w as f32, h as f32);
    for p in crate::roaster::station::subjects(Station::Room) {
        let at = on_screen(Station::Room, p, view);
        assert!(
            at.y > tabs.max.y && at.y < h as f32 - 150.0 && at.x > 0.0 && at.x < day.min.x,
            "{what}: {p} is drawn at {at}"
        );
    }
}

fn left_panels(app: &mut App) -> Vec<(&'static str, Rect)> {
    let mut out = Vec::new();
    fn add<M: Component>(app: &mut App, name: &'static str, out: &mut Vec<(&'static str, Rect)>) {
        let roots: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<M>>()
            .iter(app.world())
            .collect();
        for e in roots {
            let r = rect_of(app, e);
            if r.width() > 1.0 && r.height() > 1.0 {
                out.push((name, r));
            }
        }
    }
    add::<PanelRoot>(app, "game panel", &mut out);
    add::<WaitPanel>(app, "wait panel", &mut out);
    add::<BenchRoot>(app, "bench panel", &mut out);
    add::<CupPanelRoot>(app, "cupping panel", &mut out);
    add::<AwayRoot>(app, "result panel", &mut out);
    add::<super::buy::BuyRoot>(app, "buy panel", &mut out);
    out
}

#[test]
fn the_help_panel_fits() {
    for (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        app.world_mut().resource_mut::<HelpOpen>().0 = true;
        frames(&mut app, 5);
        let r = panel_in::<HelpBackdrop>(&mut app);
        assert!(
            r.min.y >= 0.0 && r.max.y <= h as f32 && r.height() > 100.0,
            "{r:?} at {w}x{h}"
        );
    }
}

/// The Roast station with a batch on it, paused in each phase: the wait panel, the speed
/// controls, the graph and the Drop button beside everything else there.
#[test]
fn the_skip_drop_and_speed_controls_fit_in_every_phase() {
    use crate::roaster::{CycleAction, RoastPhase, SettingsRequest};
    for size @ (w, h) in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(w, h);
        app.world_mut().write_message(GameCommand::Play);
        frames(&mut app, 3);
        app.world_mut()
            .write_message(GameCommand::ChooseLot(COLOMBIA));
        frames(&mut app, 30);
        let screen = Rect::new(0.0, 0.0, w as f32, h as f32);
        for round in 0..6 {
            let action = match app.world().resource::<RoastCycle>().phase {
                RoastPhase::Roast => CycleAction::Drop,
                _ => CycleAction::Next,
            };
            // (The pile may still be settling at first.)
            if round > 0 {
                for _ in 0..600 {
                    if !app.world().resource::<BeanSettling>().0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    app.update();
                }
                app.world_mut().write_message(action);
                app.world_mut().write_message(SettingsRequest::Pause(true));
                frames(&mut app, 20);
            }
            let phase = app.world().resource::<RoastCycle>().phase;
            let what = &format!("{phase:?} at {w}x{h}");
            let (strip, tabs) = strip_and_tabs(&mut app);
            let hud = super::hud::panel_rect(Vec2::new(w as f32, h as f32));
            let mut parts = vec![
                ("strip", strip),
                ("tabs", tabs),
                ("bar", control_bar(&mut app)),
                ("fps", fps_rect(&mut app)),
                ("speed controls", only::<SpeedPanel>(&mut app)),
                ("graph", hud),
            ];
            let left = left_panels(&mut app);
            let waits = left.iter().filter(|(n, _)| *n == "wait panel").count();
            assert_eq!(
                waits == 1,
                crate::roaster::pace::is_wait(phase),
                "{what}: {left:?}"
            );
            parts.extend(left);
            for (i, (name, r)) in parts.iter().enumerate() {
                assert!(
                    r.width() > 20.0 && screen.contains(r.min) && screen.contains(r.max),
                    "{what}: {name} {r:?}"
                );
                apart(what, size, (name, *r), &parts[i + 1..]);
            }
            // What is written on them is inside them.
            for root in [
                app.world_mut()
                    .query_filtered::<Entity, With<SpeedPanel>>()
                    .single(app.world())
                    .unwrap(),
                app.world_mut()
                    .query_filtered::<Entity, With<WaitPanel>>()
                    .single(app.world())
                    .unwrap(),
            ] {
                let r = rect_of(&mut app, root);
                if r.width() > 1.0 {
                    texts_fit(&mut app, root, r, what);
                }
            }
            let buttons: Vec<Entity> = app
                .world_mut()
                .query_filtered::<Entity, With<SpeedButton>>()
                .iter(app.world())
                .collect();
            assert_eq!(buttons.len(), 5);
            let drop = app
                .world_mut()
                .query::<(Entity, &BarAction)>()
                .iter(app.world())
                .find(|(_, a)| **a == BarAction::Drop)
                .unwrap()
                .0;
            let drop = rect_of(&mut app, drop);
            assert!(drop.width() > 40.0 && screen.contains(drop.max), "{drop:?}");
        }
    }
}

/// A wait watched from the Room: the panel covers no sign and not the day summary.
#[test]
fn the_wait_panel_fits_in_the_room() {
    use crate::roaster::{CycleAction, RoastPhase, SettingsRequest};
    for size in [(1280, 720), (1920, 1080)] {
        let mut app = app_at(size.0, size.1);
        app.world_mut().write_message(GameCommand::Play);
        frames(&mut app, 3);
        app.world_mut()
            .write_message(GameCommand::ChooseLot(COLOMBIA));
        frames(&mut app, 30);
        for _ in 0..600 {
            if !app.world().resource::<BeanSettling>().0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        app.world_mut().write_message(CycleAction::Next);
        app.world_mut().write_message(SettingsRequest::Pause(true));
        go(&mut app, Station::Room);
        frames(&mut app, 30);
        let phase = app.world().resource::<RoastCycle>().phase;
        assert_eq!(phase, RoastPhase::Preheat);
        assert!(
            left_panels(&mut app)
                .iter()
                .any(|(n, _)| *n == "wait panel")
        );
        room_fits(&mut app, size, "a wait");
    }
}
