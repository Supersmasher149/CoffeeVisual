//! The phase state machine: [`RoastCycle`], what the machine should be doing in each
//! phase, the temperature curve and the bean colour ramp. No beans, no ECS systems.

use crate::roaster::controls::{RoasterCommand, RoasterControls};
use crate::roaster::shared::{RoastPhase, TIME_SCALE};
use bevy::prelude::Resource;

/// Phase lengths in *simulated* seconds.
const PREHEAT_SIM: f32 = 72.0;
pub(super) const CHARGE_SIM: f32 = 72.0;
pub(super) const ROAST_SIM: f32 = 540.0;
pub(super) const DROP_SIM: f32 = 72.0;
pub(super) const COOL_SIM: f32 = 168.0;

const AMBIENT: f32 = 25.0;
const CHARGE_TEMP: f32 = 200.0;
const TURNING_POINT_TEMP: f32 = 90.0;
const TURNING_POINT_SIM: f32 = 70.0;
const DROP_TEMP: f32 = 205.0;
const FIRST_CRACK_TEMP: f32 = 196.0;

impl RoastPhase {
    /// Simulated length; `None` waits for the operator.
    pub fn duration(self) -> Option<f32> {
        match self {
            Self::Idle | Self::Done => None,
            Self::Preheat => Some(PREHEAT_SIM),
            Self::Charge => Some(CHARGE_SIM),
            Self::Roast => Some(ROAST_SIM),
            Self::Drop => Some(DROP_SIM),
            Self::Cool => Some(COOL_SIM),
        }
    }
}

/// State of the roast cycle.
#[derive(Resource, Debug)]
pub struct RoastCycle {
    pub phase: RoastPhase,
    /// Simulated seconds since the phase began.
    pub elapsed: f32,
    last_desired: RoasterControls,
}

impl Default for RoastCycle {
    fn default() -> Self {
        Self {
            phase: RoastPhase::Idle,
            elapsed: 0.0,
            last_desired: desired_controls(RoastPhase::Idle, 0.0),
        }
    }
}

impl RoastCycle {
    pub(super) fn enter(&mut self, phase: RoastPhase) {
        self.phase = phase;
        self.elapsed = 0.0;
    }

    /// Enter key: start from Idle, skip ahead mid-cycle, reset from Done.
    pub fn press_enter(&mut self) {
        self.enter(self.phase.next());
    }

    /// Esc: back to Idle at once (the caller sends the emergency stop).
    pub fn abort(&mut self) {
        self.enter(RoastPhase::Idle);
    }

    /// Advances by `dt` simulated seconds, rolling over phase boundaries.
    pub fn step(&mut self, dt: f32) {
        self.elapsed += dt;
        while let Some(d) = self.phase.duration() {
            if self.elapsed < d {
                break;
            }
            let carry = self.elapsed - d;
            self.enter(self.phase.next());
            self.elapsed = carry;
        }
    }

    /// Simulated seconds on the roast timer (starts at charge, stops at drop).
    pub fn roast_clock(&self) -> f32 {
        match self.phase {
            RoastPhase::Charge => self.elapsed,
            RoastPhase::Roast => CHARGE_SIM + self.elapsed,
            RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done => CHARGE_SIM + ROAST_SIM,
            _ => 0.0,
        }
    }

    pub fn temperature(&self) -> f32 {
        bean_temp(self.phase, self.elapsed)
    }

    /// Commands that bring the machine to what the current phase wants.
    /// Only fields whose wanted value *changed* since the last call are
    /// touched, so a manual toggle is not fought every frame.
    pub fn sync(&mut self, current: &RoasterControls) -> Vec<RoasterCommand> {
        use RoasterCommand::*;
        let want = desired_controls(self.phase, self.elapsed);
        let fields: [Field; 5] = [
            (|c| c.hopper_gate_open, ToggleHopperGate),
            (|c| c.discharge_gate_open, ToggleDischarge),
            (|c| c.trier_out, ToggleTrier),
            (|c| c.drum_running, ToggleDrum),
            (|c| c.agitator_running, ToggleAgitator),
        ];
        let mut out = Vec::new();
        for (get, cmd) in fields {
            if get(&want) != get(&self.last_desired) && get(current) != get(&want) {
                out.push(cmd);
            }
        }
        self.last_desired = want;
        out
    }
}

type Field = (fn(&RoasterControls) -> bool, RoasterCommand);

