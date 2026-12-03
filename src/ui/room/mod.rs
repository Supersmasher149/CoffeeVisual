//! The Room station (slice task 12 of `docs/game-design.md` 6.1): the day summary on the
//! right, and the room's objects and their signs, which light under the pointer and fly
//! to their station on a click. Only while playing: the demo's Room view is as it was.
//!
//! No rules here: the log and End day are `game/day.rs`, clicks and the way back are
//! `game/room.rs`, and a closed station is refused by [`StationAccess`] as for its tab.
//! Everything the player does is a [`RoomInput`], which the headless tour sends too.
//!
//! - `model.rs`: what the panel says, as plain data.
//! - `panel.rs`: the panel and the signs.
//! - `scenery/places.rs`: the boxes over the objects and what lights them.

mod model;
mod panel;

#[cfg(test)]
pub use panel::{DayPanel, RoomButton, RoomSign};

use super::help::HelpOpen;
use super::settings::SettingsOpen;
use super::{UiPointer, UiSlots};
use crate::game::room::click;
use crate::game::{DayLog, EndDay, GameState, RoomInput, RoomVisit};
use crate::roaster::{CameraMode, CameraRig, Station, StationRequest};
use crate::scenery::places::{Places, RoomPlace};
use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;

/// End day. (`Enter` is the roast's and the result card's, at the Room too.)
pub const END_DAY_KEY: KeyCode = KeyCode::KeyE;

/// More mouse travel than this (pixels) makes a press a drag, not a click.
const CLICK_TRAVEL: f32 = 6.0;

const AT_ROOM: CameraMode = CameraMode::Station(Station::Room);

/// Whether the day summary has the right of the screen, so other panels take the left.
pub(super) fn has_the_right(game: &GameState, shown: CameraMode) -> bool {
    game.playing() && shown == AT_ROOM
}

/// Playing, and the camera has come to rest at the Room.
fn landed(game: &GameState, rig: &CameraRig) -> bool {
    game.playing() && rig.enabled && !rig.flying() && rig.mode == AT_ROOM
}

/// The pointer in the Room view. Set before the camera reacts to this frame's input, so
/// the key or click that lands a fly-over does nothing else.
#[derive(Resource, Default, Debug)]
pub struct RoomPointer {
    /// Landed at the Room with no pop-up open.
    pub ready: bool,
    /// The object under the pointer, with no panel in the way.
    pub over: Option<Station>,
    /// A press that began on an object, and how far the mouse has moved since.
    armed: Option<(Station, f32)>,
}

/// The place under the pointer, object or sign.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomHover(pub Option<Station>);

/// The system that sets [`RoomPointer`] each frame.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomTrack;

pub struct RoomPlugin;

impl Plugin for RoomPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RoomPointer>()
            .init_resource::<RoomHover>()
            .init_resource::<RoomVisit>()
            .init_resource::<EndDay>()
            .add_message::<RoomInput>()
            .add_systems(
                PreUpdate,
                track
                    .in_set(RoomTrack)
                    .after(PickingSystems::Hover)
                    .after(InputSystems),
            )
            .add_systems(Update, (visit, input, act, show_places).chain());
        panel::add(app);
    }
}

#[allow(clippy::too_many_arguments)]
fn track(
    game: Res<GameState>,
    rig: Res<CameraRig>,
    help: Res<HelpOpen>,
    settings: Res<SettingsOpen>,
    hover: Option<Res<HoverMap>>,
    nodes: Query<(), With<Node>>,
    places: Query<&RoomPlace>,
    mut pointer: ResMut<RoomPointer>,
) {
    pointer.ready = landed(&game, &rig) && !help.0 && !settings.0;
    let hits = || hover.iter().flat_map(|h| h.values()).flat_map(|m| m.keys());
    pointer.over = if !pointer.ready || hits().any(|e| nodes.contains(*e)) {
        None
    } else {
        hits().find_map(|&e| places.get(e).ok().map(|p| p.0))
    };
}

fn visit(rig: Res<CameraRig>, mut visit: ResMut<RoomVisit>) {
    let mut next = *visit;
    next.follow(rig.shown());
    visit.set_if_neq(next);
}

/// Pointer, signs and the End day key become [`RoomInput`]s. Hover is sent only on a
/// change, so scripted input (the tour) stands while there is no pointer.
#[allow(clippy::too_many_arguments)]
fn input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    signs: Query<(&panel::RoomSign, &Interaction)>,
    mut pointer: ResMut<RoomPointer>,
    mut over: Local<Option<Station>>,
    mut out: MessageWriter<RoomInput>,
) {
    let sign = signs
        .iter()
        .find(|(_, i)| **i != Interaction::None)
        .map(|(s, _)| s.0)
        .filter(|_| pointer.ready);
    let now = sign.or(pointer.over);
    if *over != now {
        *over = now;
        out.write(RoomInput::Hover(now));
    }
    // A press and release on the same object without dragging.
    if mouse.just_pressed(MouseButton::Left) {
        pointer.armed = pointer.over.filter(|_| pointer.ready).map(|s| (s, 0.0));
    }
    let moved = motion.map_or(0.0, |m| m.delta.length());
    if let Some((_, travel)) = &mut pointer.armed {
        *travel += moved;
    }
    if mouse.just_released(MouseButton::Left)
        && let Some((place, travel)) = pointer.armed.take()
        && travel <= CLICK_TRAVEL
        && pointer.ready
        && pointer.over == Some(place)
    {
        out.write(RoomInput::Go(place));
    }
    if pointer.ready && keys.just_pressed(END_DAY_KEY) {
        out.write(RoomInput::EndDay);
    }
}

#[allow(clippy::too_many_arguments)]
fn act(
    time: Res<Time<Real>>,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    pointer: Res<RoomPointer>,
    visit: Res<RoomVisit>,
    mut inputs: MessageReader<RoomInput>,
    mut hover: ResMut<RoomHover>,
    mut log: ResMut<DayLog>,
    mut end: ResMut<EndDay>,
    mut camera: MessageWriter<StationRequest>,
) {
    let here = landed(&game, &rig);
    let mut asked = *end;
    asked.follow(&log, &game, pointer.ready, time.delta_secs().min(0.1));
    for i in inputs.read() {
        match *i {
            RoomInput::Hover(place) => {
                hover.set_if_neq(RoomHover(place));
            }
            _ if !here => {}
            // A closed station is asked for too: it is refused, and its hint says why.
            RoomInput::Go(place) => {
                let mode = click(&game, place).unwrap_or(CameraMode::Station(place));
                camera.write(StationRequest(mode));
            }
            RoomInput::Back => {
                camera.write(StationRequest(visit.back(&game)));
            }
            RoomInput::EndDay => {
                let mut next = log.clone();
                asked.press(&mut next, &game);
                log.set_if_neq(next);
            }
        }
    }
    end.set_if_neq(asked);
    if !here {
        hover.set_if_neq(RoomHover(None));
    }
}

/// The objects take the pointer only in the settled Room view, and the hovered one is lit.
fn show_places(
    game: Res<GameState>,
    rig: Res<CameraRig>,
    hover: Res<RoomHover>,
    mut places: ResMut<Places>,
) {
    let shown = landed(&game, &rig);
    places.set_if_neq(Places {
        shown,
        lit: hover
            .0
            .filter(|_| shown)
            .map(|s| (s, click(&game, s).is_ok())),
    });
}
