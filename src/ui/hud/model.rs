//! The roast HUD as plain data (no ECS): where it sits, when it shows, how roast
//! seconds and temperatures map to pixels, how a long curve is thinned, the ghost
//! target, the live warnings and the development readout.
//!
//! Warnings come from [`roast_quality`], the same detection the final report uses; no
//! threshold is repeated here.

use crate::game::quality::Defect;
use crate::game::quality::{ROR_HALF_WINDOW, flick_late, fmt_time};
use crate::game::thermal::SAMPLE_INTERVAL;
use crate::game::{Brief, CurveSample, DefectKind, Lot, Recipe, ThermalModel, roast_quality};
use crate::roaster::{CameraMode, RoastCycle, RoastPhase, Station};
use bevy::math::{Rect, Vec2};
use bevy::prelude::Resource;

// ------------------------------------------------------------------ visibility

/// The two switches behind the HUD.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoastHud {
    /// The settings row "Roast graph": off hides it everywhere.
    pub enabled: bool,
    /// Asked for in Photo mode (off at start, so the demo and bench runs are as before).
    pub photo: bool,
}

impl Default for RoastHud {
    fn default() -> Self {
        Self {
            enabled: true,
            photo: false,
        }
    }
}

impl RoastHud {
    /// `COFFEEVISUAL_HUD`: `0` starts with the graph switched off, `photo` starts with
    /// it asked for in Photo mode; anything else is the default.
    pub fn parse(raw: Option<&str>) -> Self {
        let mut hud = Self::default();
        match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("0" | "off") => hud.enabled = false,
            Some("photo") => hud.photo = true,
            _ => {}
        }
        hud
    }

    /// Whether the HUD shows with the camera in `mode` (`flying`: during a fly-over).
    pub fn visible(self, mode: CameraMode, flying: bool) -> bool {
        self.enabled
            && !flying
            && match mode {
                CameraMode::Station(s) => s == Station::Roast,
                CameraMode::Photo => self.photo,
            }
    }

    /// Whether the `M` key and its button do anything with the camera in `mode`.
    pub fn can_toggle(mode: CameraMode) -> bool {
        matches!(
            mode,
            CameraMode::Photo | CameraMode::Station(Station::Roast)
        )
    }

    /// `M`: at the Roast station it flips the setting, in Photo mode it asks for the
    /// graph or puts it away (switching the setting on if it was off). Elsewhere nothing.
    pub fn toggle(&mut self, mode: CameraMode) {
        match mode {
            CameraMode::Station(Station::Roast) => self.enabled = !self.enabled,
            CameraMode::Photo => {
                if self.enabled && self.photo {
                    self.photo = false;
                } else {
                    self.enabled = true;
                    self.photo = true;
                }
            }
            CameraMode::Station(_) => {}
        }
    }
}

// ------------------------------------------------------------------ layout

/// Distance of the panel from the top of the screen: under the progress strip.
pub const TOP: f32 = 116.0;
/// Space kept free at the bottom for the control bar.
pub const BOTTOM: f32 = 155.0;

/// Height of the speed controls above the panel, and the gap between them.
const SPEED_HEIGHT: f32 = 38.0;
const SPEED_GAP: f32 = 4.0;

/// The speed controls' rectangle: the top of the column the panel is in.
pub fn speed_rect(view: Vec2) -> Rect {
    let width = (view.x * 0.275).clamp(330.0, 520.0).round();
    let x = view.x - crate::ui::style::MARGIN - width;
    Rect::new(x, TOP, x + width, TOP + SPEED_HEIGHT)
}

/// The panel's rectangle in logical pixels for a viewport of `view` logical pixels: a
/// column on the right, under the speed controls, clear of the console, drum and trier in
/// the Roast framing (those are in the middle and to the left of it).
pub fn panel_rect(view: Vec2) -> Rect {
    let speed = speed_rect(view);
    let top = speed.max.y + SPEED_GAP;
    let height = (view.y - top - BOTTOM).clamp(376.0, 596.0).round();
    Rect::new(speed.min.x, top, speed.max.x, top + height)
}

