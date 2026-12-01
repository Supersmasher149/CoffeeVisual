//! Roast quality and defects (slice task 2 of `docs/game-design.md` 6.1), plus the cup
//! score and tasting notes (3.4). Plain data, no ECS. Reads a finished [`ThermalModel`]
//! (its recorded curve, first crack, roast progress) and a [`Brief`]; the model itself is
//! not changed.
//!
//! ```text
//! roast_quality = 0.30*colour + 0.30*development + 0.25*smooth_ror + 0.15*no_scorch
//! capped at 0.6 when "baked" or "underdeveloped" fires
//! cup_score     = green_score - 8*(1 - roast_quality) - age_penalty
//! ```
//!
//! Defects are read from the recorded curve, not from model internals, so they also work
//! on a noisy curve: the rate of rise is recomputed from BT over a window
//! ([`ror_series`]) rather than read sample by sample.

use super::brief::Brief;
use super::lot::Lot;
use super::thermal::{CurveSample, ThermalModel};

// ---------------------------------------------------------------- thresholds

/// Weights of the four components (sum 1).
pub const W_COLOUR: f32 = 0.30;
pub const W_DEVELOPMENT: f32 = 0.30;
pub const W_SMOOTH: f32 = 0.25;
pub const W_SCORCH: f32 = 0.15;
/// Quality never exceeds this while "baked" or "underdeveloped" fires.
pub const DEFECT_CAP: f32 = 0.6;
/// Cup score points lost at quality 0.
pub const CUP_MAX_LOSS: f32 = 8.0;
/// Age penalty on the cup score; the slice has no ageing yet.
pub const AGE_PENALTY: f32 = 0.0;

/// RoR smoothing: BT is differenced over +- this many curve samples (1 sample = 1 s).
pub const ROR_HALF_WINDOW: usize = 10;
/// Crash: smoothed RoR falls this many °C/min below its peak of the last `TREND_SECS` ...
pub const CRASH_DROP: f32 = 8.0;
/// ... and is now under this (a drop from 40 to 32 is a normal charge recovery).
pub const CRASH_BELOW: f32 = 10.0;
/// Crash drop at which the smooth component reaches zero.
pub const CRASH_FULL: f32 = 20.0;
/// The turning point's recovery is not judged until this long after it.
pub const CRASH_GRACE: f32 = 60.0;
/// Trailing window for "peak" and "valley" in the crash and flick tests.
pub const TREND_SECS: f32 = 60.0;
/// Flick: smoothed RoR rises this many °C/min above its valley of the last `TREND_SECS`,
/// late in the roast and from a base that is not itself a crash recovery.
pub const FLICK_RISE: f32 = 6.0;
pub const FLICK_BASE_MIN: f32 = 2.0;
/// The recovery after a crash is not a flick: none is looked for this long after one.
pub const FLICK_AFTER_CRASH: f32 = 180.0;
pub const FLICK_FULL: f32 = 12.0;
/// "Late" means after this share of the roast time.
pub const FLICK_LATE: f32 = 0.5;
/// Scorch: drum air above this °C burns the bean surface; the exposure is the °C·s above.
pub const SCORCH_ET: f32 = 240.0;
pub const SCORCH_FLAG: f32 = 800.0;
pub const SCORCH_FULL: f32 = 4_000.0;
/// Underdeveloped: development ratio under this, or no first crack at all.
pub const UNDER_DTR: f32 = 0.08;
/// Roast level from progress.
pub const LIGHT_BELOW: f32 = 0.65;
pub const DARK_ABOVE: f32 = 0.95;
/// A component at or above this counts as "nothing to change".
pub const GOOD_ENOUGH: f32 = 0.85;

// ---------------------------------------------------------------- types

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefectKind {
    Scorching,
    Baked,
    Underdeveloped,
    Flick,
}

