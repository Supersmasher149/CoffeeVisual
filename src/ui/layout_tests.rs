//! The top of the screen as Bevy really lays it out (the headless app, renderer off):
//! the progress strip, the station tabs under it, and the panels and hint around them.

use super::game_panel::{HintBox, PanelRoot};
use super::progress::{IdleText, StripPanel, idle_message};
use super::stations::StationTab;
use crate::game::{GameCommand, GameState};
use crate::roaster::{CameraMode, HeadlessTarget, Station, StationRequest, smoke_app};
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
                .write_message(GameCommand::ChooseLot(crate::game::COLOMBIA));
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
        let panel = only::<PanelRoot>(&mut app);
        let hint = only::<HintBox>(&mut app);
        assert!(panel.height() > 100.0 && hint.height() > 10.0, "shown");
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
