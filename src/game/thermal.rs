//! The thermal model: a drum roaster as three small differential equations, plus the
//! book-keeping a roast needs (first crack, weight loss, roast progress, recorded curve).
//!
//! ```text
//! burner' = (gas - burner) / BURN_TAU                                  burner response delay
//! ET'     = HEAT*burner - (L0 + LA*air)*(ET - room) - C*load*(ET - Tb)  drum air temperature
//! Tb'     = k(lot, load, Tb)*(ET - Tb) + crack_heat                     bean mass temperature
//! BT'     = (Tb - BT) / PROBE_TAU                                       probe reading
//! RoR     = BT' in °C per minute
//! ```
//!
//! The design doc sketches two equations (ET, BT). The probe state is the one addition:
//! at charge the probe still reads the hot drum (200 °C) while the beans are cold, then
//! falls to the turning point as the probe catches up with the beans, as on a real roaster.
//!
//! Everything advances in fixed internal ticks of [`TICK`] seconds, so the result depends
//! only on the total time stepped (and the inputs), not on the frame rate or the time scale.
//! Units: °C, seconds (roast time), gas and airflow in percent, weights as fractions.

use super::lot::Lot;

/// Fixed internal step in roast seconds.
pub const TICK: f32 = 0.25;
const TICK_US: u64 = 250_000;
/// One `step` call advances at most this many seconds (guards against dt spikes).
pub const MAX_STEP_SECS: f32 = 3_600.0;
/// Samples of the recorded curve are this far apart (roast seconds).
pub const SAMPLE_INTERVAL: f32 = 1.0;
/// The curve stops growing after this many roast seconds (the model keeps running).
pub const MAX_CURVE_SECS: f32 = 3_600.0;

pub const ROOM_TEMP: f32 = 22.0;
/// Temperature the beans start at.
pub const GREEN_TEMP: f32 = 22.0;
/// Reference batch for the load factor, in kg.
pub const REF_BATCH_KG: f32 = 12.0;

// Tuned so [`Recipe::default_auto`] on [`crate::game::COLOMBIA`] follows today's scripted
// curve (`cycle/phase.rs::roast_curve`); see the tests.
const HEAT: f32 = 4.65935; // °C/s of drum air at full burner
const LOSS_BASE: f32 = 0.00235; // 1/s, heat lost to the room
const LOSS_AIR: f32 = 0.00941; // 1/s at 100% airflow
const COUPLING: f32 = 0.03946; // 1/s, drum air to beans (per reference load)
const K_BEAN: f32 = 0.01362; // 1/s, beans from drum air
const K_DRY: f32 = 0.50795; // k falls by this share as the beans heat up
const PROBE_TAU: f32 = 34.188;
const BURN_TAU: f32 = 6.0;
const ET_MAX: f32 = 600.0;

/// A lot at this moisture and density heats at the reference rate (the Colombia lot).
const REF_MOISTURE: f32 = 0.105;
const REF_DENSITY: f32 = 0.72;

/// Heat released by first crack: °C/s into the beans, fading over `CRACK_TAU` seconds.
const CRACK_HEAT: f32 = 0.10;
const CRACK_TAU: f32 = 30.0;

/// Weight loss per °C·s of bean temperature above `LOSS_FROM`, for the reference moisture.
const LOSS_FROM: f32 = 100.0;
const LOSS_RATE: f32 = 5.0e-6;
/// Roast progress: `PROGRESS_RATE * (Tb - PROGRESS_FROM)^PROGRESS_POW` per second.
const PROGRESS_FROM: f32 = 100.0;
const PROGRESS_POW: f32 = 1.5;
const PROGRESS_RATE: f32 = 3.0e-6;

