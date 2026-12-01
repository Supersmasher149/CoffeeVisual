//! Animated roast cycle: Idle → Preheat → Charge → Roast → Drop → Cool → Done.
//!
//! The cycle never moves roaster parts itself. It *sends* [`RoasterCommand`]s
//! and reads [`RoasterControls`]; the controls plugin animates the gates,
//! drum and agitator. This module adds the beans (one shared mesh, one palette
//! material, scripted kinematic paths when physics is off). The readout and
//! buttons live in `crate::ui`. Temperatures are for looks only.
//!
//! `Enter` starts the cycle, skips to the next phase, or resets after `Done`;
//! `Esc` aborts with an emergency stop. Both are [`CycleAction`] messages.
//!
//! - `phase`: the state machine, the heat model it steps, the bean temperature and the
//!   colour ramp.
//! - `script`: the scripted bean paths ([`script::Bean`], poses).
//! - `beans`: bean spawning, the shared material and the per-frame update.
//! - `respawn`: applying the settings pop-up's requests.
//! - `modes`: the bench and record plans.
//!
//! Nothing here imports `physics`: what both need lives in `super::shared`.

mod beans;
mod modes;
mod phase;
mod respawn;
mod script;

pub(crate) use beans::{BEAN_DEMO_SCALE, animate_beans, spawn_beans};
#[cfg(test)]
pub use phase::desired_controls;
pub use phase::{RoastCycle, RoastEnd, format_clock};
pub(crate) use respawn::{RespawnBeans, apply_settings};
pub(crate) use script::Bean;

use super::controls::{RoasterCommand, RoasterControls, apply_commands, drive_rotors};
use super::settings::{BeanSettling, GAME_SPEEDS, Settings, SettingsRequest, Step, step_in};
use super::shared::{RoastPhase, bean_count};
use crate::game::{COLOMBIA, Lot};
use bevy::prelude::*;

/// The lot in the roaster. Colombia until the buy station exists; the later game state
/// sets it. The cycle copies it into the drum before the roast starts.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct CurrentLot(pub Lot);

impl Default for CurrentLot {
    fn default() -> Self {
        Self(COLOMBIA)
    }
}

/// Pause / resume.
pub const PAUSE_KEY: KeyCode = KeyCode::Period;
/// Slower and faster game speed.
pub const SPEED_KEYS: (KeyCode, KeyCode) = (KeyCode::BracketLeft, KeyCode::BracketRight);

/// The dials count as touched when they differ from what the cycle last wrote by this much.
const STEER_EPS: f32 = 0.5;
/// Auto only sends a dial command when it is this far from the target.
const SEND_EPS: f32 = 0.05;

/// A request to the roast cycle. The keyboard (`Enter`, `Esc`) and the on-screen
/// buttons both send these; nothing else drives the cycle by hand.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleAction {
    /// Enter: start from Idle, skip to the next phase, or reset after Done.
    Next,
    /// Esc: back to Idle with an emergency stop.
    Abort,
}

/// The time keys: `.` pauses and resumes, `[` and `]` step the game speed.
fn time_keys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    mut out: MessageWriter<SettingsRequest>,
) {
    if keys.just_pressed(PAUSE_KEY) {
        out.write(SettingsRequest::Pause(!settings.paused));
    }
    if keys.just_pressed(SPEED_KEYS.0) {
        out.write(SettingsRequest::Speed(step_in(
            &GAME_SPEEDS,
            settings.speed,
            Step::Down,
        )));
    }
    if keys.just_pressed(SPEED_KEYS.1) {
        out.write(SettingsRequest::Speed(step_in(
            &GAME_SPEEDS,
            settings.speed,
            Step::Up,
        )));
    }
}

fn cycle_keys(keys: Res<ButtonInput<KeyCode>>, mut out: MessageWriter<CycleAction>) {
    if keys.just_pressed(KeyCode::Escape) {
        out.write(CycleAction::Abort);
    } else if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        out.write(CycleAction::Next);
    }
}

/// Esc while Idle does nothing: there is nothing to abort, and it must not
/// send an emergency stop to a machine the person set up by hand.
fn want_action(want: Option<CycleAction>, phase: RoastPhase) -> Option<CycleAction> {
    match (want, phase) {
        (Some(CycleAction::Abort), RoastPhase::Idle) => None,
        _ => want,
    }
}

