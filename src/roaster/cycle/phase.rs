//! The phase state machine: [`RoastCycle`], what the machine should be doing in each
//! phase, the bean temperature and the bean colour ramp. No beans, no ECS systems.
//!
//! The roast itself is the heat model (`game::ThermalModel`), owned by the cycle: it is
//! charged when the Roast phase begins and stepped in fixed ticks while it lasts, so bean
//! temperature, first crack and roast progress (the colour) come from the model, not the
//! clock. Preheat and Charge keep their timed ramp: the drum is brought to the charge
//! temperature by script (the charge-temperature control is a later task), and the model
//! starts from there. In *auto* mode the gas and airflow follow `Recipe::default_auto`
//! and the roast ends at the recipe's drop time (540 s), exactly as the old scripted
//! roast did; once the player steers, the roast runs until they drop (or a safety limit).

use crate::game::thermal::TICK;
use crate::game::{COLOMBIA, Lot, Recipe, ThermalModel};
use crate::roaster::controls::{DEFAULT_AIR, DEFAULT_GAS, RoasterCommand, RoasterControls};
use crate::roaster::shared::{RoastPhase, TIME_SCALE};
use bevy::prelude::Resource;

/// Phase lengths in *simulated* seconds.
const PREHEAT_SIM: f32 = 72.0;
pub(super) const CHARGE_SIM: f32 = 72.0;
pub(super) const ROAST_SIM: f32 = 540.0;
pub(super) const DROP_SIM: f32 = 72.0;
pub(super) const COOL_SIM: f32 = 168.0;

const AMBIENT: f32 = 25.0;
/// Drop temperature the cooling curve starts from when no roast ran (bench, pinned UI).
const DROP_TEMP: f32 = 205.0;
/// The roast is dropped for the player when the probe reaches this (far past second
/// crack, which starts around 225 °C) ...
pub const SAFETY_BT: f32 = 235.0;
/// ... or when it has run this long in roast seconds (20 minutes).
pub const SAFETY_SECS: f32 = 1_200.0;

/// Why the roast ended; shown on the strip until the next roast starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoastEnd {
    /// The auto recipe reached its drop time.
    Recipe,
    /// The player dropped (Drop, or the discharge gate opened).
    Player,
    /// Safety: the beans reached [`SAFETY_BT`].
    TooHot,
    /// Safety: the roast ran [`SAFETY_SECS`].
    TooLong,
}

impl RoastEnd {
    /// One line in plain words.
    pub fn message(self) -> &'static str {
        match self {
            Self::Recipe => "Auto roast dropped at the recipe time",
            Self::Player => "You dropped the roast",
            Self::TooHot => "Auto-dropped: beans reached 235°C",
            Self::TooLong => "Auto-dropped: 20 minute limit",
        }
    }
}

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
    /// The heat model. Charged when Roast begins; after the drop it keeps the finished
    /// roast (and its recorded curve, `heat.curve()`) until the next charge.
    pub heat: ThermalModel,
    /// The lot in the drum (copied from `CurrentLot` before the roast).
    pub lot: Lot,
    /// The auto recipe, and the charge temperature and batch size the roast starts with.
    pub recipe: Recipe,
    /// Follow the recipe's gas and airflow, and drop at its drop time.
    pub auto: bool,
    /// Gas and airflow the player has set (percent), fed to the model when not auto.
    pub gas: f32,
    pub air: f32,
    /// What the cycle last wrote to the gas and airflow dials in auto mode. The driver
    /// compares the dials with it: a difference means the player touched them.
    pub(super) auto_sent: (f32, f32),
    /// Why the last roast ended.
    pub end: Option<RoastEnd>,
    /// Probe temperature, roast progress and roast seconds when the roast ended.
    drop_bt: Option<f32>,
    drop_progress: Option<f32>,
    roast_len: Option<f32>,
    last_desired: RoasterControls,
}

