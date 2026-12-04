//! The control screen: a help panel behind `H`, a roast progress strip, a clickable
//! control bar and the FPS counter, all built from one shared style.
//!
//! Layout (all absolute, pointer-transparent containers; only panels catch clicks):
//! - top left: the "H Help" hint ([`UiSlots::top_left`])
//! - top centre: the progress strip ([`UiSlots::top_centre`])
//! - under the progress strip: the station tabs (`stations.rs`)
//! - top right: the gear Settings button and its pop-up (`S`, `settings.rs`)
//! - right, under the progress strip: the speed controls (`speed.rs`) and, under them, the
//!   roast HUD (`M`, `hud/`)
//! - bottom centre: the control bar ([`UiSlots::bottom_centre`]), and above it, during a
//!   phase that can only be watched, the wait panel with Skip (`waiting.rs`)
//! - bottom right: the FPS counter (`F3`)
//! - the game's Play button, Roast stage panel and closed-station hint
//!   (`game_panel.rs`); the Bench stage's panel in the same place (`bench.rs`)
//! - right, under the progress strip, at Buy: the lot cards (`buy.rs`)
//! - right, at the Cupping station: the cupping panel and the cups on the tray
//!   (`cupping/`)
//! - after the cupping, the result card in the middle of the Cupping view, or a small
//!   card on the right elsewhere (`result/`)
//! - at the Room station while playing: the day summary on the right (the panels above
//!   move to the left there) and a sign over each object (`room/`)
//!
//! # Adding a panel or button (for example a settings pop-up)
//!
//! Use `UiPlugin`'s resources from a `Startup` system that runs
//! `.after(ui::spawn_root)`:
//! 1. Put a button in the reserved top-right slot:
//!    `commands.entity(slots.top_right).with_child((MySettings, style::chip_button(&font, "Settings", "S")))`.
//!    React with `Query<&Interaction, (With<MySettings>, Changed<Interaction>)>`
//!    (`Pressed` is a click); light it with its [`style::ButtonState`].
//! 2. Put the pop-up under [`UiOverlay`], full screen, like the help panel does: a
//!    backdrop `Node` (`GlobalZIndex(20)`, `display: None` while closed) whose `Click`
//!    observer closes it, and a [`style::panel`] child whose own `Click` observer calls
//!    `propagate(false)`. A backdrop and panel block picking and orbiting behind them
//!    automatically; set `UiPointer::press_on_ui = true` on the click that opens it.
//! 3. Build contents from [`style::text`], [`style::button`], [`style::key_chip`] and
//!    [`style::separator`]; colours and sizes are constants in [`style`].
//!
//! Keep text writes to when values change, never every frame.

mod bench;
#[cfg(test)]
pub use bench::{BenchButton, BenchInput, BenchTrack};
pub mod buy;
mod controlbar;
mod cupping;
mod game_panel;
mod help;
#[cfg(test)]
pub use buy::BuyButton;
#[cfg(test)]
pub use cupping::{CupButton, KEYS as CUP_KEYS};
#[cfg(test)]
pub use game_panel::GameButton;
mod hud;
mod progress;
mod result;
#[cfg(test)]
pub use result::ResultButton;
mod room;
#[cfg(test)]
pub use room::{DayPanel, END_DAY_KEY, RoomButton, RoomHover, RoomPointer, RoomSign, RoomTrack};
mod settings;
mod speed;
mod stations;
pub mod style;
mod waiting;
#[cfg(test)]
pub use speed::SpeedButton;
#[cfg(test)]
pub use waiting::SkipButton;

use crate::fps::FpsPlugin;
use bevy::input::mouse::MouseButton;
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;
use style::UiFont;

/// Where the pointer is relative to the UI, so the 3D scene ignores it there.
#[derive(Resource, Default, Debug)]
pub struct UiPointer {
    /// The pointer is over a panel or button now.
    pub over_ui: bool,
    /// The most recent left-button press landed on the UI. Orbit drags and part
    /// clicks check this so a click on a button never also orbits or picks.
    pub press_on_ui: bool,
}

/// Containers for the panels; add children to place your own.
#[derive(Resource, Clone, Copy)]
pub struct UiSlots {
    pub top_left: Entity,
    pub top_centre: Entity,
    /// The settings (gear) button.
    pub top_right: Entity,
    pub bottom_centre: Entity,
}