/// Both book-keepings above are plain time-above-a-temperature sums, good for a roast of
/// ordinary length but without end: twenty slow minutes "lost" 41% of the weight. So each
/// also has a ceiling for the beans' temperature (what they can lose, or how dark they can
/// get, however long they are held there) and slows to a stop as it comes near. Below
/// `*_EASE` from the ceiling the rate is untouched, which is where every ordinary roast is.
///
/// Weight: all the water can go at any roasting temperature, and dry matter goes with
/// heat, up to `DRY_LOSS_MAX` of the green weight at `DRY_LOSS_FULL`. Very dark roasts are
/// reported at about 12% dry loss, and whole-roast losses at 11 to 24%
/// (`docs/gameplay-research.md`, "How a roast is judged").
const DRY_LOSS_MAX: f32 = 0.12;
const DRY_LOSS_FROM: f32 = 160.0;
const DRY_LOSS_FULL: f32 = 235.0;
const LOSS_EASE: f32 = 0.02;
/// Colour: `(°C, degree)` at both ends of a straight line. Beans held at first crack turn
/// full dark in time, hotter ones go past it, cooler ones never get there.
const DEGREE_LOW: (f32, f32) = (160.0, 0.35);
const DEGREE_HIGH: (f32, f32) = (235.0, 1.60);
const DEGREE_EASE: f32 = 0.15;

/// One recorded point of the roast curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveSample {
    /// Roast seconds since the charge.
    pub t: f32,
    pub bt: f32,
    pub et: f32,
    /// °C per minute.
    pub ror: f32,
}

/// The roaster and its beans.
#[derive(Debug, Clone)]
pub struct ThermalModel {
    et: f32,
    bt: f32,
    bean: f32,
    burner: f32,
    crack_heat: f32,
    lot: Option<Lot>,
    heat_factor: f32,
    load: f32,
    pending_us: u64,
    elapsed: f32,
    weight_loss: f32,
    degree: f32,
    first_crack: Option<f32>,
    turning_point: Option<(f32, f32)>,
    min_bt: (f32, f32),
    charge_bt: f32,
    charge_et: f32,
    curve: Vec<CurveSample>,
    /// The roast degree at every sample of `curve`.
    degrees: Vec<f32>,
    next_sample: f32,
}

fn clean(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { lo }
}

impl ThermalModel {
    /// A cold, empty drum at room temperature.
    pub fn cold() -> Self {
        Self::preheated(ROOM_TEMP)
    }

    /// An empty drum already at `drum_temp` (the charge temperature the player set).
    pub fn preheated(drum_temp: f32) -> Self {
        let t = clean(drum_temp, ROOM_TEMP, ET_MAX);
        Self {
            et: t,
            bt: t,
            bean: GREEN_TEMP,
            burner: 0.5,
            crack_heat: 0.0,
            lot: None,
            heat_factor: 1.0,
            load: 1.0,
            pending_us: 0,
            elapsed: 0.0,
            weight_loss: 0.0,
            degree: 0.0,
            first_crack: None,
            turning_point: None,
            min_bt: (0.0, t),
            charge_bt: t,
            charge_et: t,
            curve: Vec::new(),
            degrees: Vec::new(),
            next_sample: 0.0,
        }
    }

    /// Sets the burner's current output (percent) without waiting for its lag: the state
    /// the burner was in before the charge, so a roast can start with the gas the roaster
    /// was already running at.
    pub fn set_burner(&mut self, gas: f32) {
        self.burner = clean(gas, 0.0, 100.0) / 100.0;
    }

    /// Drops `batch_kg` of `lot` into the drum at its current temperature and starts the
    /// roast clock. The probe reads the hot drum at first; the beans start at room
    /// temperature. Calling it again starts a fresh roast.
    pub fn charge(&mut self, lot: &Lot, batch_kg: f32) {
        self.lot = Some(*lot);
        self.load = clean(batch_kg, 1.0, 40.0) / REF_BATCH_KG;
        self.heat_factor = heat_factor(lot);
        self.bean = GREEN_TEMP;
        self.bt = self.et;
        self.crack_heat = 0.0;
        self.elapsed = 0.0;
        self.weight_loss = 0.0;
        self.degree = 0.0;
        self.first_crack = None;
        self.turning_point = None;
        self.min_bt = (0.0, self.bt);
        self.charge_bt = self.bt;
        self.charge_et = self.et;
        self.curve.clear();
        self.degrees.clear();
        self.degrees.push(0.0);
        self.curve.push(CurveSample {
            t: 0.0,
            bt: self.bt,
            et: self.et,
            ror: self.ror(),
        });
        self.next_sample = SAMPLE_INTERVAL;
        self.pending_us = 0;
    }

