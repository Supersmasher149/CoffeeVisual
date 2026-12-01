use bevy::prelude::*;

mod bag;
mod bean;
mod fps;
#[allow(dead_code)] // not wired in until the cycle uses it (game-design slice task 3)
mod game;
mod roaster;
mod scenery;
mod ui;
mod util;

fn main() {
    let headless = roaster::headless();
    let mut app = App::new();
    if headless {
        // No OS window and no winit: nothing can appear or take focus. The app loops
        // flat out; the camera renders into an image (see `roaster::demo`).
        app.add_plugins(headless_plugins())
            .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
                std::time::Duration::ZERO,
            ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "CoffeeVisual".into(),
                ..default()
            }),
            ..default()
        }));
    }
    add_game(&mut app, headless);
    app.run();
}

/// `DefaultPlugins` without a window or winit (headless mode).
pub(crate) fn headless_plugins() -> bevy::app::PluginGroupBuilder {
    DefaultPlugins
        .set(WindowPlugin {
            primary_window: None,
            exit_condition: bevy::window::ExitCondition::DontExit,
            close_when_requested: false,
            ..default()
        })
        .disable::<bevy::winit::WinitPlugin>()
}

/// The game's own plugins and systems, shared by `main` and the smoke tests.
pub(crate) fn add_game(app: &mut App, headless: bool) {
    app.add_plugins(roaster::RoasterPlugin { headless })
        .add_plugins(bag::BagPlugin)
        .add_plugins(ui::UiPlugin)
        .add_plugins(bean::BeanPlugin)
        .add_plugins(scenery::ScenePlugin);
}