impl DefectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Scorching => "Scorching",
            Self::Baked => "Baked",
            Self::Underdeveloped => "Underdeveloped",
            Self::Flick => "Flick",
        }
    }
}

/// One flagged defect with a plain-word reason for the result card.
#[derive(Debug, Clone, PartialEq)]
pub struct Defect {
    pub kind: DefectKind,
    /// Roast second where it happened (none for "never reached").
    pub time: Option<f32>,
    /// 0..1, how bad.
    pub severity: f32,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoastLevel {
    Light,
    Medium,
    Dark,
}

/// Everything the result card shows.
#[derive(Debug, Clone, PartialEq)]
pub struct QualityReport {
    // Components, each 0..1.
    pub colour: f32,
    pub development: f32,
    pub smooth_ror: f32,
    pub no_scorch: f32,
    /// The weighted sum before the cap.
    pub uncapped: f32,
    /// The final quality, 0..1.
    pub total: f32,
    /// True when the 0.6 cap lowered the total.
    pub capped: bool,
    pub defects: Vec<Defect>,
    // Measurements behind the components.
    pub progress: f32,
    pub level: RoastLevel,
    pub development_ratio: f32,
    pub weight_loss: f32,
    pub first_crack: Option<f32>,
    pub drop_time: f32,
    /// Largest fall and rise of the smoothed RoR found, °C/min.
    pub worst_crash: f32,
    pub worst_flick: f32,
    pub scorch_exposure: f32,
    /// Echoed from the brief for the advice line.
    pub brief_colour: f32,
    pub brief_dtr: (f32, f32),
}

impl QualityReport {
    pub fn has(&self, kind: DefectKind) -> bool {
        self.defects.iter().any(|d| d.kind == kind)
    }
    pub fn defect(&self, kind: DefectKind) -> Option<&Defect> {
        self.defects.iter().find(|d| d.kind == kind)
    }
}

// ---------------------------------------------------------------- helpers

/// `6:10` for 370 seconds.
pub fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn roast_level(progress: f32) -> RoastLevel {
    if progress < LIGHT_BELOW {
        RoastLevel::Light
    } else if progress > DARK_ABOVE {
        RoastLevel::Dark
    } else {
        RoastLevel::Medium
    }
}

/// The rate of rise in °C/min at every sample, from BT differenced over
/// +- `half_window` samples. One noisy sample moves it by only a small share, unlike the
/// sample-to-sample slope.
pub fn ror_series(curve: &[CurveSample], half_window: usize) -> Vec<f32> {
    let n = curve.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let span = (2 * half_window).clamp(1, n - 1);
    (0..n)
        .map(|i| {
            // The window keeps its full width at the ends (it shifts inwards), so the
            // first and last readings are as smooth as the middle ones.
            let a = i.saturating_sub(half_window).min(n - 1 - span);
            let b = a + span;
            (curve[b].bt - curve[a].bt) / (curve[b].t - curve[a].t).max(1e-3) * 60.0
        })
        .collect()
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 1 inside `[lo, hi]`, falling linearly to 0 at `falloff` outside it.
fn window_score(v: f32, lo: f32, hi: f32, falloff: f32) -> f32 {
    let out = if v < lo {
        lo - v
    } else if v > hi {
        v - hi
    } else {
        0.0
    };
    clamp01(1.0 - out / falloff.max(1e-6))
}

/// First sample at or after `from` where the smoothed RoR is `drop` below its peak of the
/// last `TREND_SECS` and under `CRASH_BELOW`. Returns the time and the drop there, then
/// keeps the largest drop of the whole run.
fn find_crash(curve: &[CurveSample], ror: &[f32], from: f32) -> (Option<f32>, f32) {
    let mut hit = None;
    let mut worst = 0.0f32;
    for i in 0..curve.len() {
        if curve[i].t < from {
            continue;
        }
        let peak = ror[..=i]
            .iter()
            .zip(curve)
            .filter(|(_, c)| c.t >= curve[i].t - TREND_SECS && c.t >= from - TREND_SECS)
            .map(|(r, _)| *r)
            .fold(f32::MIN, f32::max);
        let drop = peak - ror[i];
        if ror[i] < CRASH_BELOW {
            worst = worst.max(drop);
            if hit.is_none() && drop >= CRASH_DROP {
                hit = Some(curve[i].t);
            }
        }
    }
    (hit, worst)
}

/// First late sample where the smoothed RoR is `FLICK_RISE` above its valley of the last
/// `TREND_SECS`, with a valley that is not a crash. Also returns the largest rise.
fn find_flick(curve: &[CurveSample], ror: &[f32], duration: f32, after: f32) -> (Option<f32>, f32) {
    let mut hit = None;
    let mut worst = 0.0f32;
    for i in 0..curve.len() {
        if curve[i].t < (duration * FLICK_LATE).max(after) {
            continue;
        }
        let valley = ror[..=i]
            .iter()
            .zip(curve)
            .filter(|(_, c)| c.t >= curve[i].t - TREND_SECS)
            .map(|(r, _)| *r)
            .fold(f32::MAX, f32::min);
        if valley < FLICK_BASE_MIN {
            continue;
        }
        let rise = ror[i] - valley;
        worst = worst.max(rise);
        if hit.is_none() && rise >= FLICK_RISE {
            hit = Some(curve[i].t);
        }
    }
    (hit, worst)
}

/// Exposure (°C·s above `SCORCH_ET`) and the second it first passed `SCORCH_FLAG`.
fn scorch_exposure(curve: &[CurveSample]) -> (f32, Option<f32>) {
    let mut sum = 0.0;
    let mut hit = None;
    for w in curve.windows(2) {
        sum += (w[1].et - SCORCH_ET).max(0.0) * (w[1].t - w[0].t);
        if hit.is_none() && sum >= SCORCH_FLAG {
            hit = Some(w[1].t);
        }
    }
    (sum, hit)
}

// ---------------------------------------------------------------- roast quality

/// Scores a finished roast (the model as it stands at the drop) against `brief`.
pub fn roast_quality(model: &ThermalModel, lot: &Lot, brief: &Brief) -> QualityReport {
    let curve = model.curve();
    let drop_time = model.elapsed();
    let progress = model.progress();
    let dtr = model.development_ratio();
    let first_crack = model.first_crack_time();
    let ror = ror_series(curve, ROR_HALF_WINDOW);
    let from = model.turning_point().map_or(0.0, |(t, _)| t) + CRASH_GRACE;

    let colour = window_score(
        progress,
        brief.colour - brief.colour_tolerance,
        brief.colour + brief.colour_tolerance,
        brief.colour_tolerance * 2.0,
    );
    let development = if first_crack.is_some() {
        window_score(dtr, brief.dtr_min, brief.dtr_max, brief.dtr_falloff)
    } else {
        0.0
    };

    let (crash_at, worst_crash) = find_crash(curve, &ror, from);
    let (flick_at, worst_flick) = find_flick(
        curve,
        &ror,
        drop_time,
        crash_at.map_or(0.0, |t| t + FLICK_AFTER_CRASH),
    );
    let (exposure, scorch_at) = scorch_exposure(curve);

    let mut defects = Vec::new();
    let mut crash_sev = 0.0;
    if let Some(t) = crash_at {
        // An early crash costs more than a late one.
        let early = 1.0 + 0.5 * (1.0 - clamp01(t / drop_time.max(1.0)));
        crash_sev = clamp01(worst_crash / CRASH_FULL * early);
        defects.push(Defect {
            kind: DefectKind::Baked,
            time: Some(t),
            severity: crash_sev,
            reason: format!("RoR crashed at {}", fmt_time(t)),
        });
    }
    let mut flick_sev = 0.0;
    if let Some(t) = flick_at {
        flick_sev = clamp01(worst_flick / FLICK_FULL);
        defects.push(Defect {
            kind: DefectKind::Flick,
            time: Some(t),
            severity: flick_sev,
            reason: format!("RoR flicked up at {}", fmt_time(t)),
        });
    }
    let scorch_sev = clamp01(exposure / SCORCH_FULL);
    if let Some(t) = scorch_at {
        defects.push(Defect {
            kind: DefectKind::Scorching,
            time: Some(t),
            severity: scorch_sev,
            reason: format!(
                "Drum air passed {SCORCH_ET:.0} °C by {}, the beans scorched",
                fmt_time(t)
            ),
        });
    }
    if first_crack.is_none() {
        defects.push(Defect {
            kind: DefectKind::Underdeveloped,
            time: None,
            severity: 1.0,
            reason: format!(
                "Dropped before first crack (the beans reached {:.0} °C of {:.0} °C)",
                model.bt(),
                lot.first_crack_temp
            ),
        });
    } else if dtr < UNDER_DTR {
        defects.push(Defect {
            kind: DefectKind::Underdeveloped,
            time: first_crack,
            severity: clamp01(1.0 - dtr / UNDER_DTR),
            reason: format!(
                "Only {:.0}% development after first crack at {}",
                dtr * 100.0,
                fmt_time(first_crack.unwrap_or(0.0))
            ),
        });
    }

    let smooth_ror = (1.0 - crash_sev) * (1.0 - flick_sev);
    let no_scorch = 1.0 - scorch_sev;
    let uncapped = W_COLOUR * colour
        + W_DEVELOPMENT * development
        + W_SMOOTH * smooth_ror
        + W_SCORCH * no_scorch;
    let capped = (crash_at.is_some()
        || defects.iter().any(|d| d.kind == DefectKind::Underdeveloped))
        && uncapped > DEFECT_CAP;
    let total = if capped { DEFECT_CAP } else { uncapped };

    QualityReport {
        colour,
        development,
        smooth_ror,
        no_scorch,
        uncapped,
        total,
        capped,
        defects,
        progress,
        level: roast_level(progress),
        development_ratio: dtr,
        weight_loss: model.weight_loss(),
        first_crack,
        drop_time,
        worst_crash,
        worst_flick,
        scorch_exposure: exposure,
        brief_colour: brief.colour,
        brief_dtr: (brief.dtr_min, brief.dtr_max),
    }
}

// ---------------------------------------------------------------- cupping

/// What the cupping station shows.
#[derive(Debug, Clone, PartialEq)]
pub struct CupResult {
    pub score: f32,
    pub notes: Vec<&'static str>,
    /// "What to change next time", from the biggest loss.
    pub advice: String,
}

/// `green_score - 8 * (1 - quality) - age_penalty`.
pub fn cup_score(lot: &Lot, quality: f32) -> f32 {
    lot.green_score - CUP_MAX_LOSS * (1.0 - clamp01(quality)) - AGE_PENALTY
}

/// The flavour family from origin and roast level.
fn flavour_family(lot: &Lot, level: RoastLevel) -> &'static str {
    match (level, lot.origin) {
        (RoastLevel::Light, _) => "citrus and floral",
        (RoastLevel::Dark, _) => "dark chocolate, smoky",
        (RoastLevel::Medium, "Brazil") => "cocoa",
        (RoastLevel::Medium, _) => "caramel and nut",
    }
}

/// Tasting notes: flavour family first, then one word set per defect, or the good words
/// when development is high and the roast is smooth and clean.
pub fn tasting_notes(lot: &Lot, q: &QualityReport) -> Vec<&'static str> {
    let mut notes = vec![flavour_family(lot, q.level)];
    if q.has(DefectKind::Underdeveloped) {
        notes.extend(["grassy", "sour", "bready"]);
    }
    if q.has(DefectKind::Baked) {
        notes.extend(["flat", "papery"]);
    }
    if q.has(DefectKind::Scorching) {
        notes.push("burnt, ashy edges");
    }
    if q.has(DefectKind::Flick) {
        notes.push("rough finish");
    }
    if q.defects.is_empty() && q.development >= GOOD_ENOUGH && q.smooth_ror >= GOOD_ENOUGH {
        notes.extend(["sweet", "clean", "long finish"]);
    }
    notes
}