    /// Advances by `dt` roast seconds with the controls held at `gas` and `airflow`
    /// (percent, clamped to 0..=100). The caller multiplies real time by its time scale
    /// first. Whole [`TICK`]s are simulated; the remainder carries over to the next call.
    pub fn step(&mut self, dt: f32, gas: f32, airflow: f32) {
        let gas = clean(gas, 0.0, 100.0) / 100.0;
        let air = clean(airflow, 0.0, 100.0) / 100.0;
        let dt = clean(dt, 0.0, MAX_STEP_SECS);
        self.pending_us += (dt as f64 * 1e6).round() as u64;
        while self.pending_us >= TICK_US {
            self.pending_us -= TICK_US;
            self.tick(gas, air);
        }
    }

    fn tick(&mut self, gas: f32, air: f32) {
        let dt = TICK;
        self.burner += (gas - self.burner) * dt / BURN_TAU;
        let charged = self.lot.is_some();
        let (k, c) = if charged {
            let dry = (1.0 - K_DRY * ((self.bean - 30.0) / 170.0).clamp(0.0, 1.0)).max(0.1);
            (
                K_BEAN * self.heat_factor * dry / self.load,
                COUPLING * self.load,
            )
        } else {
            (0.0, 0.0)
        };
        let det = HEAT * self.burner
            - (LOSS_BASE + LOSS_AIR * air) * (self.et - ROOM_TEMP)
            - c * (self.et - self.bean);
        let dbean = k * (self.et - self.bean) + self.crack_heat;
        self.crack_heat -= self.crack_heat * dt / CRACK_TAU;
        self.et = (self.et + det * dt).clamp(ROOM_TEMP, ET_MAX);
        self.bean = (self.bean + dbean * dt).clamp(GREEN_TEMP, ET_MAX);
        if !charged {
            self.bt = self.et;
            return;
        }
        self.bt += (self.bean - self.bt) / PROBE_TAU * dt;
        self.elapsed += dt;
        self.book_keeping(dt);
    }

    fn book_keeping(&mut self, dt: f32) {
        let Some(lot) = self.lot else { return };
        let hot = (self.bean - LOSS_FROM).max(0.0);
        let loss = LOSS_RATE * hot * (lot.moisture / REF_MOISTURE) * dt;
        let room = ease(loss_ceiling(&lot, self.bean) - self.weight_loss, LOSS_EASE);
        self.weight_loss += loss * room;
        let p = (self.bean - PROGRESS_FROM).max(0.0);
        let room = ease(degree_ceiling(self.bean) - self.degree, DEGREE_EASE);
        self.degree += PROGRESS_RATE * p.powf(PROGRESS_POW) * dt * room;
        if self.bt < self.min_bt.1 {
            self.min_bt = (self.elapsed, self.bt);
        } else if self.turning_point.is_none() && self.bt > self.min_bt.1 + 0.3 {
            self.turning_point = Some(self.min_bt);
        }
        if self.first_crack.is_none()
            && self.turning_point.is_some()
            && self.bt >= lot.first_crack_temp
        {
            self.first_crack = Some(self.elapsed);
            self.crack_heat = CRACK_HEAT;
        }
        while self.elapsed >= self.next_sample && self.next_sample <= MAX_CURVE_SECS {
            self.curve.push(CurveSample {
                t: self.next_sample,
                bt: self.bt,
                et: self.et,
                ror: self.ror(),
            });
            self.degrees.push(self.degree);
            self.next_sample += SAMPLE_INTERVAL;
        }
    }

    // ------------------------------------------------------------------ readings

