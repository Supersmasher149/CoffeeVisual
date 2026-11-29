//! On-screen FPS counter (bottom-right, toggled with F3).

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
        .add_systems(Startup, spawn_fps)
        .add_systems(Update, (toggle_fps, update_fps));
    }
}

#[derive(Resource)]
struct RefreshTimer(Timer);

#[derive(Component)]
struct FpsRoot;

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

fn spawn_fps(mut commands: Commands) {
    commands.spawn((
        FpsRoot,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(8.0),
            right: Val::Px(8.0),
            padding: UiRect::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Pickable::IGNORE,
        children![(
            FpsText,
            Text::new("FPS --"),
            TextFont {
                font_size: 15.0,
                ..default()
            },
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        )],
    ));
}

fn toggle_fps(keys: Res<ButtonInput<KeyCode>>, mut root: Query<&mut Node, With<FpsRoot>>) {
    if keys.just_pressed(KeyCode::F3) {
        for mut node in &mut root {
            node.display = if node.display == Display::None {
                Display::Flex
            } else {
                Display::None
            };
        }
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