/// One line on what to change, from the component that lost the most points.
pub fn advice(q: &QualityReport) -> String {
    let losses = [
        // On a tie the earlier entry wins: development before colour (a pale roast that
        // was dropped too early is a development problem first).
        (1, W_DEVELOPMENT * (1.0 - q.development)),
        (0, W_COLOUR * (1.0 - q.colour)),
        (2, W_SMOOTH * (1.0 - q.smooth_ror)),
        (3, W_SCORCH * (1.0 - q.no_scorch)),
    ];
    if [q.colour, q.development, q.smooth_ror, q.no_scorch]
        .iter()
        .all(|c| *c >= GOOD_ENOUGH)
    {
        return "Nothing to change: repeat this roast.".to_string();
    }
    let (which, _) = losses.iter().fold(
        (0, 0.0f32),
        |best, &(i, l)| if l > best.1 { (i, l) } else { best },
    );
    match which {
        0 if q.progress < q.brief_colour => {
            "Roast a little darker: drop later, once the beans are browner.".to_string()
        }
        0 => "Roast a little lighter: drop earlier, before the beans get this dark.".to_string(),
        1 if q.first_crack.is_none() => {
            "Add heat earlier so first crack arrives before you drop.".to_string()
        }
        1 if q.development_ratio < q.brief_dtr.0 => {
            "Give the beans more time after first crack: drop a little later, or lower the gas so the finish is gentler.".to_string()
        }
        1 => "Too long after first crack: drop sooner.".to_string(),
        2 if q.has(DefectKind::Baked) => {
            "Hold the gas until first crack: do not cut it in the middle of the roast.".to_string()
        }
        2 => "Keep the gas steady late in the roast: no late spikes.".to_string(),
        _ => "Charge cooler, or open the airflow earlier, so the drum stays under scorching heat.".to_string(),
    }
}