    /// Probe (bean temperature) reading in °C.
    pub fn bt(&self) -> f32 {
        self.bt
    }
    /// Drum air temperature in °C.
    pub fn et(&self) -> f32 {
        self.et
    }
    /// Rate of rise of the probe in °C per minute (0 before the charge).
    pub fn ror(&self) -> f32 {
        if self.lot.is_some() {
            (self.bean - self.bt) / PROBE_TAU * 60.0
        } else {
            0.0
        }
    }
    pub fn is_charged(&self) -> bool {
        self.lot.is_some()
    }
    /// Roast seconds since the charge.
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }
    /// Share of the green weight lost so far, 0..1 (about 0.15 at a medium roast).
    pub fn weight_loss(&self) -> f32 {
        self.weight_loss
    }
    /// Roast progress 0..=1; feeds the colour ramp.
    pub fn progress(&self) -> f32 {
        self.degree.min(1.0)
    }
    /// Roast progress that keeps counting past the dark end of the colour ramp (1.0), so a
    /// roast held far too long is told from one that has only just gone dark.
    pub fn degree(&self) -> f32 {
        self.degree
    }
    /// The roast degree at every sample of [`curve`](Self::curve).
    pub fn degrees(&self) -> &[f32] {
        &self.degrees
    }
    /// Roast second of first crack, once it has happened.
    pub fn first_crack_time(&self) -> Option<f32> {
        self.first_crack
    }
    /// Seconds since first crack (0 before it).
    pub fn development_time(&self) -> f32 {
        self.first_crack.map_or(0.0, |t| self.elapsed - t)
    }
    /// Development time as a share of the roast time so far.
    pub fn development_ratio(&self) -> f32 {
        if self.elapsed > 0.0 {
            self.development_time() / self.elapsed
        } else {
            0.0
        }
    }
    /// `(roast second, probe °C)` of the turning point, once the probe has turned.
    pub fn turning_point(&self) -> Option<(f32, f32)> {
        self.turning_point
    }
    /// Probe and drum temperature at the moment of the charge.
    pub fn charge_record(&self) -> (f32, f32) {
        (self.charge_bt, self.charge_et)
    }
    /// BT, ET and RoR every [`SAMPLE_INTERVAL`] seconds since the charge.
    pub fn curve(&self) -> &[CurveSample] {
        &self.curve
    }
}

/// How fast a lot heats relative to the reference: dense and wet lots are slower.
fn heat_factor(lot: &Lot) -> f32 {
    let density = clean(lot.density, 0.4, 1.2);
    let wet = clean(lot.moisture, 0.0, 0.3) - REF_MOISTURE;
    ((REF_DENSITY / density).powf(0.8) * (1.0 - 4.0 * wet)).clamp(0.3, 2.0)
}

/// The most `lot` loses (share of the green weight) held at `bean` °C for ever.
pub fn loss_ceiling(lot: &Lot, bean: f32) -> f32 {
    let x = (bean - DRY_LOSS_FROM) / (DRY_LOSS_FULL - DRY_LOSS_FROM);
    lot.moisture + DRY_LOSS_MAX * x.clamp(0.0, 1.0)
}

/// The darkest the beans get held at `bean` °C for ever.
fn degree_ceiling(bean: f32) -> f32 {
    let x = (bean - DEGREE_LOW.0) / (DEGREE_HIGH.0 - DEGREE_LOW.0);
    DEGREE_LOW.1 + (DEGREE_HIGH.1 - DEGREE_LOW.1) * x.clamp(0.0, 1.0)
}

/// 1 with more than `over` to go, falling to 0 at the ceiling (and past it).
fn ease(to_go: f32, over: f32) -> f32 {
    (to_go / over).clamp(0.0, 1.0)
}

/// A fixed plan for a roast: charge temperature, batch size, and gas and airflow as
/// piecewise-linear schedules over roast seconds (held flat outside the first and last knot).
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub charge_temp: f32,
    pub batch_kg: f32,
    /// `(roast seconds, percent)`, ascending in time.
    pub gas: Vec<(f32, f32)>,
    pub air: Vec<(f32, f32)>,
}

impl Recipe {
    /// The "do nothing special" roast: charge 200 °C, 12 kg, a steady burner and half
    /// airflow. On the Colombia lot it follows today's scripted curve.
    pub fn default_auto() -> Self {
        const GAS: [f32; 19] = [
            56.9, 52.6, 95.2, 84.0, 55.2, 46.4, 50.2, 56.5, 60.0, 60.8, 59.6, 57.2, 53.5, 49.1,
            45.4, 44.8, 45.4, 47.0, 47.0,
        ];
        Self {
            charge_temp: 200.0,
            batch_kg: REF_BATCH_KG,
            gas: GAS
                .iter()
                .enumerate()
                .map(|(i, g)| (i as f32 * 30.0, *g))
                .collect(),
            air: vec![(0.0, 50.0)],
        }
    }