/// What the machine should be doing `elapsed` simulated seconds into `phase`.
pub fn desired_controls(phase: RoastPhase, elapsed: f32) -> RoasterControls {
    let w = elapsed / TIME_SCALE;
    let mut c = RoasterControls {
        hopper_gate_open: false,
        discharge_gate_open: false,
        trier_out: false,
        drum_running: false,
        agitator_running: false,
    };
    match phase {
        RoastPhase::Idle | RoastPhase::Done => {}
        RoastPhase::Preheat => c.drum_running = true,
        RoastPhase::Charge => {
            c.drum_running = true;
            c.hopper_gate_open = w < CHARGE_SIM / TIME_SCALE - 0.8;
        }
        RoastPhase::Roast => {
            c.drum_running = true;
            // Two trier samples, each pulled out for two seconds.
            let total = ROAST_SIM / TIME_SCALE;
            c.trier_out = [0.45, 0.8]
                .iter()
                .any(|f| (total * f..total * f + 2.0).contains(&w));
        }
        RoastPhase::Drop => {
            c.drum_running = true;
            c.discharge_gate_open = w < DROP_SIM / TIME_SCALE - 0.6;
        }
        RoastPhase::Cool => c.agitator_running = true,
    }
    c
}

/// Simulated bean temperature in °C: charge ≈200, turning point ≈90, drop ≈205.
pub fn roast_curve(t: f32) -> f32 {
    let t = t.clamp(0.0, ROAST_SIM);
    if t < TURNING_POINT_SIM {
        let x = 1.0 - t / TURNING_POINT_SIM;
        TURNING_POINT_TEMP + (CHARGE_TEMP - TURNING_POINT_TEMP) * x * x
    } else {
        let x = (t - TURNING_POINT_SIM) / (ROAST_SIM - TURNING_POINT_SIM);
        TURNING_POINT_TEMP + (DROP_TEMP - TURNING_POINT_TEMP) * (1.0 - (1.0 - x).powf(1.5))
    }
}

pub fn bean_temp(phase: RoastPhase, elapsed: f32) -> f32 {
    match phase {
        RoastPhase::Idle => AMBIENT,
        RoastPhase::Preheat => {
            let x = (elapsed / PREHEAT_SIM).clamp(0.0, 1.0);
            AMBIENT + (CHARGE_TEMP - AMBIENT) * x * x * (3.0 - 2.0 * x)
        }
        RoastPhase::Charge => CHARGE_TEMP,
        RoastPhase::Roast => roast_curve(elapsed),
        RoastPhase::Drop => DROP_TEMP,
        RoastPhase::Cool | RoastPhase::Done => {
            let x = (elapsed / COOL_SIM).clamp(0.0, 1.0);
            let x = if phase == RoastPhase::Done { 1.0 } else { x };
            AMBIENT + 10.0 + (DROP_TEMP - AMBIENT - 10.0) * (-3.2 * x).exp()
        }
    }
}

pub fn first_crack(phase: RoastPhase, elapsed: f32) -> bool {
    phase == RoastPhase::Roast
        && elapsed > TURNING_POINT_SIM
        && roast_curve(elapsed) >= FIRST_CRACK_TEMP
}

/// Colour ramp over `s` in 0..=1: green, yellow, cinnamon, medium brown,
/// a touch darker. sRGB.
pub fn roast_color(s: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.0, [0.478, 0.541, 0.290]), // #7a8a4a green
        (0.3, [0.80, 0.72, 0.31]),    // yellow
        (0.6, [0.66, 0.42, 0.20]),    // cinnamon
        (0.85, [0.40, 0.24, 0.12]),   // medium brown
        (1.0, [0.30, 0.17, 0.08]),    // slightly darker after cooling
    ];
    let s = s.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if s <= b {
            let k = (s - a) / (b - a);
            return [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * k);
        }
    }
    STOPS[4].1
}

/// Colour parameter shown on the console swatch for the current state.
fn swatch_s(phase: RoastPhase, elapsed: f32) -> f32 {
    match phase {
        RoastPhase::Roast => FINAL_S * (elapsed / ROAST_SIM).clamp(0.0, 1.0),
        RoastPhase::Drop => FINAL_S,
        RoastPhase::Cool => FINAL_S + COOL_DARKEN * (elapsed / COOL_SIM).clamp(0.0, 1.0),
        RoastPhase::Done => FINAL_S + COOL_DARKEN,
        _ => 0.0,
    }
}

/// Roast colour parameter at drop, and the extra darkening while cooling.
pub(super) const FINAL_S: f32 = 0.85;
pub(super) const COOL_DARKEN: f32 = 0.1;

// ------------------------------------------------------------ UI helpers