impl Default for RoastCycle {
    fn default() -> Self {
        Self {
            phase: RoastPhase::Idle,
            elapsed: 0.0,
            heat: ThermalModel::cold(),
            lot: COLOMBIA,
            recipe: Recipe::default_auto(),
            auto: true,
            gas: DEFAULT_GAS,
            air: DEFAULT_AIR,
            auto_sent: (DEFAULT_GAS, DEFAULT_AIR),
            end: None,
            drop_bt: None,
            drop_progress: None,
            roast_len: None,
            last_desired: desired_controls(RoastPhase::Idle, 0.0),
        }
    }
}

impl RoastCycle {
    /// Moves to `phase`. Entering Roast charges the model; entering Preheat forgets how
    /// the last roast ended.
    pub(super) fn enter(&mut self, phase: RoastPhase) {
        self.phase = phase;
        self.elapsed = 0.0;
        match phase {
            RoastPhase::Preheat => self.end = None,
            RoastPhase::Roast => self.begin_roast(),
            _ => {}
        }
    }

    /// The charge: a drum at the recipe's temperature, the burner where the dial is, the
    /// beans in.
    fn begin_roast(&mut self) {
        let gas = if self.auto {
            self.recipe.gas_at(0.0)
        } else {
            self.gas
        };
        let mut m = ThermalModel::preheated(self.recipe.charge_temp);
        m.set_burner(gas);
        m.charge(&self.lot, self.recipe.batch_kg);
        self.heat = m;
        self.end = None;
        self.drop_bt = None;
        self.drop_progress = None;
        self.roast_len = None;
    }

    /// Drops the roast now: remembers how it ended and moves to Drop.
    pub fn end_roast(&mut self, why: RoastEnd) {
        if self.phase != RoastPhase::Roast {
            return;
        }
        self.drop_bt = Some(self.heat.bt());
        self.drop_progress = Some(self.heat.progress());
        self.roast_len = Some(self.heat.elapsed());
        self.enter(RoastPhase::Drop);
        self.end = Some(why);
    }

    /// Enter key and the Skip button: start from Idle, skip to the next phase, reset
    /// from Done. Never the drop: in Roast it does nothing, so a press too many while
    /// skipping cannot end the roast (see [`Self::press_drop`]).
    pub fn press_enter(&mut self) {
        if self.phase != RoastPhase::Roast {
            self.enter(self.phase.next());
        }
    }

    /// The drop: ends the roast, and does nothing in any other phase.
    pub fn press_drop(&mut self) {
        self.end_roast(RoastEnd::Player);
    }

    /// Back to Idle with nothing of the last roast: no curve, no end, no drop readings.
    pub(super) fn clear(&mut self) {
        self.enter(RoastPhase::Idle);
        self.heat = ThermalModel::cold();
        self.end = None;
        self.drop_bt = None;
        self.drop_progress = None;
        self.roast_len = None;
    }

    /// Esc: back to Idle at once (the caller sends the emergency stop).
    pub fn abort(&mut self) {
        self.enter(RoastPhase::Idle);
    }

    /// Simulated seconds the current phase lasts, `None` while it waits for the
    /// operator. Roast is open-ended unless the auto recipe is running.
    fn limit(&self) -> Option<f32> {
        match self.phase {
            RoastPhase::Roast if !self.auto => None,
            p => p.duration(),
        }
    }

    /// Advances by `dt` simulated seconds, rolling over phase boundaries and feeding the
    /// heat model during Roast.
    pub fn step(&mut self, dt: f32) {
        let mut left = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        while left > 0.0 {
            left = self.step_in_phase(left);
        }
    }

    /// As [`Self::step`], for `real` seconds at a pace that depends on the phase: time
    /// left over when a phase ends runs at the next one's pace.
    pub fn step_paced(&mut self, real: f32, pace: impl Fn(RoastPhase) -> f32) {
        let mut left = if real.is_finite() { real.max(0.0) } else { 0.0 };
        while left > 0.0 {
            let pace = pace(self.phase);
            if pace <= 0.0 || !pace.is_finite() {
                return;
            }
            left = self.step_in_phase(left * pace) / pace;
        }
    }

