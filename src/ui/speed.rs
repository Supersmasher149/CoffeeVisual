//! The speed controls: Pause, 1x, 3x, 6x and 12x as buttons above the roast graph, the
//! current one lit, with the keys that do the same (`.`, `[`, `]`). They show at the
//! Roast station, and wherever the graph does. Every button sends the
//! [`SettingsRequest`] its key sends.

use super::hud::{self, RoastHud};
use super::style::*;
use super::{UiOverlay, UiPointer};
use crate::roaster::{
    CameraMode, CameraRig, GAME_SPEEDS, Settings, SettingsRequest, Station, speed_label,
};
use bevy::prelude::*;

#[derive(Component)]
pub struct SpeedPanel;

/// One of the buttons.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum SpeedButton {
    Pause,
    Speed(f32),
}

impl SpeedButton {
    /// Left to right.
    pub fn all() -> Vec<Self> {
        std::iter::once(Self::Pause)
            .chain(GAME_SPEEDS.map(Self::Speed))
            .collect()
    }

    /// What a press sends.
    pub fn request(self, settings: &Settings) -> SettingsRequest {
        match self {
            Self::Pause => SettingsRequest::Pause(!settings.paused),
            Self::Speed(v) => SettingsRequest::Speed(v),
        }
    }

    /// Exactly one is lit: Pause while time stands, otherwise the speed it runs at.
    pub fn state(self, settings: &Settings) -> ButtonState {
        ButtonState {
            lit: match self {
                Self::Pause => settings.paused,
                Self::Speed(v) => !settings.paused && settings.speed == v,
            },
            enabled: settings.can_change_speed(),
        }
    }
}

/// Whether the controls show with the camera here.
pub fn visible(hud: &RoastHud, rig: &CameraRig) -> bool {
    rig.enabled
        && !rig.flying()
        && (rig.mode == CameraMode::Station(Station::Roast) || hud.visible(rig.mode, false))
}

pub struct SpeedPlugin;

impl Plugin for SpeedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn.after(super::spawn_root))
            .add_systems(Update, (show_hide, light, click).chain());
    }
}

fn spawn(mut commands: Commands, font: Res<UiFont>) {
    let font = &*font;
    let root = commands
        .spawn((
            SpeedPanel,
            Name::new("SpeedControls"),
            panel(Node {
                position_type: PositionType::Absolute,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                display: Display::None,
                ..default()
            }),
        ))
        .insert(BackgroundColor(PANEL_BG.with_alpha(0.985)))
        .id();
    commands
        .entity(root)
        .entry::<Node>()
        .and_modify(|mut n| n.padding = UiRect::axes(Val::Px(8.0), Val::Px(4.0)));
    for b in SpeedButton::all() {
        match b {
            SpeedButton::Pause => {
                commands.spawn((b, chip_button(font, "Pause", "."), ChildOf(root)));
                commands.spawn((key_chip(font, "["), ChildOf(root)));
            }
            SpeedButton::Speed(v) => {
                let id = commands
                    .spawn((b, toggle_button(font, &speed_label(v)), ChildOf(root)))
                    .id();
                commands
                    .entity(id)
                    .entry::<Node>()
                    .and_modify(|mut n| n.min_width = Val::Px(42.0));
            }
        }
    }
    commands.spawn((key_chip(font, "]"), ChildOf(root)));
}

fn show_hide(
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    mut panel: Query<&mut Node, With<SpeedPanel>>,
) {
    let display = if visible(&hud, &rig) {
        Display::Flex
    } else {
        Display::None
    };
    let view = computed
        .get(overlay.0)
        .ok()
        .map(|c| c.size() * c.inverse_scale_factor())
        .filter(|v| v.x > 1.0 && v.y > 1.0);
    for mut node in &mut panel {
        if node.display != display {
            node.display = display;
        }
        if let Some(view) = view {
            let r = hud::speed_rect(view);
            let want = [r.min.x, r.min.y, r.width(), r.height()].map(Val::Px);
            if [node.left, node.top, node.width, node.height] != want {
                [node.left, node.top, node.width, node.height] = want;
            }
        }
    }
}

fn light(settings: Res<Settings>, mut buttons: Query<(&SpeedButton, &mut ButtonState)>) {
    if !settings.is_changed() {
        return;
    }
    for (b, mut state) in &mut buttons {
        let want = b.state(&settings);
        if *state != want {
            *state = want;
        }
    }
}

fn click(
    buttons: Query<(&SpeedButton, &ButtonState, &Interaction), Changed<Interaction>>,
    settings: Res<Settings>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<SettingsRequest>,
) {
    for (b, state, interaction) in &buttons {
        if *interaction == Interaction::Pressed && state.enabled {
            ui.press_on_ui = true;
            out.write(b.request(&settings));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::{Step, step_in};

    #[test]
    fn one_button_per_speed_and_exactly_one_lit() {
        let all = SpeedButton::all();
        assert_eq!(all.len(), 1 + GAME_SPEEDS.len());
        let mut s = Settings::new(300, false);
        for speed in GAME_SPEEDS {
            for paused in [false, true] {
                (s.speed, s.paused) = (speed, paused);
                let lit: Vec<_> = all.iter().filter(|b| b.state(&s).lit).collect();
                let want = if paused {
                    SpeedButton::Pause
                } else {
                    SpeedButton::Speed(speed)
                };
                assert_eq!(lit, [&want]);
            }
        }
        // A locked run's speed is fixed.
        let locked = Settings::new(300, true);
        assert!(all.iter().all(|b| !b.state(&locked).enabled));
    }

    /// `]` from a speed and the button of the next one send the same request, and so for
    /// `[` and `.`.
    #[test]
    fn the_buttons_send_what_the_keys_send() {
        let mut s = Settings::new(300, false);
        for pair in GAME_SPEEDS.windows(2) {
            s.speed = pair[0];
            assert_eq!(
                SpeedButton::Speed(pair[1]).request(&s),
                SettingsRequest::Speed(step_in(&GAME_SPEEDS, s.speed, Step::Up))
            );
            s.speed = pair[1];
            assert_eq!(
                SpeedButton::Speed(pair[0]).request(&s),
                SettingsRequest::Speed(step_in(&GAME_SPEEDS, s.speed, Step::Down))
            );
        }
        assert_eq!(SpeedButton::Pause.request(&s), SettingsRequest::Pause(true));
        s.paused = true;
        assert_eq!(
            SpeedButton::Pause.request(&s),
            SettingsRequest::Pause(false)
        );
    }
}
