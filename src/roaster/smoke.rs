//! Smoke tests: build the real app the way `main` does in headless mode and run it.
//!
//! The logic-level tests (`cargo test`, run in CI) use the real `DefaultPlugins` with
//! the renderer switched off (`WgpuSettings::backends = None`), so they need no GPU and
//! no display: every plugin, startup system and per-frame system runs; only the
//! drawing does not. The full-GPU variant is `#[ignore]`d. Run it locally with
//! `cargo test smoke_with_gpu -- --ignored` (it renders into the off-screen image).

use super::controls::{Agitator, ConsoleButton, Drum, HopperGate, RoasterControls};
use super::cycle::{Bean, CycleAction, RoastCycle};
use super::demo::{HeadlessTarget, OrbitCamera};
use super::knobs::{Dial, KnobPointer, track_knobs};
use super::settings::{Settings, SettingsRequest};
use super::shared::RoastPhase;
use crate::ui::{UiOverlay, UiSlots};
use bevy::camera::RenderTarget;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::WgpuSettings;
use bevy::time::TimeUpdateStrategy;
use std::time::Duration;

/// Fixed virtual time per frame; the physics caps one frame at 100 ms anyway.
const FRAME: Duration = Duration::from_millis(100);

/// The headless app of `main`. `gpu` false turns the renderer off.
pub(crate) fn app(gpu: bool) -> App {
    let mut plugins = crate::headless_plugins()
        .disable::<bevy::log::LogPlugin>()
        .disable::<bevy::audio::AudioPlugin>()
        .disable::<bevy::gilrs::GilrsPlugin>();
    if !gpu {
        plugins = plugins
            .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>()
            .set(RenderPlugin {
                render_creation: WgpuSettings {
                    backends: None,
                    ..default()
                }
                .into(),
                ..default()
            });
    }
    let mut app = App::new();
    app.add_plugins(plugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    crate::add_game(&mut app, true);
    app.finish();
    app.cleanup();
    app
}

fn count<C: Component>(app: &mut App) -> usize {
    app.world_mut().query::<&C>().iter(app.world()).count()
}

fn named(app: &mut App, name: &str) -> bool {
    app.world_mut()
        .query::<&Name>()
        .iter(app.world())
        .any(|n| n.as_str() == name)
}

fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

/// The key entities every run must have.
fn assert_scene(app: &mut App) {
    for name in [
        "Drum",
        "Agitator",
        "HopperGate",
        "DischargeGate",
        "Trier",
        "Cyclone",
        "OrbitCamera",
    ] {
        assert!(named(app, name), "missing {name}");
    }
    assert_eq!(count::<Drum>(app), 1);
    assert_eq!(count::<Agitator>(app), 1);
    assert_eq!(count::<HopperGate>(app), 1);
    assert_eq!(count::<ConsoleButton>(app), 3);
    let beans = app.world().resource::<Settings>().bean_count;
    assert_eq!(count::<Bean>(app), beans);
    // UI roots.
    let slots = *app.world().resource::<UiSlots>();
    let overlay = app.world().resource::<UiOverlay>().0;
    for e in [
        slots.top_left,
        slots.top_centre,
        slots.top_right,
        slots.bottom_centre,
        overlay,
    ] {
        assert!(app.world().get_entity(e).is_ok(), "a UI root is gone");
    }
    // The camera renders into the off-screen image.
    let target = app.world().resource::<HeadlessTarget>().0.clone();
    let mut q = app
        .world_mut()
        .query_filtered::<&RenderTarget, With<OrbitCamera>>();
    let rt = q.single(app.world()).expect("one orbit camera");
    assert!(
        matches!(rt, RenderTarget::Image(i) if i.handle == target),
        "camera is not on the image target"
    );
}

fn positions(app: &mut App) -> Vec<Vec3> {
    app.world_mut()
        .query::<(&Bean, &Transform)>()
        .iter(app.world())
        .map(|(_, t)| t.translation)
        .collect()
}

fn phase(app: &App) -> RoastPhase {
    app.world().resource::<RoastCycle>().phase
}

#[test]
fn app_builds_and_runs() {
    let mut app = app(false);
    run(&mut app, 40);
    assert_scene(&mut app);
    assert_eq!(phase(&app), RoastPhase::Idle);
}

/// The room is built under one root, and the pop-up's request removes and restores it.
#[test]
fn scenery_room_toggles() {
    use crate::scenery::{Scenery, SceneryRequest, SceneryRoot};
    let mut app = app(false);
    app.world_mut().insert_resource(Scenery(true));
    run(&mut app, 5);
    let roots = |app: &mut App| {
        app.world_mut()
            .query_filtered::<Entity, With<SceneryRoot>>()
            .iter(app.world())
            .count()
    };
    assert_eq!(roots(&mut app), 1, "room spawned");
    app.world_mut().write_message(SceneryRequest(false));
    run(&mut app, 3);
    assert_eq!(roots(&mut app), 0, "room removed");
    app.world_mut().write_message(SceneryRequest(true));
    run(&mut app, 3);
    assert_eq!(roots(&mut app), 1, "room restored");
}

/// Idle → Preheat → Charge → Roast → Drop → Cool → Done → Idle at 48x, with the
/// beans back on their starting pile at the end.
#[test]
fn full_roast_cycle() {
    let mut app = app(false);
    run(&mut app, 40);
    // Beans settle on a background task; wait for it so the cycle accepts input.
    for _ in 0..2000 {
        if !app.world().resource::<super::settings::BeanSettling>().0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        app.update();
    }
    assert!(!app.world().resource::<super::settings::BeanSettling>().0);
    app.world_mut().write_message(SettingsRequest::Speed(48.0));
    run(&mut app, 2);
    let start = positions(&mut app);

    app.world_mut().write_message(CycleAction::Next);
    let mut seen = vec![phase(&app)];
    for _ in 0..1000 {
        app.update();
        let p = phase(&app);
        if seen.last() != Some(&p) {
            seen.push(p);
        }
        if p == RoastPhase::Done {
            break;
        }
    }
    use RoastPhase::*;
    assert_eq!(seen, [Idle, Preheat, Charge, Roast, Drop, Cool, Done]);
    assert_scene(&mut app);

    // Enter after Done resets.
    app.world_mut().write_message(CycleAction::Next);
    run(&mut app, 5);
    assert_eq!(phase(&app), Idle);
    run(&mut app, 40);
    let end = positions(&mut app);
    assert_eq!(start.len(), end.len());
    let worst = start
        .iter()
        .zip(&end)
        .map(|(a, b)| a.distance(*b))
        .fold(0.0, f32::max);
    assert!(worst < 0.02, "a bean is {worst} m from its start");
}

/// The pointer angle of a console knob, as the value it shows.
fn knob_reading(app: &mut App, name: &str) -> f32 {
    let (_, tf) = app
        .world_mut()
        .query::<(&Name, &Transform)>()
        .iter(app.world())
        .find(|(n, _)| n.as_str() == name)
        .expect("knob");
    super::parts::knob_value(tf.rotation.to_euler(EulerRot::XYZ).2)
}

#[derive(Resource, Default)]
struct DragGas(f32);

/// Stands in for a mouse holding the gas knob and moving up by `DragGas` pixels.
fn drag_gas(
    drag: Res<DragGas>,
    mut knob: ResMut<KnobPointer>,
    mut motion: ResMut<AccumulatedMouseMotion>,
) {
    if drag.0 != 0.0 {
        knob.held = Some(Dial::Gas);
        motion.delta = Vec2::new(0.0, -drag.0);
    }
}

/// The knobs start on the controls, follow Auto roast through a roast, and turning one
/// by mouse switches Auto off as the arrow keys do.
#[test]
fn knobs_follow_auto_and_a_drag_takes_over() {
    let mut app = app(false);
    app.init_resource::<DragGas>()
        .add_systems(PreUpdate, drag_gas.after(track_knobs));
    run(&mut app, 40);
    assert!(knob_reading(&mut app, "GasKnob") < 0.01);
    assert!((knob_reading(&mut app, "AirKnob") - 50.0).abs() < 0.01);
    for _ in 0..2000 {
        if !app.world().resource::<super::settings::BeanSettling>().0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        app.update();
    }
    app.world_mut()
        .resource_mut::<RoastCycle>()
        .pin_roast(120.0);
    run(&mut app, 30);
    let gas = app.world().resource::<RoasterControls>().gas;
    assert!(app.world().resource::<Settings>().auto_roast && gas > 10.0);
    let shown = knob_reading(&mut app, "GasKnob");
    assert!(
        (shown - gas).abs() < 3.0,
        "knob shows {shown}, gas is {gas}"
    );
    // A one pixel a frame drag is still steering.
    app.world_mut().resource_mut::<DragGas>().0 = 1.0;
    run(&mut app, 20);
    app.world_mut().resource_mut::<DragGas>().0 = 0.0;
    assert!(!app.world().resource::<Settings>().auto_roast);
    let after = app.world().resource::<RoasterControls>().gas;
    assert!((after - gas - 10.0).abs() < 4.0, "gas {gas} -> {after}");
    run(&mut app, 20);
    let shown = knob_reading(&mut app, "GasKnob");
    assert!(
        (shown - after).abs() < 0.1,
        "knob shows {shown}, gas is {after}"
    );
}

/// Everything above, plus real rendering into the off-screen image. Needs a GPU, so
/// it is not run by default or in CI: `cargo test smoke_with_gpu -- --ignored`.
#[test]
#[ignore = "needs a GPU; run locally with `cargo test smoke_with_gpu -- --ignored`"]
fn smoke_with_gpu() {
    let mut app = app(true);
    run(&mut app, 40);
    assert_scene(&mut app);
}