    pub fn gas_at(&self, t: f32) -> f32 {
        interpolate(&self.gas, t)
    }
    pub fn air_at(&self, t: f32) -> f32 {
        interpolate(&self.air, t)
    }

    /// Charges `lot` into a drum preheated to the recipe's temperature and roasts for
    /// `secs` roast seconds, feeding the schedules every tick.
    pub fn run(&self, lot: &Lot, secs: f32) -> ThermalModel {
        let mut m = ThermalModel::preheated(self.charge_temp);
        m.burner = self.gas_at(0.0) / 100.0;
        m.charge(lot, self.batch_kg);
        let ticks = (clean(secs, 0.0, MAX_STEP_SECS) / TICK).round() as u32;
        for i in 0..ticks {
            let t = i as f32 * TICK;
            m.step(TICK, self.gas_at(t), self.air_at(t));
        }
        m
    }
}

fn interpolate(knots: &[(f32, f32)], t: f32) -> f32 {
    let (Some(first), Some(last)) = (knots.first(), knots.last()) else {
        return 0.0;
    };
    if t.is_nan() || t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    let i = knots.partition_point(|k| k.0 <= t);
    let (a, b) = (knots[i - 1], knots[i]);
    a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{BRAZIL, COLOMBIA};

    /// Copy of today's `cycle/phase.rs::roast_curve` (private there): charge 200, turning
    /// point 90 at 70 s, drop 205 at 540 s.
    pub(crate) fn scripted(t: f32) -> f32 {
        let t = t.clamp(0.0, 540.0);
        if t < 70.0 {
            let x = 1.0 - t / 70.0;
            90.0 + 110.0 * x * x
        } else {
            let x = (t - 70.0) / 470.0;
            90.0 + 115.0 * (1.0 - (1.0 - x).powf(1.5))
        }
    }

    fn auto(lot: &Lot) -> ThermalModel {
        Recipe::default_auto().run(lot, 540.0)
    }

    /// A constant-input roast of `secs` seconds.
    fn constant(lot: &Lot, gas: f32, air: f32, secs: f32) -> ThermalModel {
        let mut m = ThermalModel::preheated(200.0);
        m.charge(lot, 12.0);
        for _ in 0..(secs / TICK) as u32 {
            m.step(TICK, gas, air);
        }
        m
    }

    fn bt_at(m: &ThermalModel, t: f32) -> f32 {
        m.curve()[t as usize].bt
    }

    #[test]
    fn default_recipe_follows_the_scripted_curve() {
        let m = auto(&COLOMBIA);
        // From 150 s the model stays within 3 °C of the script, from 60 s within 6 °C.
        let dev = |from: u32| {
            (from..=540)
                .map(|t| (bt_at(&m, t as f32) - scripted(t as f32)).abs())
                .fold(0.0, f32::max)
        };
        assert!(dev(150) < 3.0, "late deviation {}", dev(150));
        assert!(dev(60) < 6.0, "worst deviation {}", dev(60));
        // Before that (the probe cools faster than the script's parabola) within 20 °C.
        let early = (0..60)
            .map(|t| (bt_at(&m, t as f32) - scripted(t as f32)).abs())
            .fold(0.0, f32::max);
        assert!(early < 20.0, "early deviation {early}");
        let (bt0, _) = m.charge_record();
        assert!((bt0 - 200.0).abs() < 0.01);
        let (tp_t, tp_bt) = m.turning_point().expect("turning point");
        assert!((tp_bt - 90.0).abs() < 6.0, "TP {tp_bt}");
        assert!((tp_t - 70.0).abs() < 15.0, "TP at {tp_t}");
        // First crack where the script first reaches 196 °C (about 454 s).
        let fc = m.first_crack_time().expect("first crack");
        assert!((fc - 454.0).abs() < 15.0, "first crack at {fc}");
        assert!((m.bt() - 205.0).abs() < 3.0, "drop temperature {}", m.bt());
    }

    #[test]
    fn default_recipe_is_a_believable_roast() {
        let m = auto(&COLOMBIA);
        // ET stays above BT after the turning point and RoR falls through the roast.
        for s in m.curve().iter().filter(|s| s.t > 100.0) {
            assert!(s.et > s.bt + 10.0, "ET {} BT {} at {}", s.et, s.bt, s.t);
        }
        assert!(m.curve()[150].ror > m.curve()[420].ror);
        assert!(
            m.progress() > 0.75 && m.progress() < 0.95,
            "{}",
            m.progress()
        );
        let dtr = m.development_ratio();
        assert!((0.10..0.25).contains(&dtr), "DTR {dtr}");
    }

    #[test]
    fn first_crack_fires_once_and_bumps_ror() {
        let m = auto(&COLOMBIA);
        let fc = m.first_crack_time().unwrap();
        let before = m.curve()[fc as usize].ror;
        let peak = m.curve()[fc as usize..fc as usize + 40]
            .iter()
            .map(|s| s.ror)
            .fold(f32::MIN, f32::max);
        assert!(peak > before + 0.3, "RoR {before} -> {peak}");
        // It never fires again, even if the probe dips and crosses 196 again.
        let mut m2 = ThermalModel::preheated(200.0);
        m2.charge(&COLOMBIA, 12.0);
        let mut seen = None;
        for i in 0..4000 {
            let t = i as f32 * TICK;
            let gas = if (460.0..500.0).contains(&t) {
                0.0
            } else {
                55.0
            };
            m2.step(TICK, gas, 40.0);
            if let Some(f) = m2.first_crack_time() {
                assert_eq!(*seen.get_or_insert(f), f, "first crack moved");
            }
        }
        assert!(seen.is_some());
    }

    #[test]
    fn wet_brazil_heats_slower_than_colombia() {
        let (c, b) = (auto(&COLOMBIA), auto(&BRAZIL));
        for t in [100.0, 200.0, 300.0, 400.0] {
            assert!(bt_at(&b, t) < bt_at(&c, t) - 1.0, "at {t}");
        }
        assert!(
            b.first_crack_time()
                .is_none_or(|f| f > c.first_crack_time().unwrap())
        );
        assert!(b.progress() < c.progress());
    }

    #[test]
    fn more_gas_raises_bt_later() {
        let low = constant(&COLOMBIA, 40.0, 40.0, 300.0);
        let high = constant(&COLOMBIA, 80.0, 40.0, 300.0);
        // ET answers first, BT a while after.
        let at = |m: &ThermalModel, t: usize| (m.curve()[t].et, m.curve()[t].bt);
        let gap = |t: usize| {
            let (le, lb) = at(&low, t);
            let (he, hb) = at(&high, t);
            (he - le, hb - lb)
        };
        let (et_gap, bt_gap) = gap(120);
        assert!(et_gap > 20.0, "ET gap {et_gap}");
        assert!(bt_gap < et_gap, "BT lags ET: {bt_gap} vs {et_gap}");
        assert!(high.bt() > low.bt() + 10.0);
        // Changing gas mid-roast: BT's rate of rise only follows after a delay.
        let mut a = ThermalModel::preheated(200.0);
        a.charge(&COLOMBIA, 12.0);
        for _ in 0..(200.0 / TICK) as u32 {
            a.step(TICK, 40.0, 40.0);
        }
        let (bt0, ror0) = (a.bt(), a.ror());
        let mut b = a.clone();
        for _ in 0..(5.0 / TICK) as u32 {
            b.step(TICK, 100.0, 40.0);
            a.step(TICK, 40.0, 40.0);
        }
        assert!(b.et() > a.et() + 1.0, "ET responds within seconds");
        assert!((b.bt() - a.bt()).abs() < 0.5, "BT hardly moves in 5 s");
        for _ in 0..(120.0 / TICK) as u32 {
            b.step(TICK, 100.0, 40.0);
            a.step(TICK, 40.0, 40.0);
        }
        assert!(b.bt() > a.bt() + 8.0, "{bt0} {ror0}");
    }

    #[test]
    fn more_airflow_slows_the_rise() {
        let calm = constant(&COLOMBIA, 60.0, 20.0, 300.0);
        let windy = constant(&COLOMBIA, 60.0, 80.0, 300.0);
        assert!(windy.bt() < calm.bt() - 10.0);
        assert!(windy.et() < calm.et() - 10.0);
        assert!(windy.curve()[250].ror < calm.curve()[250].ror);
    }

    #[test]
    fn weight_loss_is_12_to_20_percent_for_a_medium_roast() {
        for lot in [COLOMBIA, BRAZIL] {
            let m = auto(&lot);
            let w = m.weight_loss();
            assert!((0.12..=0.20).contains(&w), "{} loses {w}", lot.origin);
        }
    }

    #[test]
    fn weight_loss_grows_with_a_longer_roast() {
        let r = Recipe::default_auto();
        let short = r.run(&COLOMBIA, 450.0).weight_loss();
        let medium = r.run(&COLOMBIA, 540.0).weight_loss();
        let long = r.run(&COLOMBIA, 640.0).weight_loss();
        assert!(short < medium && medium < long, "{short} {medium} {long}");
    }

    #[test]
    fn progress_grows_and_stays_in_range() {
        let m = auto(&COLOMBIA);
        let mut last = 0.0;
        let mut p = ThermalModel::preheated(200.0);
        p.charge(&COLOMBIA, 12.0);
        for _ in 0..4000 {
            p.step(TICK, 50.0, 50.0);
            assert!(p.progress() >= last && p.progress() <= 1.0);
            last = p.progress();
        }
        assert!(m.progress() > 0.5);
    }

    #[test]
    fn result_does_not_depend_on_frame_rate_or_time_scale() {
        // 540 roast seconds at 3x (180 real s) and 12x (45 real s), at several frame rates.
        let run = |scale: f32, fps: f32| {
            let mut m = ThermalModel::preheated(200.0);
            m.charge(&COLOMBIA, 12.0);
            let frames = (540.0 / scale * fps).round() as u32;
            for _ in 0..frames {
                m.step(scale / fps, 50.0, 50.0);
            }
            m
        };
        let reference = run(12.0, 60.0);
        for (scale, fps) in [
            (3.0, 60.0),
            (3.0, 144.0),
            (12.0, 30.0),
            (12.0, 7.0),
            (1.0, 60.0),
        ] {
            let m = run(scale, fps);
            assert!((m.bt() - reference.bt()).abs() < 0.3, "{scale}x {fps} fps");
            assert!((m.et() - reference.et()).abs() < 0.3);
            assert!((m.weight_loss() - reference.weight_loss()).abs() < 5e-4);
        }
        // One giant step equals many small ones.
        let mut one = ThermalModel::preheated(200.0);
        one.charge(&COLOMBIA, 12.0);
        one.step(540.0, 50.0, 50.0);
        assert!((one.bt() - reference.bt()).abs() < 0.01);
    }

    #[test]
    fn extreme_inputs_stay_finite() {
        let finite = |m: &ThermalModel| {
            [m.bt(), m.et(), m.ror(), m.weight_loss(), m.progress()]
                .iter()
                .all(|v| v.is_finite())
                && m.curve()
                    .iter()
                    .all(|s| s.bt.is_finite() && s.et.is_finite() && s.ror.is_finite())
        };
        for (gas, air) in [
            (0.0, 0.0),
            (100.0, 0.0),
            (0.0, 100.0),
            (100.0, 100.0),
            (1e30, -5.0),
        ] {
            for lot in [COLOMBIA, BRAZIL] {
                let m = constant(&lot, gas, air, 3600.0);
                assert!(finite(&m), "{gas} {air}");
                assert!(m.et() <= ET_MAX && m.bt() <= ET_MAX && m.bt() >= 0.0);
            }
        }
        let mut m = ThermalModel::cold();
        m.step(f32::NAN, f32::NAN, f32::INFINITY);
        m.step(-5.0, f32::NEG_INFINITY, f32::NAN);
        m.step(1e30, 100.0, 100.0);
        m.charge(&COLOMBIA, f32::NAN);
        m.step(f32::INFINITY, 100.0, 0.0);
        m.step(1e9, 100.0, 0.0);
        assert!(finite(&m));
        // dt spikes between normal frames.
        let mut s = ThermalModel::preheated(200.0);
        s.charge(&BRAZIL, 12.0);
        for i in 0..2000 {
            s.step(if i % 97 == 0 { 120.0 } else { 0.05 }, 70.0, 30.0);
        }
        assert!(finite(&s));
        // A very long roast: the curve is capped, the clock keeps going.
        let long = constant(&COLOMBIA, 100.0, 0.0, 3600.0);
        assert!(long.curve().len() as f32 <= MAX_CURVE_SECS / SAMPLE_INTERVAL + 1.0);
        assert!(long.progress() <= 1.0);
    }

    #[test]
    fn curve_is_sampled_at_a_fixed_interval() {
        let m = auto(&COLOMBIA);
        let c = m.curve();
        assert_eq!(c.len(), 541);
        assert!(
            c.windows(2)
                .all(|w| (w[1].t - w[0].t - SAMPLE_INTERVAL).abs() < 1e-3)
        );
        assert!((c[0].bt - 200.0).abs() < 1.0);
    }

    #[test]
    fn empty_drum_preheats_and_a_second_charge_restarts() {
        let mut m = ThermalModel::cold();
        assert!(!m.is_charged());
        for _ in 0..(300.0 / TICK) as u32 {
            m.step(TICK, 80.0, 30.0);
        }
        assert!(m.et() > 150.0 && m.elapsed() == 0.0 && m.curve().is_empty());
        m.charge(&COLOMBIA, 12.0);
        for _ in 0..400 {
            m.step(TICK, 50.0, 50.0);
        }
        assert!(m.elapsed() > 99.0 && !m.curve().is_empty());
        m.charge(&BRAZIL, 12.0);
        assert_eq!(
            (m.elapsed(), m.weight_loss(), m.progress()),
            (0.0, 0.0, 0.0)
        );
        assert!(m.curve().len() == 1 && m.first_crack_time().is_none());
    }

    #[test]
    fn bigger_batches_heat_slower() {
        let r = Recipe::default_auto();
        let small = Recipe {
            batch_kg: 8.0,
            ..r.clone()
        }
        .run(&COLOMBIA, 300.0);
        let big = Recipe {
            batch_kg: 15.0,
            ..r
        }
        .run(&COLOMBIA, 300.0);
        assert!(big.bt() < small.bt());
    }

    #[test]
    fn recipe_interpolates_and_holds_the_ends() {
        let r = Recipe {
            gas: vec![(10.0, 20.0), (20.0, 60.0)],
            ..Recipe::default_auto()
        };
        assert_eq!(r.gas_at(0.0), 20.0);
        assert_eq!(r.gas_at(15.0), 40.0);
        assert_eq!(r.gas_at(99.0), 60.0);
        assert_eq!(Recipe { gas: vec![], ..r }.gas_at(5.0), 0.0);
    }

    /// Prints the proof tables: `cargo test print_proof -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_proof() {
        let m = auto(&COLOMBIA);
        println!("SCRIPT_VS_MODEL t scripted bt et ror");
        for t in (0..=540).step_by(15) {
            let s = m.curve()[t];
            println!(
                "ROW {t} {:.1} {:.1} {:.1} {:.1}",
                scripted(t as f32),
                s.bt,
                s.et,
                s.ror
            );
        }
        println!(
            "STATS fc={:?} tp={:?} wl={:.3} progress={:.3} dtr={:.3}",
            m.first_crack_time(),
            m.turning_point(),
            m.weight_loss(),
            m.progress(),
            m.development_ratio()
        );
        let r = Recipe::default_auto();
        for lot in [COLOMBIA, BRAZIL] {
            for (name, gas_d, air) in [
                ("auto", 0.0, 50.0),
                ("gas+15", 15.0, 50.0),
                ("gas-15", -15.0, 50.0),
                ("air80", 0.0, 80.0),
                ("air20", 0.0, 20.0),
            ] {
                let rr = Recipe {
                    gas: r
                        .gas
                        .iter()
                        .map(|(t, g)| (*t, (g + gas_d).clamp(0.0, 100.0)))
                        .collect(),
                    air: vec![(0.0, air)],
                    ..r.clone()
                };
                let m = rr.run(&lot, 540.0);
                let pts: Vec<String> = (0..=540)
                    .step_by(30)
                    .map(|t| format!("{:.1}", m.curve()[t].bt))
                    .collect();
                println!(
                    "LOT {} {name} fc={:?} wl={:.3} prog={:.3} bt={}",
                    lot.origin,
                    m.first_crack_time().map(|f| f as i32),
                    m.weight_loss(),
                    m.progress(),
                    pts.join(",")
                );
            }
        }
    }
}