    /// Advances by up to `left` simulated seconds, to the end of the current phase at
    /// most; returns what is left after it.
    fn step_in_phase(&mut self, left: f32) -> f32 {
        let before = self.phase;
        let room = self.limit().map(|d| (d - self.elapsed).max(0.0));
        let part = room.map_or(left, |r| left.min(r));
        let unused = self.advance(part);
        if self.phase == before && self.limit().is_some_and(|d| self.elapsed >= d) {
            if self.phase == RoastPhase::Roast {
                self.end_roast(RoastEnd::Recipe);
            } else {
                self.enter(self.phase.next());
            }
        }
        // (A safety limit may have dropped the roast part-way.)
        left - (part - unused)
    }

    /// Advances `part` seconds inside the current phase; returns the time left over if a
    /// safety limit ended the roast part-way.
    fn advance(&mut self, part: f32) -> f32 {
        if self.phase != RoastPhase::Roast {
            self.elapsed += part;
            return 0.0;
        }
        let mut left = part;
        while left > 1e-6 {
            let chunk = left.min(TICK);
            let (gas, air) = self.heat_inputs();
            self.heat.step(chunk, gas, air);
            self.elapsed += chunk;
            left -= chunk;
            let why = if self.heat.bt() >= SAFETY_BT {
                Some(RoastEnd::TooHot)
            } else if self.heat.elapsed() >= SAFETY_SECS {
                Some(RoastEnd::TooLong)
            } else {
                None
            };
            if let Some(why) = why {
                self.end_roast(why);
                return left;
            }
        }
        0.0
    }

    /// Gas and airflow the model is fed at this moment.
    pub fn heat_inputs(&self) -> (f32, f32) {
        if self.auto {
            let t = self.heat.elapsed();
            (self.recipe.gas_at(t), self.recipe.air_at(t))
        } else {
            (self.gas, self.air)
        }
    }

    /// Where the gas and airflow dials should sit while the cycle is in charge of them
    /// (auto mode): the recipe's from Preheat to the drop, burner off after.
    pub fn auto_dials(&self) -> (f32, f32) {
        match self.phase {
            RoastPhase::Preheat | RoastPhase::Charge => {
                (self.recipe.gas_at(0.0), self.recipe.air_at(0.0))
            }
            RoastPhase::Roast => self.heat_inputs(),
            _ => (DEFAULT_GAS, self.recipe.air_at(0.0)),
        }
    }

    /// Pins the cycle `elapsed` seconds into a roast that followed the auto recipe (for
    /// the preview and screenshot switches).
    pub fn pin_roast(&mut self, elapsed: f32) {
        self.phase = RoastPhase::Roast;
        self.elapsed = elapsed;
        self.end = None;
        self.heat = self.recipe.run(&self.lot, elapsed);
    }

    /// Simulated seconds on the roast timer (starts at charge, stops at drop).
    pub fn roast_clock(&self) -> f32 {
        match self.phase {
            RoastPhase::Charge => self.elapsed,
            RoastPhase::Roast => CHARGE_SIM + self.elapsed,
            RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done => {
                CHARGE_SIM + self.roast_len.unwrap_or(ROAST_SIM)
            }
            _ => 0.0,
        }
    }

    /// Bean (probe) temperature in °C: the model's during Roast.
    pub fn temperature(&self) -> f32 {
        match self.phase {
            RoastPhase::Roast => self.heat.bt(),
            p => bean_temp(
                p,
                self.elapsed,
                self.recipe.charge_temp,
                self.drop_bt.unwrap_or(DROP_TEMP),
            ),
        }
    }

    /// First crack has happened in this roast.
    pub fn first_crack(&self) -> bool {
        self.phase == RoastPhase::Roast && self.heat.first_crack_time().is_some()
    }

    /// Roast colour parameter (0..1 on the colour ramp) the beans end the roast at.
    pub fn final_s(&self) -> f32 {
        self.drop_progress.unwrap_or(FINAL_S)
    }

