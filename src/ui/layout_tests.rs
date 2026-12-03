//! The top of the screen as Bevy really lays it out (the headless app, renderer off):
//! the progress strip, the station tabs under it, and the panels and hint around them.

use super::bench::BenchRoot;
use super::controlbar::BarAction;
use super::cupping::{CupPanelRoot, scenarios};
use super::game_panel::{HintBox, PanelRoot};
use super::progress::{IdleText, StripPanel, idle_message};
use super::stations::StationTab;
use crate::game::bench::tests::at_the_bench;
use crate::game::bench::{BenchDesk, BenchStep};
use crate::game::{COLOMBIA, CupAction, GameCommand, GameState, Stage};
use crate::roaster::{
    CameraMode, HeadlessTarget, Station, StationAccess, StationRequest, framing, smoke_app,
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
    let pose = framing(station);
    let camera = Transform::from_translation(pose.eye()).looking_at(pose.focus, Vec3::Y);
    let local = camera.compute_affine().inverse().transform_point3(p);
    let half = (pose.fov / 2.0).tan() * -local.z;
    Vec2::new(
        view.x / 2.0 + local.x / half * view.y / 2.0,
        view.y / 2.0 - local.y / half * view.y / 2.0,
    )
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

/// The cupping panel, before and after the reveal of every kind of roast, stays on the
/// screen and clear of the strip, tabs, hint, control bar, the other panel and the cups.
#[test]
fn the_cupping_panel_fits_every_roast() {
    for size @ (w, h) in [(1280, 720), (1920, 1080)] {
        let view = Vec2::new(w as f32, h as f32);
        let mut app = app_at(w, h);
        for scenario in scenarios() {
            app.world_mut().insert_resource(scenario.poured());
            app.world_mut()
                .write_message(StationRequest(CameraMode::Station(Station::Cupping)));
            for _ in 0..30 {
                app.update();
            }
            // A closed station asked for: its hint is up too.
            app.world_mut()
                .write_message(StationRequest(CameraMode::Station(Station::Bench)));
            for revealed in [false, true] {
                if revealed {
                    app.world_mut()
                        .write_message(StationRequest(CameraMode::Station(Station::Cupping)));
                    for _ in 0..30 {
                        app.update();
                    }
                    app.world_mut().write_message(CupAction::Confirm);
                    app.world_mut().write_message(CupAction::Confirm);
                    for _ in 0..5 {
                        app.update();
                    }
                    assert_eq!(app.world().resource::<GameState>().stage(), Stage::Result);
                } else {
                    for _ in 0..30 {
                        app.update();
                    }
                }
                let what = format!("{} revealed={revealed}", scenario.name);
                let panel = panel_in::<CupPanelRoot>(&mut app);
                let (strip, tabs) = strip_and_tabs(&mut app);
                let bar = control_bar(&mut app);
                assert!(panel.height() > 100.0, "{what}: shown");
                assert!(
                    panel.min.x >= 0.0 && panel.max.x <= view.x && panel.max.y <= view.y,
                    "{what} at {size:?}: off screen {panel:?}"
                );
                let hint = only::<HintBox>(&mut app);
                let mut others = vec![("strip", strip), ("tabs", tabs), ("control bar", bar)];
                if hint.height() > 0.0 {
                    others.push(("hint", hint));
                }
                if revealed {
                    // The result card moves to the left.
                    let result = panel_in::<PanelRoot>(&mut app);
                    assert!(result.max.x < view.x / 2.0, "{result:?}");
                    apart(&what, size, ("result card", result), &others[..3]);
                    others.push(("result card", result));
                }
                apart(&what, size, ("cupping panel", panel), &others);
                for cup in 0..6 {
                    for dy in [0.0, 0.056] {
                        let p = on_screen(Station::Cupping, cup_at(cup) + Vec3::Y * dy, view);
                        assert!(
                            !panel.contains(p),
                            "{what}: cup {cup} at {p} under {panel:?}"
                        );
                    }
                }
            }
            app.world_mut().write_message(GameCommand::Quit);
            for _ in 0..30 {
                app.update();
            }
        }
    }
}