/// `mm:ss` of a simulated number of seconds.
pub fn format_clock(sim_secs: f32) -> String {
    let s = sim_secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Colour of the roasting beans for the current state (the control screen's swatch).
pub fn bean_swatch(phase: RoastPhase, elapsed: f32) -> [f32; 3] {
    roast_color(swatch_s(phase, elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::settings::sim_dt;

    fn run_to_end(c: &mut RoastCycle) -> Vec<RoastPhase> {
        let mut seen = vec![c.phase];
        for _ in 0..100_000 {
            c.step(0.5);
            if seen.last() != Some(&c.phase) {
                seen.push(c.phase);
            }
            if c.phase == RoastPhase::Done {
                break;
            }
        }
        seen
    }

    #[test]
    fn phases_run_in_order_then_wait_in_done() {
        let mut c = RoastCycle::default();
        c.step(1000.0);
        assert_eq!(c.phase, RoastPhase::Idle, "idle waits for Enter");
        c.press_enter();
        use RoastPhase::*;
        assert_eq!(
            run_to_end(&mut c),
            [Preheat, Charge, Roast, Drop, Cool, Done]
        );
        c.step(1000.0);
        assert_eq!(c.phase, Done, "done waits for Enter");
        c.press_enter();
        assert_eq!(c.phase, Idle);
    }

    #[test]
    fn enter_skips_ahead_and_abort_returns_to_idle() {
        let mut c = RoastCycle::default();
        c.press_enter();
        c.press_enter();
        assert_eq!(c.phase, RoastPhase::Charge);
        c.step(10.0);
        c.abort();
        assert_eq!(c.phase, RoastPhase::Idle);
        assert_eq!(c.elapsed, 0.0);
    }

    #[test]
    fn full_batch_takes_about_a_minute_or_so() {
        let total: f32 = [PREHEAT_SIM, CHARGE_SIM, ROAST_SIM, DROP_SIM, COOL_SIM]
            .iter()
            .sum::<f32>()
            / TIME_SCALE;
        assert!((60.0..=90.0).contains(&total), "{total} s");
    }

    #[test]
    fn temperature_curve_shape() {
        assert_eq!(roast_curve(0.0), CHARGE_TEMP);
        assert!((roast_curve(TURNING_POINT_SIM) - TURNING_POINT_TEMP).abs() < 0.01);
        assert!((roast_curve(ROAST_SIM) - DROP_TEMP).abs() < 0.01);
        let mut prev = f32::MAX;
        let mut t = 0.0;
        let mut fc_at = None;
        while t <= ROAST_SIM {
            let v = roast_curve(t);
            assert!(v >= TURNING_POINT_TEMP - 0.01);
            if t <= TURNING_POINT_SIM {
                assert!(v <= prev, "falls to the turning point");
            } else {
                assert!(v >= prev, "rises after the turning point");
            }
            if fc_at.is_none() && t > TURNING_POINT_SIM && v >= FIRST_CRACK_TEMP {
                fc_at = Some(t);
            }
            prev = v;
            t += 1.0;
        }
        let fc = fc_at.expect("first crack reached");
        assert!(
            fc > 0.6 * ROAST_SIM && fc < ROAST_SIM,
            "first crack at {fc}"
        );
        assert!(!first_crack(RoastPhase::Roast, TURNING_POINT_SIM));
        assert!(first_crack(RoastPhase::Roast, ROAST_SIM));
        assert!(!first_crack(RoastPhase::Cool, 0.0));
        assert_eq!(bean_temp(RoastPhase::Drop, 0.0), DROP_TEMP);
        assert!(bean_temp(RoastPhase::Done, 0.0) < 50.0);
    }

    #[test]
    fn colour_ramp_ends() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        // Green #7a8a4a at the start.
        assert!(close(
            roast_color(0.0),
            [
                0x7a as f32 / 255.0,
                0x8a as f32 / 255.0,
                0x4a as f32 / 255.0
            ]
        ));
        // Medium brown, dark in every channel, at the end.
        let end = roast_color(1.0);
        assert!(end.iter().all(|c| *c < 0.35));
        assert!(roast_color(FINAL_S)[0] < roast_color(0.3)[0]);
        assert_eq!(roast_color(-1.0), roast_color(0.0));
        assert_eq!(roast_color(9.0), end);
    }

    #[test]
    fn clock_format() {
        assert_eq!(format_clock(0.0), "00:00");
        assert_eq!(format_clock(545.0), "09:05");
    }

    #[test]
    fn sync_drives_the_machine_through_commands_only() {
        use RoasterCommand::*;
        let mut c = RoastCycle::default();
        let mut ctl = RoasterControls::default();
        // Startup: nothing to do for idle.
        assert!(c.sync(&ctl).is_empty());
        c.press_enter();
        c.press_enter(); // charge
        let cmds = c.sync(&ctl);
        assert!(cmds.contains(&ToggleHopperGate), "{cmds:?}");
        cmds.iter().for_each(|k| ctl.apply(*k));
        assert!(ctl.hopper_gate_open && ctl.drum_running);
        assert!(c.sync(&ctl).is_empty(), "nothing changed, nothing sent");
        c.press_enter(); // roast: gate closes
        let cmds = c.sync(&ctl);
        assert_eq!(cmds, [ToggleHopperGate]);
        cmds.iter().for_each(|k| ctl.apply(*k));
        c.press_enter(); // drop
        let cmds = c.sync(&ctl);
        assert!(cmds.contains(&ToggleDischarge));
        cmds.iter().for_each(|k| ctl.apply(*k));
        c.press_enter(); // cool: agitator on, discharge shut
        let cmds = c.sync(&ctl);
        cmds.iter().for_each(|k| ctl.apply(*k));
        assert!(ctl.agitator_running && !ctl.discharge_gate_open && !ctl.drum_running);
    }

    #[test]
    fn abort_after_estop_leaves_machine_stopped() {
        let mut c = RoastCycle::default();
        let mut ctl = RoasterControls::default();
        c.press_enter();
        c.press_enter();
        c.sync(&ctl).iter().for_each(|k| ctl.apply(*k));
        c.abort();
        ctl.apply(RoasterCommand::EmergencyStop);
        assert!(c.sync(&ctl).is_empty(), "e-stop already did everything");
        assert!(!ctl.drum_running && !ctl.hopper_gate_open);
    }

    // ------------------------------------------------ settings: speed

    /// Plays the cycle at `speed` in 60 fps frames; returns real seconds until `stop`.
    fn real_secs_until(speed: f32, stop: impl Fn(&RoastCycle) -> bool) -> f32 {
        let mut c = RoastCycle::default();
        c.press_enter();
        let mut real = 0.0;
        while !stop(&c) {
            c.step(sim_dt(1.0 / 60.0, speed));
            real += 1.0 / 60.0;
            assert!(real < 400.0, "never stopped at {speed}x");
        }
        real
    }

    #[test]
    fn every_speed_step_keeps_the_phase_durations_in_real_seconds() {
        for speed in crate::roaster::SPEED_STEPS {
            let total = real_secs_until(speed, |c| c.phase == RoastPhase::Done);
            let want = 924.0 / speed;
            assert!(
                (total - want).abs() < 0.1,
                "{speed}x: {total} s real, expected {want}"
            );
            // Each phase on its own.
            let upto = |p: RoastPhase| real_secs_until(speed, |c| c.phase == p);
            let roast = upto(RoastPhase::Drop) - upto(RoastPhase::Roast);
            assert!(
                (roast - ROAST_SIM / speed).abs() < 0.1,
                "{speed}x: roast {roast} s"
            );
        }
    }

    #[test]
    fn temperature_clock_and_first_crack_depend_on_simulated_time_not_speed() {
        // The same simulated moment in the roast reads the same at every speed.
        for speed in crate::roaster::SPEED_STEPS {
            let real = (PREHEAT_SIM + CHARGE_SIM + 500.0) / speed;
            let mut c = RoastCycle::default();
            c.press_enter();
            let mut t = 0.0;
            while t < real {
                c.step(sim_dt(1.0 / 120.0, speed));
                t += 1.0 / 120.0;
            }
            assert_eq!(c.phase, RoastPhase::Roast, "{speed}x");
            assert!((c.elapsed - 500.0).abs() < 1.0, "{speed}x: {}", c.elapsed);
            assert!((c.temperature() - roast_curve(500.0)).abs() < 0.5);
            assert!((c.roast_clock() - (CHARGE_SIM + 500.0)).abs() < 1.0);
            assert!(first_crack(c.phase, c.elapsed));
        }
    }

    #[test]
    fn changing_speed_mid_phase_continues_from_the_same_simulated_moment() {
        let mut c = RoastCycle::default();
        c.press_enter();
        c.press_enter();
        c.press_enter(); // roast
        for _ in 0..600 {
            c.step(sim_dt(1.0 / 60.0, 12.0)); // 10 s real at 12x = 120 simulated
        }
        let before = (c.phase, c.elapsed, c.temperature());
        assert_eq!(before.0, RoastPhase::Roast);
        assert!((before.1 - 120.0).abs() < 0.1);
        c.step(0.0);
        assert_eq!((c.phase, c.elapsed), (before.0, before.1), "no jump");
        // The remaining 420 simulated seconds take 420 / 48 real seconds at 48x.
        let mut real = 0.0f32;
        while c.phase == RoastPhase::Roast {
            c.step(sim_dt(1.0 / 60.0, 48.0));
            real += 1.0 / 60.0;
        }
        assert!((real - 420.0 / 48.0).abs() < 0.05, "{real}");
    }
}