#[allow(clippy::too_many_arguments)]
fn drive_cycle(
    time: Res<Time>,
    mut settings: ResMut<Settings>,
    settling: Res<BeanSettling>,
    lot: Res<CurrentLot>,
    mut actions: MessageReader<CycleAction>,
    controls: Res<RoasterControls>,
    mut cycle: ResMut<RoastCycle>,
    mut out: MessageWriter<RoasterCommand>,
) {
    if settling.0 {
        // A fresh pile is still settling: nothing starts until it is ready.
        actions.clear();
        return;
    }
    let mut cur = *controls;
    let mut sent: Vec<RoasterCommand> = Vec::new();
    if cycle.phase != RoastPhase::Roast && cycle.lot != lot.0 {
        cycle.lot = lot.0;
    }
    // Auto roast: on until the player touches the gas or airflow (the dials no longer
    // read what the cycle last set), and always on in bench and record runs.
    if settings.auto_roast && !cycle.auto {
        cycle.auto_sent = (cur.gas, cur.air); // switched back on: start from the dials
    }
    let steered = (cur.gas - cycle.auto_sent.0).abs() > STEER_EPS
        || (cur.air - cycle.auto_sent.1).abs() > STEER_EPS;
    if settings.auto_roast && steered {
        settings.auto_roast = false;
    }
    cycle.auto = settings.auto_roast;
    cycle.gas = cur.gas;
    cycle.air = cur.air;
    // Opening the discharge gate during the roast is the drop.
    if cycle.phase == RoastPhase::Roast && cur.discharge_gate_open {
        cycle.end_roast(RoastEnd::Player);
    }
    // Abort wins over Next, as Esc did over Enter.
    let want = actions.read().fold(None, |acc, a| match (acc, a) {
        (Some(CycleAction::Abort), _) => acc,
        _ => Some(*a),
    });
    match want_action(want, cycle.phase) {
        Some(CycleAction::Abort) => {
            cycle.abort();
            sent.push(RoasterCommand::EmergencyStop);
            cur.apply(RoasterCommand::EmergencyStop);
        }
        Some(CycleAction::Next) => cycle.press_enter(),
        None => cycle.step(settings.sim_dt(time.delta_secs())),
    }
    sent.extend(cycle.sync(&cur));
    if cycle.auto {
        let (gas, air) = cycle.auto_dials();
        if (gas - cur.gas).abs() > SEND_EPS {
            sent.push(RoasterCommand::SetGas(gas));
            cur.apply(RoasterCommand::SetGas(gas));
        }
        if (air - cur.air).abs() > SEND_EPS {
            sent.push(RoasterCommand::SetAir(air));
            cur.apply(RoasterCommand::SetAir(air));
        }
        cycle.auto_sent = (cur.gas, cur.air);
    }
    for cmd in sent {
        out.write(cmd);
    }
}

pub struct CyclePlugin;

impl Plugin for CyclePlugin {
    fn build(&self, app: &mut App) {
        modes::add_plans(app);
        // Bench and record runs ignore the settings pop-up.
        let locked = std::env::var_os("COFFEEVISUAL_BENCH").is_some()
            || std::env::var_os("COFFEEVISUAL_RECORD").is_some();
        app.init_resource::<RoastCycle>()
            .init_resource::<CurrentLot>()
            .insert_resource(Settings::new(bean_count(), locked))
            .init_resource::<BeanSettling>()
            .add_message::<CycleAction>()
            .add_message::<SettingsRequest>()
            .add_message::<RespawnBeans>()
            .add_systems(Startup, spawn_beans)
            .add_systems(
                Update,
                (
                    apply_settings,
                    cycle_keys,
                    time_keys,
                    drive_cycle.after(apply_commands),
                    animate_beans.after(drive_rotors),
                )
                    .chain(),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_in_idle_is_a_no_op() {
        use CycleAction::*;
        assert_eq!(want_action(Some(Abort), RoastPhase::Idle), None);
        assert_eq!(want_action(Some(Next), RoastPhase::Idle), Some(Next));
        for p in [RoastPhase::Preheat, RoastPhase::Roast, RoastPhase::Done] {
            assert_eq!(want_action(Some(Abort), p), Some(Abort));
        }
    }
}