/// Width of the temperature labels left of the plots.
pub const GUTTER: f32 = 30.0;
/// Room on the right so the last time label is not cut off.
const PAD_RIGHT: f32 = 10.0;
/// Space above each plot for its title.
const TITLE: f32 = 15.0;
/// Space under the lower plot for the time labels.
const X_LABELS: f32 = 15.0;

/// The two plots inside a graph area of `size` logical pixels: temperatures above,
/// rate of rise below, sharing the time axis.
pub fn panes(size: Vec2) -> (Rect, Rect) {
    let usable = (size.y - 2.0 * TITLE - X_LABELS).max(30.0);
    let temp_h = (usable * 0.66).round();
    let right = (size.x - PAD_RIGHT).max(GUTTER + 10.0);
    let temp = Rect::new(GUTTER, TITLE, right, TITLE + temp_h);
    let top = temp.max.y + TITLE;
    let ror = Rect::new(GUTTER, top, right, top + usable - temp_h);
    (temp, ror)
}

// ------------------------------------------------------------------ axes

/// The time axis covers at least this many roast seconds (the auto roast drops at 540).
pub const MIN_SPAN: f32 = 600.0;
/// ... and grows in steps of this once a roast runs longer.
const SPAN_STEP: f32 = 120.0;
const TEMP_RANGE: (f32, f32) = (50.0, 300.0);
const TEMP_STEP: f32 = 50.0;
/// Rate of rise in °C per minute; readings outside are drawn on the edge.
pub const ROR_RANGE: (f32, f32) = (-5.0, 35.0);

/// What the axes span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    /// Roast seconds at the right edge (the left edge is the charge).
    pub t_max: f32,
    pub temp: (f32, f32),
}

impl Axes {
    /// Axes that hold `curve`. They only grow in whole steps, so they rarely move.
    pub fn fit(curve: &[CurveSample]) -> Self {
        let last = curve.last().map_or(0.0, |s| s.t);
        // Leave a little room ahead of a running roast before stepping.
        let t_max = if last <= MIN_SPAN - 30.0 {
            MIN_SPAN
        } else {
            ((last + 30.0) / SPAN_STEP).ceil() * SPAN_STEP
        };
        let (mut lo, mut hi) = TEMP_RANGE;
        for s in curve {
            while s.bt.min(s.et) < lo && lo > 0.0 {
                lo -= TEMP_STEP;
            }
            while s.bt.max(s.et) > hi && hi < 600.0 {
                hi += TEMP_STEP;
            }
        }
        Self {
            t_max,
            temp: (lo, hi),
        }
    }

    /// Time labels in whole minutes.
    pub fn time_ticks(&self) -> Vec<f32> {
        let step = if self.t_max <= 720.0 { 120.0 } else { 240.0 };
        ticks(0.0, self.t_max, step)
    }

    pub fn temp_ticks(&self) -> Vec<f32> {
        ticks(self.temp.0, self.temp.1, TEMP_STEP)
    }

    pub fn ror_ticks() -> [f32; 4] {
        [0.0, 10.0, 20.0, 30.0]
    }
}

fn ticks(lo: f32, hi: f32, step: f32) -> Vec<f32> {
    let n = ((hi - lo) / step + 1e-3).floor() as usize;
    (0..=n).map(|i| lo + i as f32 * step).collect()
}

/// Pixel x of roast second `t` in `pane`.
pub fn x_of(pane: Rect, axes: &Axes, t: f32) -> f32 {
    pane.min.x + (t / axes.t_max).clamp(0.0, 1.0) * pane.width()
}

