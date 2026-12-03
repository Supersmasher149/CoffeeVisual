//! On-screen FPS counter (bottom-right, toggled with F3), in the shared UI style.

use crate::ui::style::*;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

/// How often the text is refreshed, in seconds.
const REFRESH_SECS: f32 = 0.25;

pub struct FpsPlugin;

impl Plugin for FpsPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        }
        app.insert_resource(RefreshTimer(Timer::from_seconds(
            REFRESH_SECS,
            TimerMode::Repeating,
        )))
        .init_resource::<ShowFps>()
        .add_systems(Startup, spawn_fps)
        .add_systems(Update, (toggle_fps, show_fps, update_fps).chain());
    }
}

/// Whether the counter is showing (on by default). `F3` and the settings pop-up flip it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowFps(pub bool);

impl Default for ShowFps {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Resource)]
struct RefreshTimer(Timer);

#[derive(Component)]
pub(crate) struct FpsRoot;

#[derive(Component)]
struct FpsText;

/// Green at 60 fps or more, yellow from 30 up to 60, red below 30.
pub fn fps_color(fps: f64) -> Color {
    if fps >= 60.0 {
        Color::srgb(0.4, 1.0, 0.5)
    } else if fps >= 30.0 {
        Color::srgb(1.0, 0.9, 0.3)
    } else {
        Color::srgb(1.0, 0.35, 0.3)
    }
}

fn spawn_fps(mut commands: Commands, font: Res<UiFont>) {
    commands.spawn((
        FpsRoot,
        panel(Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(MARGIN),
            right: Val::Px(MARGIN),
            padding: UiRect::axes(Val::Px(PAD), Val::Px(6.0)),
            ..default()
        }),
        Pickable::IGNORE,
        children![(FpsText, text(&font, FONT_BODY, TEXT, "FPS --"))],
    ));
}

fn toggle_fps(keys: Res<ButtonInput<KeyCode>>, mut show: ResMut<ShowFps>) {
    if keys.just_pressed(KeyCode::F3) {
        show.0 = !show.0;
    }
}

fn show_fps(show: Res<ShowFps>, mut root: Query<&mut Node, With<FpsRoot>>) {
    if !show.is_changed() {
        return;
    }
    for mut node in &mut root {
        node.display = if show.0 { Display::Flex } else { Display::None };
    }
}

fn update_fps(
    time: Res<Time>,
    mut timer: ResMut<RefreshTimer>,
    diagnostics: Res<DiagnosticsStore>,
    mut text: Query<(&mut Text, &mut TextColor), With<FpsText>>,
) {
    if !timer.0.tick(time.delta()).just_finished() {
        return;
    }
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed());
    let ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed());
    let (Some(fps), Some(ms)) = (fps, ms) else {
        return;
    };
    for (mut t, mut c) in &mut text {
        t.0 = format!("FPS {fps:5.1}\n{ms:5.2} ms");
        c.0 = fps_color(fps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f3_and_the_resource_show_and_hide_the_counter() {
        let mut app = App::new();
        app.init_resource::<ShowFps>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (toggle_fps, show_fps).chain());
        let root = app.world_mut().spawn((FpsRoot, Node::default())).id();
        app.update();
        let display = |app: &App| app.world().get::<Node>(root).unwrap().display;
        assert_eq!(display(&app), Display::Flex, "on by default");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F3);
        app.update();
        assert!(!app.world().resource::<ShowFps>().0);
        assert_eq!(display(&app), Display::None);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut().resource_mut::<ShowFps>().0 = true;
        app.update();
        assert_eq!(display(&app), Display::Flex);
    }

    #[test]
    fn colour_thresholds() {
        let green = fps_color(60.0);
        assert_eq!(fps_color(144.0), green);
        let yellow = fps_color(59.9);
        assert_eq!(fps_color(30.0), yellow);
        let red = fps_color(29.9);
        assert_eq!(fps_color(0.0), red);
        assert!(green != yellow && yellow != red && green != red);
    }
}