/// Score, notes and the "what to change" line for one roasted batch of `lot`.
pub fn cupping(lot: &Lot, q: &QualityReport) -> CupResult {
    CupResult {
        score: cup_score(lot, q.total),
        notes: tasting_notes(lot, q),
        advice: advice(q),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::brief::SLICE_BRIEF;
    use crate::game::lot::{BRAZIL, COLOMBIA};
    use crate::game::thermal::Recipe;

    fn auto() -> Recipe {
        Recipe::default_auto()
    }
    fn q(r: &Recipe, secs: f32) -> QualityReport {
        roast_quality(&r.run(&COLOMBIA, secs), &COLOMBIA, &SLICE_BRIEF)
    }
    fn map_gas(r: &Recipe, f: impl Fn(f32, f32) -> f32) -> Recipe {
        Recipe {
            gas: r.gas.iter().map(|&(t, g)| (t, f(t, g))).collect(),
            ..r.clone()
        }
    }
    /// A 60 s gas dip at 210 s, then 15 points more gas to catch up; dropped at 8:40.
    fn baked() -> Recipe {
        map_gas(&auto(), |t, g| match t {
            210.0 => 0.0,
            270.0.. => g + 15.0,
            _ => g,
        })
    }
    fn scorched() -> Recipe {
        Recipe {
            charge_temp: 250.0,
            air: vec![(0.0, 10.0)],
            ..auto()
        }
    }
    /// Gas up to 80% for 30 s late in the roast.
    fn flicked() -> Recipe {
        map_gas(&auto(), |t, g| {
            if (450.0..=480.0).contains(&t) {
                80.0
            } else {
                g
            }
        })
    }
    /// Drops 5 s after first crack.
    fn under_secs() -> f32 {
        auto().run(&COLOMBIA, 540.0).first_crack_time().unwrap() + 5.0
    }

    #[test]
    fn default_auto_scores_well_with_no_defects() {
        let r = q(&auto(), 540.0);
        assert!(r.defects.is_empty(), "{:?}", r.defects);
        assert!(r.total > 0.85, "{r:?}");
        assert!(!r.capped);
        let c = cupping(&COLOMBIA, &r);
        assert!(c.score > 82.0, "{}", c.score);
    }

    #[test]
    fn weights_sum_to_one() {
        assert!((W_COLOUR + W_DEVELOPMENT + W_SMOOTH + W_SCORCH - 1.0).abs() < 1e-6);
    }

    #[test]
    fn gas_cut_flags_baked_at_roughly_the_right_time() {
        let r = q(&baked(), 520.0);
        let d = r.defect(DefectKind::Baked).expect("baked");
        let t = d.time.unwrap();
        // The dip bottoms out at 210 s; the smoothed RoR falls through the limit a little later.
        assert!((215.0..=260.0).contains(&t), "crash at {t}");
        assert!(d.reason.starts_with("RoR crashed at 3:"), "{}", d.reason);
        assert!(r.smooth_ror < 0.5, "{}", r.smooth_ror);
        assert!(!r.has(DefectKind::Scorching));
        // Good colour and development, but the cap holds the total at 0.6.
        assert!(r.colour > 0.9 && r.development > 0.9);
        assert!(r.capped && (r.total - DEFECT_CAP).abs() < 1e-6, "{r:?}");
        assert!(r.uncapped > DEFECT_CAP);
    }

    #[test]
    fn dropping_right_after_first_crack_is_underdeveloped() {
        let r = q(&auto(), under_secs());
        let d = r
            .defect(DefectKind::Underdeveloped)
            .expect("underdeveloped");
        assert!(d.reason.contains("development"), "{}", d.reason);
        assert!(r.development_ratio < UNDER_DTR);
        // This pale roast is already under the cap, so the cap changes nothing.
        assert!(r.total <= DEFECT_CAP && !r.capped, "{r:?}");
    }

    #[test]
    fn dropping_before_first_crack_is_underdeveloped_too() {
        let r = q(&auto(), 360.0);
        let d = r.defect(DefectKind::Underdeveloped).unwrap();
        assert!(d.reason.contains("before first crack"), "{}", d.reason);
        assert_eq!(r.development, 0.0);
    }

    #[test]
    fn hot_charge_with_low_airflow_scorches() {
        let r = q(&scorched(), 420.0);
        let d = r.defect(DefectKind::Scorching).expect("scorching");
        assert!(d.time.unwrap() < 400.0);
        assert!(r.no_scorch < 0.7, "{}", r.no_scorch);
        assert!(!r.has(DefectKind::Baked));
        // Scorching alone does not cap.
        assert!(!r.has(DefectKind::Underdeveloped));
    }

    #[test]
    fn late_gas_spike_flicks() {
        let r = q(&flicked(), 540.0);
        let d = r.defect(DefectKind::Flick).expect("flick");
        assert!((450.0..=520.0).contains(&d.time.unwrap()), "{:?}", d.time);
        assert!(r.smooth_ror < 0.8, "{}", r.smooth_ror);
        assert!(!r.has(DefectKind::Baked));
        assert!(!r.capped, "flick alone is not capped");
    }

    #[test]
    fn the_cap_only_applies_when_it_lowers_the_total() {
        // Already-low quality is left as it is.
        let r = q(&auto(), 200.0);
        assert!(r.has(DefectKind::Underdeveloped));
        assert!(r.total <= DEFECT_CAP);
        if r.uncapped <= DEFECT_CAP {
            assert!(!r.capped);
            assert_eq!(r.total, r.uncapped);
        }
    }

    #[test]
    fn components_stay_in_range_for_odd_inputs() {
        let empty = roast_quality(
            &crate::game::thermal::ThermalModel::cold(),
            &COLOMBIA,
            &SLICE_BRIEF,
        );
        for v in [
            empty.colour,
            empty.development,
            empty.smooth_ror,
            empty.no_scorch,
            empty.total,
        ] {
            assert!((0.0..=1.0).contains(&v), "{empty:?}");
        }
        assert!(empty.has(DefectKind::Underdeveloped));
    }

    /// +-0.4 °C of deterministic pseudo-random probe noise: up to 48 °C/min from one
    /// sample to the next.
    fn add_noise(curve: &mut [CurveSample]) {
        let mut x = 12345u32;
        for s in curve.iter_mut() {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            s.bt += ((x >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.8;
        }
    }

    #[test]
    fn noise_does_not_create_a_crash_or_a_flick() {
        let m = auto().run(&COLOMBIA, 540.0);
        let mut curve = m.curve().to_vec();
        add_noise(&mut curve);
        let ror = ror_series(&curve, ROR_HALF_WINDOW);
        let from = m.turning_point().unwrap().0 + CRASH_GRACE;
        assert!(find_crash(&curve, &ror, from).0.is_none());
        assert!(find_flick(&curve, &ror, 540.0, 0.0).0.is_none());
    }

    #[test]
    fn noise_does_not_hide_a_crash() {
        let m = baked().run(&COLOMBIA, 540.0);
        let mut curve = m.curve().to_vec();
        add_noise(&mut curve);
        let ror = ror_series(&curve, ROR_HALF_WINDOW);
        let from = m.turning_point().unwrap().0 + CRASH_GRACE;
        let t = find_crash(&curve, &ror, from).0.expect("crash");
        assert!((215.0..=260.0).contains(&t), "{t}");
    }

    #[test]
    fn time_format() {
        assert_eq!(fmt_time(370.0), "6:10");
        assert_eq!(fmt_time(5.0), "0:05");
        assert_eq!(fmt_time(-3.0), "0:00");
    }

    #[test]
    fn cup_score_of_a_perfect_roast_is_the_green_score() {
        assert_eq!(cup_score(&COLOMBIA, 1.0), COLOMBIA.green_score);
        assert_eq!(cup_score(&BRAZIL, 1.0), BRAZIL.green_score);
        assert_eq!(cup_score(&COLOMBIA, 0.0), COLOMBIA.green_score - 8.0);
        assert_eq!(cup_score(&COLOMBIA, 0.5), COLOMBIA.green_score - 4.0);
        // Out-of-range quality is clamped.
        assert_eq!(cup_score(&COLOMBIA, 2.0), COLOMBIA.green_score);
    }

    #[test]
    fn a_flubbed_roast_loses_points() {
        let good = cupping(&COLOMBIA, &q(&auto(), 540.0)).score;
        let bad = cupping(&COLOMBIA, &q(&baked(), 520.0)).score;
        assert!(good - bad > 1.5, "{good} {bad}");
        assert!(bad >= COLOMBIA.green_score - 8.0);
    }

    #[test]
    fn notes_follow_the_table() {
        let good = cupping(&COLOMBIA, &q(&auto(), 540.0));
        assert_eq!(good.notes[0], "caramel and nut");
        let b = q(&auto(), 540.0);
        assert_eq!(tasting_notes(&BRAZIL, &b)[0], "cocoa");
        let under = cupping(&COLOMBIA, &q(&auto(), under_secs()));
        assert!(under.notes.contains(&"grassy") && under.notes.contains(&"sour"));
        let baked = cupping(&COLOMBIA, &q(&baked(), 520.0));
        assert!(baked.notes.contains(&"flat") && baked.notes.contains(&"papery"));
        let scorch = cupping(&COLOMBIA, &q(&scorched(), 420.0));
        assert!(scorch.notes.contains(&"burnt, ashy edges"));
        // The good words need high development and a clean, smooth roast.
        let mut clean = q(&auto(), 540.0);
        clean.development = 1.0;
        clean.smooth_ror = 1.0;
        assert!(tasting_notes(&COLOMBIA, &clean).contains(&"sweet"));
        assert!(!baked.notes.contains(&"sweet"));
    }

    #[test]
    fn roast_level_picks_the_family() {
        let mut r = q(&auto(), 540.0);
        r.level = RoastLevel::Light;
        assert_eq!(tasting_notes(&COLOMBIA, &r)[0], "citrus and floral");
        r.level = RoastLevel::Dark;
        assert_eq!(tasting_notes(&COLOMBIA, &r)[0], "dark chocolate, smoky");
        assert_eq!(roast_level(0.3), RoastLevel::Light);
        assert_eq!(roast_level(0.85), RoastLevel::Medium);
        assert_eq!(roast_level(1.0), RoastLevel::Dark);
    }

    #[test]
    fn advice_names_the_biggest_loss() {
        let a = |r: &Recipe, s: f32| cupping(&COLOMBIA, &q(r, s)).advice;
        assert!(
            a(&baked(), 520.0).contains("Hold the gas"),
            "{}",
            a(&baked(), 520.0)
        );
        assert!(
            a(&flicked(), 540.0).contains("late spikes"),
            "{}",
            a(&flicked(), 540.0)
        );
        assert!(
            a(&scorched(), 420.0).contains("Charge cooler"),
            "{}",
            a(&scorched(), 420.0)
        );
        let under = a(&auto(), under_secs());
        assert!(under.contains("after first crack"), "{under}");
        assert!(a(&auto(), 360.0).contains("first crack arrives"));
    }

    #[test]
    fn advice_says_repeat_when_nothing_lost() {
        let mut r = q(&auto(), 540.0);
        r.colour = 1.0;
        r.development = 1.0;
        r.smooth_ror = 1.0;
        r.no_scorch = 1.0;
        assert!(advice(&r).contains("repeat"));
    }

    #[test]
    fn dark_roast_advises_lighter() {
        let mut r = q(&auto(), 540.0);
        r.progress = 1.0;
        r.colour = 0.2;
        r.development = 1.0;
        assert!(advice(&r).contains("lighter"));
    }

    /// Prints the proof table: `cargo test print_scenarios -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_scenarios() {
        let rows: [(&str, Recipe, f32); 5] = [
            ("good", auto(), 540.0),
            ("baked", baked(), 520.0),
            ("underdeveloped", auto(), under_secs()),
            ("scorched", scorched(), 420.0),
            ("flick", flicked(), 540.0),
        ];
        for (name, r, secs) in rows {
            let m = r.run(&COLOMBIA, secs);
            let rep = roast_quality(&m, &COLOMBIA, &SLICE_BRIEF);
            let c = cupping(&COLOMBIA, &rep);
            if name == "baked" {
                let ror = ror_series(m.curve(), ROR_HALF_WINDOW);
                for (c, r) in m.curve().iter().zip(ror) {
                    println!("CURVE|{}|{:.1}|{:.1}|{:.1}", c.t, c.bt, c.et, r);
                }
            }
            let defects: Vec<_> = rep.defects.iter().map(|d| d.reason.clone()).collect();
            println!(
                "ROW|{name}|{:.2}|{:.2}|{:.2}|{:.2}|{:.2}|{}|{:.2}|{:?}|{:.1}|{}|{}",
                rep.colour,
                rep.development,
                rep.smooth_ror,
                rep.no_scorch,
                rep.total,
                rep.capped,
                rep.development_ratio,
                defects,
                c.score,
                c.notes.join(", "),
                c.advice
            );
        }
    }
}
