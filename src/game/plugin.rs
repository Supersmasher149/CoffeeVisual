//! The ECS wiring of the game flow: [`GameState`] is fed [`GameCommand`]s and watches
//! the roast cycle; its [`Effect`]s set the lot, reset the cycle, close stations
//! ([`StationAccess`]), gate Start ([`CycleGate`]) and move the camera.
//!
//! Until a [`GameCommand::Play`] arrives nothing here touches anything: the demo, the
//! bench, record and shots runs behave as before. Play is a button of its own (not the
//! first [`StationRequest`]), so looking around the stations in the demo never closes
//! one or resets a running roast by surprise.

use super::bench::BenchDesk;
use super::day::DayLog;
use super::state::{Effect, GameCommand, GameState};
use crate::roaster::{
    CameraMode, CameraRig, CurrentLot, CycleAction, CycleDrive, CycleGate, QuickWaits, RoastCycle,
    RoasterCommand, Station, StationAccess, StationRequest,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameState>()
            .init_resource::<BenchDesk>()
            .init_resource::<DayLog>()
            .add_message::<GameCommand>()
            .add_systems(
                Update,
                (
                    take_commands.before(CycleDrive),
                    watch_cycle.after(CycleDrive),
                    run_bench.after(take_commands).after(watch_cycle),
                ),
            );
        super::tour::add(app);
    }
}

/// Everything an [`Effect`] reaches into.
#[derive(SystemParam)]
struct World<'w> {
    lot: ResMut<'w, CurrentLot>,
    gate: ResMut<'w, CycleGate>,
    quick: ResMut<'w, QuickWaits>,
    access: ResMut<'w, StationAccess>,
    day: ResMut<'w, DayLog>,
    cycle_out: MessageWriter<'w, CycleAction>,
    camera_out: MessageWriter<'w, StationRequest>,
}

impl World<'_> {
    /// Closes and opens stations and Start to match the game, then moves the camera:
    /// in that order, so the request is never refused by the old gates.
    fn carry_out(&mut self, game: &GameState, effect: Effect) {
        if let Some(entry) = effect.log {
            self.day.add(entry);
        }
        if let Some(lot) = effect.lot {
            self.lot.set_if_neq(CurrentLot(lot));
        }
        if effect.reset_cycle {
            self.cycle_out.write(CycleAction::Reset);
        }
        self.gate.set_if_neq(CycleGate {
            start: game.may_start(),
            reset: game.may_reset(),
        });
        self.quick.set_if_neq(QuickWaits(game.playing()));
        self.access.set_if_neq(access(game));
        if let Some(mode) = effect.go {
            self.camera_out.write(StationRequest(mode));
        }
    }
}

/// The open stations at this point of the game.
pub fn access(game: &GameState) -> StationAccess {
    StationAccess {
        open: Station::ALL.map(|s| game.closed(s).is_none()),
    }
}

fn take_commands(
    mut commands: MessageReader<GameCommand>,
    mut game: ResMut<GameState>,
    mut world: World,
) {
    for cmd in commands.read() {
        // A refused command changes nothing (and must not mark the state changed).
        if game.check(*cmd).is_err() {
            continue;
        }
        if let Ok(effect) = game.apply(*cmd) {
            world.carry_out(&game, effect);
        }
    }
}

/// The Bench's count-up and bag filling, in real time (they are not part of the
/// roast, so game speed and pause leave them alone).
fn run_bench(time: Res<Time<Real>>, game: Res<GameState>, mut desk: ResMut<BenchDesk>) {
    let mut next = *desk;
    next.advance(&game, time.delta_secs().min(0.1));
    desk.set_if_neq(next);
}

fn watch_cycle(
    cycle: Res<RoastCycle>,
    rig: Option<Res<CameraRig>>,
    mut machine: MessageReader<RoasterCommand>,
    mut game: ResMut<GameState>,
    mut world: World,
) {
    let stopped = machine.read().any(|c| *c == RoasterCommand::EmergencyStop);
    if !game.playing() {
        return;
    }
    // First what the cycle did: its own abort also sends an emergency stop, which by
    // then finds nothing running.
    if let Some(mut effect) = game.bypass_change_detection().observe(&cycle) {
        game.set_changed();
        // The flow carries the camera along, but never out of a Photo mode the player
        // chose.
        if rig.is_some_and(|r| r.shown() == CameraMode::Photo) {
            effect.go = None;
        }
        world.carry_out(&game, effect);
    }
    if stopped && game.bypass_change_detection().emergency_stop() {
        world.cycle_out.write(CycleAction::Abort);
    }
}