/// Full-screen root for pop-ups; give them a `GlobalZIndex` of 20 or more.
#[derive(Resource, Clone, Copy)]
pub struct UiOverlay(pub Entity);

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        let font = Font::try_from_bytes(style::FONT_BYTES.to_vec()).expect("valid font");
        let handle = app.world_mut().resource_mut::<Assets<Font>>().add(font);
        app.insert_resource(UiFont(handle))
            .init_resource::<UiPointer>()
            .add_plugins((
                FpsPlugin,
                help::HelpPlugin,
                progress::ProgressPlugin,
                controlbar::ControlBarPlugin,
                settings::SettingsPlugin,
                stations::StationTabsPlugin,
                game_panel::GamePanelPlugin,
                bench::BenchUiPlugin,
                hud::HudPlugin,
                buy::BuyPlugin,
                cupping::CuppingPlugin,
                result::ResultPlugin,
                room::RoomPlugin,
            ))
            .add_plugins((speed::SpeedPlugin, waiting::WaitingPlugin))
            .add_systems(Startup, spawn_root)
            .add_systems(PreUpdate, track_pointer.after(PickingSystems::Hover))
            .add_systems(Update, style::style_buttons);
        preview::build(app);
    }
}

/// An absolutely positioned, pointer-transparent container.
fn container(node: Node) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            ..node
        },
        Pickable::IGNORE,
    )
}

/// Spawns the slot containers. Other UI startup systems run `.after(spawn_root)`.
pub fn spawn_root(mut commands: Commands) {
    use style::MARGIN;
    let top_left = commands
        .spawn(container(Node {
            top: Val::Px(MARGIN),
            left: Val::Px(MARGIN),
            ..default()
        }))
        .id();
    let top_centre = commands
        .spawn(container(Node {
            top: Val::Px(MARGIN),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        }))
        .id();
    let top_right = commands
        .spawn(container(Node {
            top: Val::Px(MARGIN),
            right: Val::Px(MARGIN),
            column_gap: Val::Px(style::GAP),
            ..default()
        }))
        .id();
    let bottom_centre = commands
        .spawn(container(Node {
            bottom: Val::Px(MARGIN),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        }))
        .id();
    let overlay = commands
        .spawn(container(Node {
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        }))
        .id();
    commands.insert_resource(UiSlots {
        top_left,
        top_centre,
        top_right,
        bottom_centre,
    });
    commands.insert_resource(UiOverlay(overlay));
}

/// Tracks whether the pointer is over any pickable UI node (panels, buttons and the
/// help backdrop; pointer-transparent containers and text do not count).
fn track_pointer(
    hover: Res<HoverMap>,
    nodes: Query<(), With<Node>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut ui: ResMut<UiPointer>,
) {
    let over = hover
        .values()
        .any(|hits| hits.keys().any(|e| nodes.contains(*e)));
    if ui.over_ui != over {
        ui.over_ui = over;
    }
    if buttons.just_pressed(MouseButton::Left) && ui.press_on_ui != over {
        ui.press_on_ui = over;
    }
}

/// Environment switches for headless screenshots (see CLAUDE.md): start with the help
/// open, or pin the cycle to a state.
mod preview {
    use crate::roaster::{RoastCycle, RoastPhase};
    use bevy::prelude::*;

    /// `COFFEEVISUAL_UI_STATE=idle|preheat|charge|roast|drop|cool|done`: pins the
    /// cycle to that phase (roast sits just past first crack, the others mid-way).
    pub fn state(raw: &str) -> Option<(RoastPhase, f32)> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "idle" => (RoastPhase::Idle, 0.0),
            "preheat" => (RoastPhase::Preheat, 40.0),
            "charge" => (RoastPhase::Charge, 30.0),
            "roast" => (RoastPhase::Roast, 480.0),
            "drop" => (RoastPhase::Drop, 30.0),
            "cool" => (RoastPhase::Cool, 80.0),
            "done" => (RoastPhase::Done, 0.0),
            _ => return None,
        })
    }

    #[derive(Resource)]
    struct Pin(RoastPhase, f32);

    pub fn build(app: &mut App) {
        if let Some((phase, elapsed)) = std::env::var("COFFEEVISUAL_UI_STATE")
            .ok()
            .and_then(|v| state(&v))
        {
            app.insert_resource(Pin(phase, elapsed))
                .add_systems(PreUpdate, pin);
        }
    }

    fn pin(pin: Res<Pin>, mut cycle: ResMut<RoastCycle>) {
        // The roast phase runs the auto recipe up to the pinned second (once), so the
        // temperature, first crack and colour come from the model.
        if pin.0 == RoastPhase::Roast {
            cycle.pin_roast(pin.1);
        } else {
            cycle.phase = pin.0;
            cycle.elapsed = pin.1;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn states_parse() {
            assert_eq!(state("Roast").map(|s| s.0), Some(RoastPhase::Roast));
            assert_eq!(state(" idle ").map(|s| s.0), Some(RoastPhase::Idle));
            assert!(state("bogus").is_none());
            let (p, e) = state("roast").unwrap();
            let mut cycle = RoastCycle::default();
            assert_eq!(p, RoastPhase::Roast);
            cycle.pin_roast(e);
            assert!(cycle.first_crack(), "roast preview shows first crack");
        }
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;