/// Pixel y of value `v` in `pane` spanning `range` (low at the bottom), kept inside.
pub fn y_of(pane: Rect, range: (f32, f32), v: f32) -> f32 {
    let f = ((v - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    pane.max.y - f * pane.height()
}

/// Thins a polyline whose x never decreases to about two points per pixel column: the
/// lowest and highest y of each column, in their original order, plus both ends. A
/// narrow spike or dip therefore survives, which plain skipping would lose.
pub fn downsample(points: &[Vec2], column: f32) -> Vec<Vec2> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let column = column.max(1e-3);
    let first = points[0];
    let mut out = vec![first];
    let mut i = 1;
    let end = points.len() - 1;
    while i < end {
        let col = ((points[i].x - first.x) / column).floor();
        let (mut lo, mut hi) = (i, i);
        let mut j = i + 1;
        while j < end && ((points[j].x - first.x) / column).floor() == col {
            if points[j].y < points[lo].y {
                lo = j;
            }
            if points[j].y > points[hi].y {
                hi = j;
            }
            j += 1;
        }
        out.push(points[lo.min(hi)]);
        if lo != hi {
            out.push(points[lo.max(hi)]);
        }
        i = j;
    }
    out.push(points[end]);
    out
}

// ------------------------------------------------------------------ ghost

/// The target: the default auto recipe roasted on `lot` to its drop time.
pub fn ghost(recipe: &Recipe, lot: &Lot) -> ThermalModel {
    recipe.run(lot, planned_secs())
}

/// Roast seconds of the auto recipe's drop.
pub fn planned_secs() -> f32 {
    RoastPhase::Roast.duration().unwrap_or(MIN_SPAN)
}

// ------------------------------------------------------------------ what is shown

/// Which roast the graph holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing roasted yet: only the target.
    #[default]
    Waiting,
    Live,
    /// Dropped; stays up until the next charge.
    Dropped,
    /// Aborted before the drop; stays up until the next charge.
    Aborted,
}

/// Follows the cycle from frame to frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tracker {
    pub status: Status,
    /// The lot of the roast on the graph (the lot in the roaster while waiting).
    pub lot: Option<Lot>,
}

impl Tracker {
    pub fn follow(&mut self, cycle: &RoastCycle) {
        if cycle.phase == RoastPhase::Roast {
            self.status = Status::Live;
            self.lot = Some(cycle.lot);
        } else if self.status == Status::Live {
            self.status = if cycle.phase == RoastPhase::Idle {
                Status::Aborted
            } else {
                Status::Dropped
            };
        } else if !cycle.heat.is_charged() {
            self.status = Status::Waiting;
            self.lot = Some(cycle.lot);
        }
    }
}

// ------------------------------------------------------------------ warnings

/// One line of the defect strip.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub kind: DefectKind,
    /// Roast second it is marked at on the graph.
    pub time: Option<f32>,
    pub text: String,
}

fn words(kind: DefectKind, time: Option<f32>, first_crack: Option<f32>) -> String {
    let at = time.map(fmt_time).unwrap_or_default();
    match kind {
        DefectKind::Scorching => format!("SCORCHING: drum air too hot by {at}"),
        DefectKind::Baked => format!("RoR CRASH at {at}: tastes baked"),
        DefectKind::Flick => format!("FLICK: RoR jumped back up at {at}"),
        DefectKind::Underdeveloped if first_crack.is_none() => {
            "UNDERDEVELOPED: no first crack".to_owned()
        }
        DefectKind::Underdeveloped => "UNDERDEVELOPED: dropped too soon".to_owned(),
        DefectKind::OverRoasted => format!("OVER-ROASTED from {at}: gone too far"),
        DefectKind::OverDeveloped => format!("OVER-DEVELOPED from {at}: too long"),
        DefectKind::Stalled => format!("STALLED: no first crack by {at}"),
    }
}

/// The graph's marks for the defects of a finished roast's report.
pub fn marks(defects: &[Defect], first_crack: Option<f32>) -> Vec<Warning> {
    defects
        .iter()
        .map(|d| Warning {
            kind: d.kind,
            time: d.time,
            text: words(d.kind, d.time, first_crack),
        })
        .collect()
}

