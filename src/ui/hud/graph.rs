//! Paints the roast graph and says where its text goes. Pure: data in, pixels and
//! labels out. Every line differs from the others in more than colour: BT is thick and
//! solid, ET is dashed, the target is faint and dotted, and the rate of rise has a plot
//! of its own. Markers differ in shape and carry words.

use super::model::{self, Axes, ROR_RANGE, Warning};
use super::raster::{Canvas, Rgba, Stroke};
use crate::game::{CurveSample, DefectKind, ThermalModel};
use bevy::math::{Rect, Vec2};

pub const BT: Rgba = [255, 179, 61, 255];
pub const ET: Rgba = [86, 180, 233, 255];
pub const ROR: Rgba = [240, 241, 245, 255];
pub const GHOST: Rgba = [225, 230, 240, 150];
pub const CRACK: Rgba = [226, 140, 190, 255];
pub const DEFECT: Rgba = [240, 110, 40, 255];
const PLOT_BG: Rgba = [0, 0, 0, 70];
const GRID: Rgba = [255, 255, 255, 24];
const AXIS: Rgba = [255, 255, 255, 70];

pub const BT_WIDTH: f32 = 2.6;
pub const ET_STROKE: Stroke = Stroke::Dashed { on: 7.0, off: 4.0 };
pub const GHOST_STROKE: Stroke = Stroke::Dashed { on: 0.5, off: 5.0 };

/// Font size of the graph's labels; Fira Mono advances 0.6 em per character.
pub const LABEL_SIZE: f32 = 10.0;
const CHAR: f32 = LABEL_SIZE * 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Dim,
    Bright,
    Crack,
    Defect,
}

/// A piece of text over the graph, by its top-left corner in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: Vec2,
    pub text: String,
    pub tone: Tone,
}

fn label(x: f32, y: f32, text: impl Into<String>, tone: Tone) -> Label {
    Label {
        at: Vec2::new(x.round(), y.round()),
        text: text.into(),
        tone,
    }
}

fn width_of(text: &str) -> f32 {
    text.chars().count() as f32 * CHAR
}

/// The line of one reading over a curve, thinned to the plot's resolution.
pub fn polyline(
    curve: &[CurveSample],
    from: f32,
    pane: Rect,
    axes: &Axes,
    range: (f32, f32),
    value: impl Fn(&CurveSample) -> f32,
) -> Vec<Vec2> {
    let points: Vec<Vec2> = curve
        .iter()
        .filter(|s| s.t >= from && s.t <= axes.t_max)
        .map(|s| {
            Vec2::new(
                model::x_of(pane, axes, s.t),
                model::y_of(pane, range, value(s)),
            )
        })
        .collect();
    model::downsample(&points, 1.0)
}

/// A roast as the graph draws it: from the running model or from a stored record.
#[derive(Clone, Copy)]
pub struct Trace<'a> {
    pub curve: &'a [CurveSample],
    pub turning_point: Option<(f32, f32)>,
    pub first_crack: Option<f32>,
}

impl<'a> From<&'a ThermalModel> for Trace<'a> {
    fn from(m: &'a ThermalModel) -> Self {
        Self {
            curve: m.curve(),
            turning_point: m.turning_point(),
            first_crack: m.first_crack_time(),
        }
    }
}

/// What goes on the graph.
pub struct Scene<'a> {
    pub axes: Axes,
    /// The roast so far; `None` while nothing has been charged.
    pub roast: Option<Trace<'a>>,
    pub ghost: &'a ThermalModel,
    pub warnings: &'a [Warning],
}

fn sample_at(curve: &[CurveSample], t: f32) -> Option<&CurveSample> {
    let i = curve.partition_point(|s| s.t < t);
    curve.get(i).or_else(|| curve.last())
}

