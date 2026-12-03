//! A tiny CPU painter for the roast graph: rectangles, anti-aliased solid, dashed and
//! dotted polylines and two marker shapes into an RGBA8 buffer. Coordinates are
//! logical pixels; `scale` physical pixels per logical one keeps lines crisp on a
//! retina screen. Bevy's UI has no polyline, and a graph made of one node per segment
//! would be thousands of entities; this is one texture, rewritten at most 10 times a
//! second.

use bevy::math::{Rect, Vec2};

/// Straight-alpha sRGB colour.
pub type Rgba = [u8; 4];

/// Line pattern, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Solid,
    Dashed { on: f32, off: f32 },
}

pub struct Canvas {
    width: usize,
    height: usize,
    scale: f32,
    pixels: Vec<u8>,
    /// Coverage of the shape being drawn, so overlapping segments do not blend twice.
    mask: Vec<f32>,
}

impl Canvas {
    /// A transparent canvas of `width` x `height` physical pixels.
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        let (width, height) = (width.max(1) as usize, height.max(1) as usize);
        Self {
            width,
            height,
            scale: scale.max(0.1),
            pixels: vec![0; width * height * 4],
            mask: vec![0.0; width * height],
        }
    }

    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    #[cfg(test)]
    pub fn pixel(&self, x: usize, y: usize) -> Rgba {
        let i = (y * self.width + x) * 4;
        [0, 1, 2, 3].map(|k| self.pixels[i + k])
    }

    /// Blends `colour` over pixel `i` at `coverage`.
    fn blend(&mut self, i: usize, colour: Rgba, coverage: f32) {
        let a = coverage * colour[3] as f32 / 255.0;
        if a <= 0.0 {
            return;
        }
        let p = &mut self.pixels[i * 4..i * 4 + 4];
        let under = p[3] as f32 / 255.0 * (1.0 - a);
        let out = a + under;
        for k in 0..3 {
            p[k] = ((colour[k] as f32 * a + p[k] as f32 * under) / out).round() as u8;
        }
        p[3] = (out * 255.0).round() as u8;
    }

    /// Fills a rectangle (snapped to whole pixels, at least one wide and tall).
    pub fn rect(&mut self, r: Rect, colour: Rgba) {
        let s = self.scale;
        let x0 = (r.min.x * s).round().max(0.0) as usize;
        let y0 = (r.min.y * s).round().max(0.0) as usize;
        let x1 = ((r.max.x * s).round() as usize).max(x0 + 1).min(self.width);
        let y1 = ((r.max.y * s).round() as usize)
            .max(y0 + 1)
            .min(self.height);
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(y * self.width + x, colour, 1.0);
            }
        }
    }

    /// The pixel box around `a` and `b` grown by `pad` (all in physical pixels).
    fn bounds(&self, a: Vec2, b: Vec2, pad: f32) -> (usize, usize, usize, usize) {
        let lo = a.min(b) - Vec2::splat(pad);
        let hi = a.max(b) + Vec2::splat(pad);
        (
            lo.x.floor().max(0.0) as usize,
            lo.y.floor().max(0.0) as usize,
            (hi.x.ceil().max(0.0) as usize).min(self.width),
            (hi.y.ceil().max(0.0) as usize).min(self.height),
        )
    }

    /// Draws a polyline `width` logical pixels thick with round ends.
    pub fn line(&mut self, points: &[Vec2], width: f32, stroke: Stroke, colour: Rgba) {
        let segments: Vec<(Vec2, Vec2)> = match stroke {
            Stroke::Solid => points.windows(2).map(|w| (w[0], w[1])).collect(),
            Stroke::Dashed { on, off } => dashes(points, on, off),
        };
        let r = width * self.scale / 2.0;
        let mut touched: Option<(usize, usize, usize, usize)> = None;
        for (a, b) in segments {
            let (a, b) = (a * self.scale, b * self.scale);
            let (x0, y0, x1, y1) = self.bounds(a, b, r + 1.0);
            let d = b - a;
            let len2 = d.length_squared();
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let t = if len2 > 0.0 {
                        ((p - a).dot(d) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let cover = (r + 0.5 - p.distance(a + d * t)).clamp(0.0, 1.0);
                    let m = &mut self.mask[y * self.width + x];
                    *m = m.max(cover);
                }
            }
            if x0 < x1 && y0 < y1 {
                touched = Some(touched.map_or((x0, y0, x1, y1), |t| {
                    (t.0.min(x0), t.1.min(y0), t.2.max(x1), t.3.max(y1))
                }));
            }
        }
        self.flush(touched, colour);
    }

    fn flush(&mut self, touched: Option<(usize, usize, usize, usize)>, colour: Rgba) {
        let Some((x0, y0, x1, y1)) = touched else {
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * self.width + x;
                let cover = std::mem::take(&mut self.mask[i]);
                self.blend(i, colour, cover);
            }
        }
    }

    /// A filled convex shape given by its corners (either winding).
    pub fn convex(&mut self, corners: &[Vec2], colour: Rgba) {
        if corners.len() < 3 {
            return;
        }
        let pts: Vec<Vec2> = corners.iter().map(|c| *c * self.scale).collect();
        let centre = pts.iter().sum::<Vec2>() / pts.len() as f32;
        let (lo, hi) = pts
            .iter()
            .fold((pts[0], pts[0]), |(l, h), p| (l.min(*p), h.max(*p)));
        let (x0, y0, x1, y1) = self.bounds(lo, hi, 1.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                // Smallest signed distance to an edge, positive toward the centre.
                let mut inside = f32::MAX;
                for k in 0..pts.len() {
                    let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                    let mut n = (b - a).perp().normalize_or_zero();
                    if n.dot(centre - a) < 0.0 {
                        n = -n;
                    }
                    inside = inside.min(n.dot(p - a));
                }
                self.blend(y * self.width + x, colour, (inside + 0.5).clamp(0.0, 1.0));
            }
        }
    }
}