    /// Colour parameter of the roasting beans now: the model's roast progress during
    /// Roast, then the drop colour, darkening a little while cooling.
    pub fn color_s(&self) -> f32 {
        match self.phase {
            RoastPhase::Roast => self.heat.progress(),
            RoastPhase::Drop => self.final_s(),
            RoastPhase::Cool => {
                self.final_s() + COOL_DARKEN * (self.elapsed / COOL_SIM).clamp(0.0, 1.0)
            }
            RoastPhase::Done => self.final_s() + COOL_DARKEN,
            _ => 0.0,
        }
    }

    /// Colour of the roasting beans for the current state (the control screen's swatch).
    pub fn swatch(&self) -> [f32; 3] {
        roast_color(self.color_s())
    }

    /// Commands that bring the machine to what the current phase wants.
    /// Only fields whose wanted value *changed* since the last call are
    /// touched, so a manual toggle is not fought every frame.
    pub fn sync(&mut self, current: &RoasterControls) -> Vec<RoasterCommand> {
        use RoasterCommand::*;
        let mut want = desired_controls(self.phase, self.elapsed);
        if self.phase == RoastPhase::Roast && !self.auto {
            want.trier_out = false; // the player pulls the samples
        }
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
        ..RoasterControls::default()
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

/// Bean temperature in °C outside the roast: ambient at rest, the drum's ramp up to
/// `charge_temp` while preheating (held through Charge), and an exponential cool-down
/// from `drop_temp`. During Roast the model's probe is the temperature
/// ([`RoastCycle::temperature`]).
pub fn bean_temp(phase: RoastPhase, elapsed: f32, charge_temp: f32, drop_temp: f32) -> f32 {
    match phase {
        RoastPhase::Idle => AMBIENT,
        RoastPhase::Preheat => {
            let x = (elapsed / PREHEAT_SIM).clamp(0.0, 1.0);
            AMBIENT + (charge_temp - AMBIENT) * x * x * (3.0 - 2.0 * x)
        }
        RoastPhase::Charge => charge_temp,
        RoastPhase::Roast => charge_temp,
        RoastPhase::Drop => drop_temp,
        RoastPhase::Cool | RoastPhase::Done => {
            let x = (elapsed / COOL_SIM).clamp(0.0, 1.0);
            let x = if phase == RoastPhase::Done { 1.0 } else { x };
            AMBIENT + 10.0 + (drop_temp - AMBIENT - 10.0) * (-3.2 * x).exp()
        }
    }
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

/// Roast colour parameter at drop, and the extra darkening while cooling.
pub(super) const FINAL_S: f32 = 0.85;
pub(super) const COOL_DARKEN: f32 = 0.1;

// ------------------------------------------------------------ UI helpers

/// `mm:ss` of a simulated number of seconds.
pub fn format_clock(sim_secs: f32) -> String {
    let s = sim_secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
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

    /// Copy of the old scripted curve (charge 200, turning point 90 at 70 s, drop 205 at
    /// 540 s) that the model's default recipe was tuned to follow.
    fn scripted(t: f32) -> f32 {
        let t = t.clamp(0.0, 540.0);
        if t < 70.0 {
            let x = 1.0 - t / 70.0;
            90.0 + 110.0 * x * x
        } else {
            let x = (t - 70.0) / 470.0;
            90.0 + 115.0 * (1.0 - (1.0 - x).powf(1.5))
        }
    }

    /// A cycle already charged (Roast begins), stepped in 60 fps frames at `speed`.
    fn roast_at(speed: f32, auto: bool, gas: f32, air: f32) -> RoastCycle {
        let mut c = RoastCycle {
            auto,
            gas,
            air,
            ..RoastCycle::default()
        };
        c.enter(RoastPhase::Roast);
        c.gas = gas;
        c.air = air;
        let _ = speed;
        c
    }

    fn run_roast(c: &mut RoastCycle, speed: f32, secs: f32) {
        let mut t = 0.0;
        while t < secs && c.phase == RoastPhase::Roast {
            c.step(sim_dt(1.0 / 60.0, speed));
            t += sim_dt(1.0 / 60.0, speed);
        }
    }

    #[test]
    fn the_roast_temperature_comes_from_the_model() {
        let mut c = roast_at(12.0, true, 0.0, 50.0);
        assert!(
            (c.temperature() - 200.0).abs() < 0.01,
            "charge: {}",
            c.temperature()
        );
        run_roast(&mut c, 12.0, 300.0);
        assert_eq!(c.temperature(), c.heat.bt());
        assert!(
            c.temperature() < 200.0,
            "fell from the charge: {}",
            c.temperature()
        );
        // Outside the roast the cycle shows its own ramps.
        assert_eq!(bean_temp(RoastPhase::Idle, 0.0, 200.0, 205.0), AMBIENT);
        assert_eq!(bean_temp(RoastPhase::Charge, 5.0, 200.0, 205.0), 200.0);
        assert_eq!(bean_temp(RoastPhase::Drop, 0.0, 200.0, 190.0), 190.0);
        assert!(bean_temp(RoastPhase::Done, 0.0, 200.0, 205.0) < 50.0);
    }

    #[test]
    fn an_auto_roast_through_the_cycle_matches_the_models_default_curve() {
        let want = Recipe::default_auto().run(&COLOMBIA, 540.0);
        for speed in [3.0, 12.0] {
            let mut c = roast_at(speed, true, 0.0, 50.0);
            while c.phase == RoastPhase::Roast {
                c.step(sim_dt(1.0 / 60.0, speed));
            }
            assert_eq!(c.phase, RoastPhase::Drop, "{speed}x");
            assert_eq!(c.end, Some(RoastEnd::Recipe));
            let got = c.heat.curve();
            assert!(got.len() >= 540 && want.curve().len() >= 540);
            let worst = (0..540)
                .map(|t| (got[t].bt - want.curve()[t].bt).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.3, "{speed}x: curve off by {worst} °C");
            // ... and so it still follows the old script.
            let off = (150..540)
                .map(|t| (got[t].bt - scripted(t as f32)).abs())
                .fold(0.0, f32::max);
            assert!(off < 3.0, "{speed}x: {off} °C from the old script");
            assert!(c.heat.first_crack_time().is_some());
            assert!((c.final_s() - 0.85).abs() < 0.08, "colour {}", c.final_s());
        }
    }

    #[test]
    fn speeds_1x_3x_and_12x_make_the_same_curve_over_roast_time() {
        let curve = |speed: f32| {
            let mut c = roast_at(speed, false, 60.0, 50.0);
            run_roast(&mut c, speed, 300.0);
            c.heat.curve().to_vec()
        };
        let base = curve(12.0);
        assert!(base.len() >= 299);
        for speed in [1.0, 3.0, 6.0] {
            let other = curve(speed);
            for t in (10..299).step_by(7) {
                let d = (other[t].bt - base[t].bt).abs();
                assert!(d < 0.3, "{speed}x at {t} s: {d} °C apart");
            }
        }
    }

    #[test]
    fn gas_and_airflow_change_the_model_and_nothing_else() {
        let end = |gas: f32, air: f32| {
            let mut c = roast_at(12.0, false, gas, air);
            let mut ctl = RoasterControls::default();
            run_roast(&mut c, 12.0, 240.0);
            // The dials never ask a part to move.
            assert!(c.sync(&ctl).is_empty());
            ctl.apply(RoasterCommand::SetGas(gas));
            (c.heat.bt(), c.heat.et(), c.phase, c.elapsed)
        };
        let (bt_hi, et_hi, p, el) = end(90.0, 30.0);
        let (bt_lo, et_lo, p2, el2) = end(30.0, 30.0);
        assert!(bt_hi > bt_lo + 5.0 && et_hi > et_lo + 20.0, "gas heats");
        assert_eq!((p, p2), (RoastPhase::Roast, RoastPhase::Roast));
        assert!((el - el2).abs() < 0.01, "same clock");
        let (_, et_air, ..) = end(60.0, 90.0);
        let (_, et_noair, ..) = end(60.0, 10.0);
        assert!(et_air < et_noair - 10.0, "air cools the drum");
        // On the controls only the dial moves.
        let mut a = RoasterControls::default();
        let before = a;
        a.apply(RoasterCommand::SetGas(70.0));
        a.apply(RoasterCommand::AirBy(-10.0));
        assert_eq!((a.gas, a.air), (70.0, 40.0));
        assert_eq!(
            (a.hopper_gate_open, a.discharge_gate_open, a.trier_out),
            (
                before.hopper_gate_open,
                before.discharge_gate_open,
                before.trier_out
            )
        );
        assert_eq!((a.drum_running, a.agitator_running), (true, true));
    }

    #[test]
    fn dropping_ends_the_roast_at_any_time_with_the_curve_recorded() {
        for extra in [0.0, 15.0, 90.0] {
            let mut c = roast_at(12.0, false, 60.0, 50.0);
            // On to first crack, then a little further.
            while c.phase == RoastPhase::Roast && !c.first_crack() {
                c.step(0.2);
            }
            assert!(c.first_crack(), "first crack is reached");
            let mut t = 0.0;
            while t < extra {
                c.step(0.2);
                t += 0.2;
            }
            let (bt, secs) = (c.heat.bt(), c.heat.elapsed());
            c.press_drop();
            assert_eq!(c.phase, RoastPhase::Drop);
            assert_eq!(c.end, Some(RoastEnd::Player));
            assert_eq!(c.temperature(), bt, "the drop temperature is the probe's");
            assert!((c.roast_clock() - (CHARGE_SIM + secs)).abs() < 0.01);
            let curve = c.heat.curve();
            assert!(
                curve.len() as f32 >= secs.floor(),
                "{} samples",
                curve.len()
            );
            assert_eq!(curve.last().unwrap().t, curve.len() as f32 - 1.0);
            // The finished roast and its colour stay for the next stations.
            c.step(100.0);
            assert_eq!(
                c.heat.elapsed(),
                secs,
                "the model stands still after the drop"
            );
            assert!(c.final_s() > 0.2 && c.color_s() >= c.final_s());
        }
        // Before first crack works too (and is not stopped at the old 540 s).
        let mut c = roast_at(12.0, false, 60.0, 50.0);
        run_roast(&mut c, 12.0, 700.0);
        assert!(c.phase == RoastPhase::Roast || c.end.is_some());
        if c.phase == RoastPhase::Roast {
            assert!(c.elapsed > 540.0, "a manual roast has no fixed end");
        }
    }

    #[test]
    fn a_safety_limit_ends_a_runaway_or_forgotten_roast_with_a_message() {
        let mut hot = roast_at(12.0, false, 100.0, 0.0);
        run_roast(&mut hot, 48.0, 2_000.0);
        assert_eq!(hot.phase, RoastPhase::Drop);
        assert_eq!(hot.end, Some(RoastEnd::TooHot));
        assert!(hot.heat.bt() >= SAFETY_BT && hot.heat.bt() < SAFETY_BT + 5.0);
        assert!(RoastEnd::TooHot.message().contains("235"));
        let mut cold = roast_at(12.0, false, 0.0, 50.0);
        run_roast(&mut cold, 48.0, 2_000.0);
        assert_eq!(cold.phase, RoastPhase::Drop);
        assert_eq!(cold.end, Some(RoastEnd::TooLong));
        assert!(cold.heat.elapsed() >= SAFETY_SECS);
    }

    #[test]
    fn pause_freezes_the_model_and_the_clock() {
        let mut s = crate::roaster::Settings::new(300, false);
        let mut c = roast_at(3.0, true, 0.0, 50.0);
        for _ in 0..120 {
            c.step(s.sim_dt(1.0 / 60.0));
        }
        let before = (
            c.elapsed,
            c.heat.bt(),
            c.heat.et(),
            c.heat.elapsed(),
            c.roast_clock(),
        );
        assert!(before.0 > 5.0, "time ran at 3x: {}", before.0);
        s.paused = true;
        for _ in 0..600 {
            c.step(s.sim_dt(1.0 / 60.0));
        }
        assert_eq!(
            before,
            (
                c.elapsed,
                c.heat.bt(),
                c.heat.et(),
                c.heat.elapsed(),
                c.roast_clock()
            )
        );
        s.paused = false;
        c.step(s.sim_dt(1.0 / 60.0));
        assert!(c.elapsed > before.0, "and runs on again");
    }

    #[test]
    fn auto_dials_follow_the_recipe_then_the_burner_goes_off() {
        let mut c = RoastCycle::default();
        assert_eq!(c.auto_dials(), (DEFAULT_GAS, 50.0));
        c.enter(RoastPhase::Preheat);
        assert_eq!(c.auto_dials().0, c.recipe.gas_at(0.0));
        c.enter(RoastPhase::Roast);
        c.step(100.0);
        assert_eq!(c.auto_dials(), (c.recipe.gas_at(100.0), 50.0));
        c.end_roast(RoastEnd::Player);
        assert_eq!(c.auto_dials().0, 0.0);
    }

    #[test]
    fn a_manual_roast_does_not_pull_the_trier_by_script() {
        let ctl = RoasterControls::default();
        let mut auto = roast_at(12.0, true, 0.0, 50.0);
        let mut manual = roast_at(12.0, false, 0.0, 50.0);
        // Seed `last_desired` with a call at the start of the roast.
        auto.sync(&ctl);
        manual.sync(&ctl);
        auto.elapsed = 0.45 * ROAST_SIM;
        manual.elapsed = 0.45 * ROAST_SIM;
        assert!(auto.sync(&ctl).contains(&RoasterCommand::ToggleTrier));
        assert!(!manual.sync(&ctl).contains(&RoasterCommand::ToggleTrier));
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
        c.press_drop();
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
        let want = Recipe::default_auto().run(&COLOMBIA, 500.0);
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
            assert!((c.temperature() - want.bt()).abs() < 1.5, "{speed}x");
            assert!((c.roast_clock() - (CHARGE_SIM + 500.0)).abs() < 1.0);
            assert!(c.first_crack());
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

    /// `cargo test print_curves -- --ignored --nocapture`: CSV of the old scripted curve,
    /// an auto roast through the cycle, and a steered roast (proof rows).
    #[test]
    #[ignore]
    fn print_curves() {
        let mut auto = roast_at(12.0, true, 0.0, 50.0);
        while auto.phase == RoastPhase::Roast {
            auto.step(0.2);
        }
        // Steered: gas 75 to 200 s, then 55; air up to 80 at 330 s; drop at 480 s.
        let mut s = roast_at(12.0, false, 75.0, 50.0);
        while s.phase == RoastPhase::Roast {
            let t = s.heat.elapsed();
            s.gas = if t < 200.0 { 75.0 } else { 55.0 };
            s.air = if t < 330.0 { 50.0 } else { 80.0 };
            if t >= 480.0 {
                s.press_drop();
                break;
            }
            s.step(0.2);
        }
        println!("CSV t,old,auto_bt,auto_et,auto_ror,st_bt,st_et,st_ror");
        for t in 0..540usize {
            let a = auto.heat.curve()[t];
            let st = s.heat.curve().get(t).copied();
            println!(
                "CSV {t},{:.1},{:.1},{:.1},{:.1},{},{},{}",
                scripted(t as f32),
                a.bt,
                a.et,
                a.ror,
                st.map_or("".into(), |x| format!("{:.1}", x.bt)),
                st.map_or("".into(), |x| format!("{:.1}", x.et)),
                st.map_or("".into(), |x| format!("{:.1}", x.ror)),
            );
        }
    }
}
