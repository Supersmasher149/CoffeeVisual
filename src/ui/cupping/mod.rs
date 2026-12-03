//! The Cupping station (slice task 10 of `docs/game-design.md` 6.1): the panel on the
//! right at the tray, the cups on the tray itself and the keys that work them. It holds
//! no rules and scores nothing: `game/cupping.rs` decides what may be picked and
//! revealed, and every shown number comes from the batch's `CupResult` and
//! `QualityReport`.
//!
//! Cups, panel buttons and keys all send a [`CupAction`]; revealing turns into the
//! game's `Cupped` command.
//!
//! - `model.rs`: what the panel says, as plain data (unit-tested on real roasts).
//! - `tray.rs`: the cups in the 3D scene (hover, pick, coffee colour).
//! - `tour.rs`: `COFFEEVISUAL_CUP_SHOTS`, headless screenshots of four roasts.

mod model;
mod panel;
mod tour;
mod tray;

#[cfg(test)]
pub use panel::{CupButton, CupPanelRoot};
#[cfg(test)]
pub use tour::scenarios;

use crate::game::cupping::{cup_keys, holds_arrows};
use crate::game::{CupAction, GameCommand, GameState, Tasting};
use crate::roaster::{CameraRig, DialKeys};
use bevy::input::InputSystems;
use bevy::prelude::*;

pub struct CuppingPlugin;

impl Plugin for CuppingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tasting>()
            .add_message::<CupAction>()
            // Settled before the keyboard handler reads the arrows.
            .add_systems(PreUpdate, borrow_arrows.after(InputSystems))
            .add_systems(Update, (follow, keys, act).chain());
        panel::add(app);
        tray::add(app);
        tour::add(app);
    }
}

/// While the station has the arrows they do not turn the gas and airflow dials.
fn borrow_arrows(game: Option<Res<GameState>>, rig: Res<CameraRig>, mut dials: ResMut<DialKeys>) {
    let free = !game.is_some_and(|g| holds_arrows(&g, rig.shown()));
    dials.set_if_neq(DialKeys(free));
}

fn follow(game: Res<GameState>, mut tasting: ResMut<Tasting>) {
    let mut next = *tasting;
    next.follow(&game);
    tasting.set_if_neq(next);
}

/// Left / Right choose a cup, Enter picks and reveals; only at the tray.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    mut was_flying: Local<bool>,
    mut out: MessageWriter<CupAction>,
) {
    // The key that lands a fly-over does nothing else.
    let flying = std::mem::replace(&mut *was_flying, rig.flying()) || rig.flying();
    if !cup_keys(&game, rig.shown(), flying) {
        return;
    }
    for (key, action) in KEYS {
        if keys.just_pressed(key) {
            out.write(action);
        }
    }
}

/// The station's keys. The digits stay station keys.
pub const KEYS: [(KeyCode, CupAction); 4] = [
    (KeyCode::ArrowLeft, CupAction::Step(-1)),
    (KeyCode::ArrowRight, CupAction::Step(1)),
    (KeyCode::Enter, CupAction::Confirm),
    (KeyCode::NumpadEnter, CupAction::Confirm),
];

fn act(
    mut actions: MessageReader<CupAction>,
    game: Res<GameState>,
    mut tasting: ResMut<Tasting>,
    mut out: MessageWriter<GameCommand>,
) {
    for action in actions.read() {
        let mut next = *tasting;
        let command = next.apply(*action, &game);
        tasting.set_if_neq(next);
        if let Some(command) = command {
            out.write(command);
        }
    }
}