/// Cuts a polyline into its "on" pieces; the pattern runs along the whole length, so
/// it does not restart at each point.
pub fn dashes(points: &[Vec2], on: f32, off: f32) -> Vec<(Vec2, Vec2)> {
    let (on, off) = (on.max(0.1), off.max(0.1));
    let period = on + off;
    let mut out = Vec::new();
    let mut phase = 0.0;
    for w in points.windows(2) {
        let len = w[0].distance(w[1]);
        let mut done = 0.0;
        while len - done > 1e-4 {
            let (drawing, left) = if phase < on {
                (true, on - phase)
            } else {
                (false, period - phase)
            };
            let step = left.min(len - done).max(1e-4);
            if drawing {
                out.push((
                    w[0].lerp(w[1], done / len),
                    w[0].lerp(w[1], (done + step) / len),
                ));
            }
            done += step;
            phase += step;
            if phase >= period - 1e-4 {
                phase = 0.0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba = [255; 4];

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn a_line_covers_its_path_and_nothing_far_from_it() {
        let mut c = Canvas::new(40, 20, 1.0);
        c.line(&[v(2.0, 10.5), v(38.0, 10.5)], 2.0, Stroke::Solid, WHITE);
        assert_eq!(c.pixel(20, 10)[3], 255);
        assert_eq!(c.pixel(20, 2)[3], 0);
    }

    #[test]
    fn a_translucent_polyline_does_not_darken_at_its_joints() {
        let mut c = Canvas::new(40, 20, 1.0);
        let half = [255, 255, 255, 100];
        c.line(
            &[v(2.0, 10.5), v(20.0, 10.5), v(38.0, 10.5)],
            3.0,
            Stroke::Solid,
            half,
        );
        assert_eq!(c.pixel(20, 10)[3], c.pixel(10, 10)[3]);
    }

    #[test]
    fn scale_multiplies_positions() {
        let mut c = Canvas::new(80, 40, 2.0);
        c.rect(Rect::new(10.0, 5.0, 12.0, 7.0), WHITE);
        assert_eq!(c.pixel(21, 11)[3], 255);
        assert_eq!(c.pixel(11, 6)[3], 0);
    }

    #[test]
    fn dashes_leave_gaps_across_points() {
        let pts: Vec<Vec2> = (0..=100).map(|i| v(i as f32, 0.0)).collect();
        let d = dashes(&pts, 6.0, 4.0);
        let drawn: f32 = d.iter().map(|(a, b)| a.distance(*b)).sum();
        assert!((drawn - 60.0).abs() < 0.5, "{drawn}");
        assert!(d.iter().all(|(a, b)| (a.x % 10.0) <= 6.01 && b.x <= 100.01));
        let mut c = Canvas::new(120, 10, 1.0);
        c.line(
            &[v(0.0, 5.0), v(100.0, 5.0)],
            1.0,
            Stroke::Dashed { on: 6.0, off: 4.0 },
            WHITE,
        );
        assert!(c.pixel(3, 5)[3] > 0);
        assert_eq!(c.pixel(8, 5)[3], 0, "gap");
    }

    #[test]
    fn convex_fills_inside_only_and_off_canvas_shapes_are_safe() {
        let mut c = Canvas::new(20, 20, 1.0);
        c.convex(&[v(2.0, 2.0), v(18.0, 2.0), v(10.0, 18.0)], WHITE);
        assert_eq!(c.pixel(10, 6)[3], 255);
        assert_eq!(c.pixel(2, 16)[3], 0);
        c.convex(&[v(-50.0, -50.0), v(-40.0, -50.0), v(-45.0, -40.0)], WHITE);
        c.line(&[v(-9.0, -9.0), v(90.0, 90.0)], 2.0, Stroke::Solid, WHITE);
        c.rect(Rect::new(-5.0, 30.0, 40.0, 50.0), WHITE);
    }
}
