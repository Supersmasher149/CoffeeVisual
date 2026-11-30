use bevy::prelude::*;

mod bag;
mod bean;
mod fps;
mod roaster;
mod ui;
mod util;

fn main() {
    let mut app = App::new();
    if roaster::headless() {
        // No OS window and no winit: nothing can appear or take focus. The app loops
        // flat out; the camera renders into an image (see `roaster::demo`).
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    close_when_requested: false,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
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
    app.add_plugins(roaster::RoasterPlugin)
        .add_plugins(bag::BagPlugin)
        .add_plugins(ui::UiPlugin)
        .add_plugins(bean::BeanPlugin)
        .run();
}
