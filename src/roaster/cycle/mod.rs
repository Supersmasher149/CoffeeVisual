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
//! - `phase`: the state machine, the temperature curve and the colour ramp.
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
pub use phase::{RoastCycle, bean_swatch, first_crack, format_clock};
pub(crate) use respawn::{RespawnBeans, apply_settings};
pub(crate) use script::Bean;

use super::controls::{RoasterCommand, RoasterControls, drive_rotors};
use super::settings::{BeanSettling, Settings, SettingsRequest, sim_dt};
use super::shared::{RoastPhase, bean_count};
use bevy::prelude::*;

/// A request to the roast cycle. The keyboard (`Enter`, `Esc`) and the on-screen
/// buttons both send these; nothing else drives the cycle by hand.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleAction {
    /// Enter: start from Idle, skip to the next phase, or reset after Done.
    Next,
    /// Esc: back to Idle with an emergency stop.
    Abort,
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

fn drive_cycle(
    time: Res<Time>,
    settings: Res<Settings>,
    settling: Res<BeanSettling>,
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
        None => cycle.step(sim_dt(time.delta_secs(), settings.speed)),
    }
    sent.extend(cycle.sync(&cur));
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
                    drive_cycle,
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