/// Paints `scene` onto `canvas` (`size` logical pixels) and returns its labels.
pub fn paint(canvas: &mut Canvas, size: Vec2, scene: &Scene) -> Vec<Label> {
    let axes = &scene.axes;
    let (temp, ror) = model::panes(size);
    let mut labels = vec![
        label(temp.min.x, temp.min.y - 13.0, "TEMPERATURE °C", Tone::Dim),
        label(
            ror.min.x,
            ror.min.y - 13.0,
            "RATE OF RISE °C/min",
            Tone::Dim,
        ),
    ];

    for pane in [temp, ror] {
        canvas.rect(pane, PLOT_BG);
    }
    // Grid and axis labels.
    let value_label = |labels: &mut Vec<Label>, y: f32, v: f32| {
        let s = format!("{v:.0}");
        let x = temp.min.x - 4.0 - width_of(&s);
        labels.push(label(x, y - 6.0, s, Tone::Dim));
    };
    for v in axes.temp_ticks() {
        let y = model::y_of(temp, axes.temp, v);
        canvas.rect(Rect::new(temp.min.x, y, temp.max.x, y + 1.0), GRID);
        value_label(&mut labels, y, v);
    }
    for v in Axes::ror_ticks() {
        let y = model::y_of(ror, ROR_RANGE, v);
        let ink = if v == 0.0 { AXIS } else { GRID };
        canvas.rect(Rect::new(ror.min.x, y, ror.max.x, y + 1.0), ink);
        value_label(&mut labels, y, v);
    }
    let ticks = axes.time_ticks();
    for (i, t) in ticks.iter().enumerate() {
        for pane in [temp, ror] {
            let x = model::x_of(pane, axes, *t);
            canvas.rect(Rect::new(x, pane.min.y, x + 1.0, pane.max.y), GRID);
        }
        let minutes = format!("{:.0}", t / 60.0);
        let x = model::x_of(ror, axes, *t);
        let s = if i + 1 == ticks.len() {
            format!("{minutes} min")
        } else {
            minutes
        };
        let left = (x - width_of(&s) / 2.0).min(size.x - width_of(&s));
        labels.push(label(left.max(0.0), ror.max.y + 2.0, s, Tone::Dim));
    }
    for pane in [temp, ror] {
        canvas.rect(
            Rect::new(pane.min.x, pane.min.y, pane.min.x + 1.0, pane.max.y),
            AXIS,
        );
        canvas.rect(
            Rect::new(pane.min.x, pane.max.y - 1.0, pane.max.x, pane.max.y),
            AXIS,
        );
    }

    // The target underneath.
    let turn = |m: &ThermalModel| m.turning_point().map(|(t, _)| t);
    let ghost = scene.ghost;
    let line = polyline(ghost.curve(), 0.0, temp, axes, axes.temp, |s| s.bt);
    canvas.line(&line, 2.2, GHOST_STROKE, GHOST);
    if let Some(t) = turn(ghost) {
        let line = polyline(ghost.curve(), t, ror, axes, ROR_RANGE, |s| s.ror);
        canvas.line(&line, 2.2, GHOST_STROKE, GHOST);
    }

    let Some(roast) = scene.roast else {
        return labels;
    };
    let curve = roast.curve;
    let line = polyline(curve, 0.0, temp, axes, axes.temp, |s| s.et);
    canvas.line(&line, 1.5, ET_STROKE, ET);
    let line = polyline(curve, 0.0, temp, axes, axes.temp, |s| s.bt);
    canvas.line(&line, BT_WIDTH, Stroke::Solid, BT);
    // Before the turning point the probe is only catching up with the beans.
    if let Some((t, _)) = roast.turning_point {
        let line = polyline(curve, t, ror, axes, ROR_RANGE, |s| s.ror);
        canvas.line(&line, 1.8, Stroke::Solid, ROR);
    }

    // Turning point: a triangle pointing down at the bottom of the dip.
    if let Some((t, bt)) = roast.turning_point {
        let p = Vec2::new(model::x_of(temp, axes, t), model::y_of(temp, axes.temp, bt));
        canvas.convex(
            &[
                p + Vec2::new(-5.0, -11.0),
                p + Vec2::new(5.0, -11.0),
                p + Vec2::new(0.0, -2.0),
            ],
            ROR,
        );
        let s = format!("TP {}", crate::game::quality::fmt_time(t));
        let y = (p.y + 4.0).min(temp.max.y - 13.0);
        labels.push(label(p.x + 6.0, y, s, Tone::Bright));
    }
    // First crack: a dashed upright through both plots and a diamond on the curve.
    if let Some(t) = roast.first_crack {
        let x = model::x_of(temp, axes, t);
        for pane in [temp, ror] {
            canvas.line(
                &[Vec2::new(x, pane.min.y), Vec2::new(x, pane.max.y)],
                1.2,
                Stroke::Dashed { on: 3.0, off: 3.0 },
                CRACK,
            );
        }
        if let Some(s) = sample_at(curve, t) {
            let p = Vec2::new(x, model::y_of(temp, axes.temp, s.bt));
            canvas.convex(
                &[
                    p + Vec2::new(0.0, -6.0),
                    p + Vec2::new(6.0, 0.0),
                    p + Vec2::new(0.0, 6.0),
                    p + Vec2::new(-6.0, 0.0),
                ],
                CRACK,
            );
        }
        let s = format!("FC {}", crate::game::quality::fmt_time(t));
        let w = width_of(&s);
        let left = if x - w - 4.0 >= temp.min.x {
            x - w - 4.0
        } else {
            x + 4.0
        };
        labels.push(label(left, temp.min.y + 2.0, s, Tone::Crack));
    }
    // Defects: a warning triangle on the rate-of-rise plot where each was found.
    let mut row = 0;
    for w in scene.warnings {
        let Some(t) = w.time else { continue };
        let name = match w.kind {
            DefectKind::Scorching => "! scorch",
            DefectKind::Baked => "! crash",
            DefectKind::Flick => "! flick",
            DefectKind::OverRoasted => "! over-roast",
            DefectKind::OverDeveloped => "! too long",
            DefectKind::Stalled => "! stalled",
            // The strip names it; there is no moment on the curve to point at.
            DefectKind::Underdeveloped => continue,
        };
        let x = model::x_of(ror, axes, t);
        canvas.rect(Rect::new(x, ror.min.y, x + 1.5, ror.max.y), DEFECT);
        canvas.convex(
            &[
                Vec2::new(x, ror.max.y - 11.0),
                Vec2::new(x + 6.0, ror.max.y - 1.0),
                Vec2::new(x - 6.0, ror.max.y - 1.0),
            ],
            DEFECT,
        );
        let wide = width_of(name);
        let left = if x + 4.0 + wide <= ror.max.x {
            x + 4.0
        } else {
            x - 4.0 - wide
        };
        labels.push(label(
            left,
            ror.min.y + 1.0 + row as f32 * 11.0,
            name,
            Tone::Defect,
        ));
        row += 1;
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{COLOMBIA, Recipe};

    const SIZE: Vec2 = Vec2::new(340.0, 240.0);

    fn paint_it(roast: Option<&ThermalModel>, warnings: &[Warning]) -> (Vec<u8>, Vec<Label>) {
        let ghost = model::ghost(&Recipe::default_auto(), &COLOMBIA);
        let axes = Axes::fit(roast.map_or(&[], |r| r.curve()));
        let mut c = Canvas::new(340, 240, 1.0);
        let labels = paint(
            &mut c,
            SIZE,
            &Scene {
                axes,
                roast: roast.map(Trace::from),
                ghost: &ghost,
                warnings,
            },
        );
        (c.into_pixels(), labels)
    }

    fn texts(labels: &[Label]) -> Vec<&str> {
        labels.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn axes_are_labelled_with_units_even_before_a_roast() {
        let (_, labels) = paint_it(None, &[]);
        let t = texts(&labels);
        for want in [
            "TEMPERATURE °C",
            "RATE OF RISE °C/min",
            "0",
            "10 min",
            "300",
            "30",
        ] {
            assert!(t.contains(&want), "missing {want:?} in {t:?}");
        }
        assert!(!t.iter().any(|s| s.starts_with("TP") || s.starts_with("FC")));
    }

    #[test]
    fn a_finished_roast_has_both_markers_and_its_defects() {
        let m = Recipe::default_auto().run(&COLOMBIA, 540.0);
        let warning = Warning {
            kind: DefectKind::Baked,
            time: Some(230.0),
            text: String::new(),
        };
        let (pixels, labels) = paint_it(Some(&m), &[warning]);
        let t = texts(&labels);
        assert!(t.iter().any(|s| s.starts_with("TP 1:")), "{t:?}");
        assert!(t.iter().any(|s| s.starts_with("FC 7:")), "{t:?}");
        assert!(t.contains(&"! crash"));
        assert!(pixels != paint_it(None, &[]).0);
        for l in &labels {
            assert!(
                l.at.x >= 0.0 && l.at.x + width_of(&l.text) <= SIZE.x + 0.5,
                "{l:?} leaves the graph"
            );
            assert!(l.at.y >= 0.0 && l.at.y + LABEL_SIZE <= SIZE.y, "{l:?}");
        }
    }

    #[test]
    fn lines_differ_in_pattern_not_only_colour() {
        assert!(matches!(ET_STROKE, Stroke::Dashed { .. }));
        assert!(matches!(GHOST_STROKE, Stroke::Dashed { .. }));
        assert_ne!(ET_STROKE, GHOST_STROKE);
        assert!(GHOST[3] < 160, "the target is faint");
    }

    #[test]
    fn a_long_curve_is_thinned_to_the_plot() {
        let m = Recipe::default_auto().run(&COLOMBIA, 1_200.0);
        let (temp, _) = model::panes(SIZE);
        let axes = Axes::fit(m.curve());
        let line = polyline(m.curve(), 0.0, temp, &axes, axes.temp, |s| s.bt);
        assert!(m.curve().len() > 1_100);
        assert!(
            line.len() <= 2 * temp.width() as usize + 4,
            "{}",
            line.len()
        );
    }
}