/// The warnings for the roast in `model`.
///
/// Once dropped these are exactly the final report's defects. While the roast runs
/// (`live`) they are a cautious subset of what the report would say:
/// - nothing before the turning point (the report only judges the rate of rise from
///   a while after it);
/// - never "underdeveloped" (every roast is, until it has developed);
/// - a crash or flick only once the samples around it can no longer change (the
///   smoothed rate of rise looks [`ROR_HALF_WINDOW`] samples ahead);
/// - a flick only if it is still "late" in a roast of at least the recipe's length
///   (`planned` seconds), because "late" is measured against the drop time;
/// - "stalled" once a crash before it would be known, because the report then blames that.
///   Over-roasted and over-developed cannot be undone: whichever comes first stays.
pub fn warnings(
    model: &ThermalModel,
    lot: &Lot,
    brief: &Brief,
    live: bool,
    planned: f32,
) -> Vec<Warning> {
    let curve = model.curve();
    if curve.is_empty() || (live && model.turning_point().is_none()) {
        return Vec::new();
    }
    let settled = curve.last().map_or(0.0, |s| s.t) - ROR_HALF_WINDOW as f32 * SAMPLE_INTERVAL;
    let late = flick_late(model.elapsed().max(planned));
    roast_quality(model, lot, brief)
        .defects
        .into_iter()
        .filter(|d| {
            let t = d.time.unwrap_or(0.0);
            !live
                || match d.kind {
                    DefectKind::Underdeveloped => false,
                    DefectKind::Scorching | DefectKind::OverRoasted | DefectKind::OverDeveloped => {
                        true
                    }
                    DefectKind::Baked | DefectKind::Stalled => t <= settled,
                    DefectKind::Flick => t <= settled && t >= late,
                }
        })
        .map(|d| Warning {
            kind: d.kind,
            time: d.time,
            text: words(d.kind, d.time, model.first_crack_time()),
        })
        .collect()
}

// ------------------------------------------------------------------ development

/// Where the development ratio sits against the brief.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Waiting,
    Below,
    Inside,
    Above,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Development {
    pub window: Window,
    pub ratio: f32,
    pub text: String,
}

/// Right end of the development bar, as a ratio.
pub const DEV_BAR_MAX: f32 = 0.35;

pub fn development(model: &ThermalModel, brief: &Brief, status: Status) -> Development {
    let target = format!(
        "target {:.0}-{:.0}%",
        brief.dtr_min * 100.0,
        brief.dtr_max * 100.0
    );
    if model.first_crack_time().is_none() || status == Status::Waiting {
        let text = match status {
            Status::Dropped | Status::Aborted => format!("no first crack · {target}"),
            _ => format!("after first crack · {target}"),
        };
        return Development {
            window: Window::Waiting,
            ratio: 0.0,
            text,
        };
    }
    let ratio = model.development_ratio();
    // Compare what is printed, so "15%" never reads "below 15-25%".
    let shown = (ratio * 100.0).round();
    let (window, word) = if shown < (brief.dtr_min * 100.0).round() {
        (Window::Below, "below")
    } else if shown > (brief.dtr_max * 100.0).round() {
        (Window::Above, "ABOVE")
    } else {
        (Window::Inside, "IN")
    };
    Development {
        window,
        ratio,
        text: format!(
            "{} · {shown:.0}% {word} {target}",
            fmt_time(model.development_time())
        ),
    }
}

// ------------------------------------------------------------------ redraw gate

/// The shortest time between two redraws.
pub const MIN_REDRAW_SECS: f32 = 0.1;

/// Lets a redraw through only when what is shown changed, and at most every
/// [`MIN_REDRAW_SECS`]. A change held back is let through on a later call.
#[derive(Debug)]
pub struct Gate<K> {
    shown: Option<K>,
    at: f32,
}

impl<K> Default for Gate<K> {
    fn default() -> Self {
        Self {
            shown: None,
            at: 0.0,
        }
    }
}

impl<K: PartialEq> Gate<K> {
    pub fn due(&mut self, now: f32, key: K) -> bool {
        if self.shown.as_ref() == Some(&key) {
            return false;
        }
        // A millisecond of slack so a 100 ms frame step is not held back by rounding.
        if self.shown.is_some() && now - self.at < MIN_REDRAW_SECS - 0.001 {
            return false;
        }
        self.shown = Some(key);
        self.at = now;
        true
    }

    /// Forgets what was shown (the next call draws at once).
    pub fn reset(&mut self) {
        self.shown = None;
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
