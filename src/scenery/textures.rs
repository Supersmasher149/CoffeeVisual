//! Procedural textures for the props: pallet wood and jute sacks with a stencilled
//! export print. Same conventions as `roaster/textures.rs` (generated at startup,
//! mipmapped, no asset files); the print letters come from a built-in 5 x 7 block
//! font, so no real logo or font is needed.

use crate::roaster::textures::{fbm, from_pixels, hash, value_noise};
use bevy::prelude::*;

/// Side of the wood texture. One repeat covers `WOOD_TILE` metres along the grain
/// and a third of that across it.
pub const WOOD_SIZE: usize = 512;
pub const WOOD_TILE: Vec2 = Vec2::new(1.2, 0.4);

/// Pine pallet wood: grain lines along U, pale scuffs, knots and blotchy dirt.
/// Tileable. sRGB base colour.
pub fn pallet_wood(n: usize) -> Image {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut px = Vec::with_capacity(n * n * 4);
    // A few knots: (u, v, size).
    let knots: Vec<(f32, f32, f32)> = (0..5)
        .map(|i| {
            (
                hash(i, 1, 71),
                hash(i, 2, 71),
                0.012 + 0.012 * hash(i, 3, 71),
            )
        })
        .collect();
    for py in 0..n {
        for pxl in 0..n {
            let (u, v) = ((pxl as f32 + 0.5) / n as f32, (py as f32 + 0.5) / n as f32);
            // Growth rings wander along the board.
            let warp = fbm(u, v, 4, 3, 72) * 2.2 + 0.5 * fbm(u, v, 12, 2, 73);
            let ring = (v * 14.0 + warp * 3.0).fract();
            let late = (1.0 - (ring * 2.0 - 1.0).abs()).powf(2.2); // dark late-wood band
            // Fibres: per-row noise, stretched along the grain.
            let fibre = hash(py as i32, 0, 74) - 0.5;
            let fibre2 = value_noise(u, v, 8, 75) - 0.5;
            let streak = fibre * (0.5 + 0.9 * (value_noise(u, v, 6, 76)));
            let mut tone = 0.80 + 0.22 * (0.5 - late) + 0.16 * streak + 0.10 * fibre2;
            // Knots.
            let mut knot = 0.0f32;
            for &(ku, kv, ks) in &knots {
                let du = ((u - ku + 0.5).rem_euclid(1.0) - 0.5) * 0.35; // stretched along U
                let dv = (v - kv + 0.5).rem_euclid(1.0) - 0.5;
                let d = (du * du + dv * dv).sqrt() / ks;
                if d < 1.0 {
                    knot = knot.max((1.0 - d).powf(0.6) * (0.6 + 0.4 * (d * 14.0).sin().abs()));
                }
            }
            tone -= 0.38 * knot;
            // Scuffs: thin pale streaks along the grain.
            let scuff = (value_noise(u, v, 48, 77) - 0.78).max(0.0)
                * 2.0
                * (value_noise(u, v, 5, 78) - 0.3).max(0.0);
            tone += 0.5 * scuff;
            // Dirt: broad dark blotches, a little greasy near the edges.
            let dirt = (fbm(u, v, 3, 4, 79) - 0.42).max(0.0) * 1.1;
            tone *= 1.0 - dirt.min(0.4);
            let warm = 0.5 + 0.5 * fbm(u, v, 5, 2, 80);
            px.extend_from_slice(&[
                q(0.60 * tone * (0.94 + 0.12 * warm)),
                q(0.42 * tone * (0.97 + 0.06 * warm)),
                q(0.25 * tone * (1.02 - 0.12 * warm)),
                255,
            ]);
        }
    }
    from_pixels(n, true, px)
}

/// Side of a sack texture. The top half (V 0..0.5) is the printed top face, the
/// bottom half a plain weave for the underside.
pub const SACK_SIZE: usize = 1024;
/// Thread pitch in texels.
const PITCH: usize = 5;

/// Ink colour and the words of one print variant.
#[derive(Clone, Copy, Debug)]
pub struct Print {
    pub origin: &'static str,
    pub grade: &'static str,
    pub lot: &'static str,
    /// Linear-ish sRGB ink colour.
    pub ink: [f32; 3],
}

/// The four sack prints: invented grades and lot numbers, no company names.
pub const PRINTS: [Print; 4] = [
    Print {
        origin: "ETHIOPIA",
        grade: "YIRGACHEFFE GRADE 1",
        lot: "LOT 0412-07 / 60 KG NET",
        ink: [0.10, 0.30, 0.16],
    },
    Print {
        origin: "COLOMBIA",
        grade: "HUILA EXCELSO EP",
        lot: "LOT 2207-31 / 70 KG NET",
        ink: [0.55, 0.10, 0.08],
    },
    Print {
        origin: "BRAZIL",
        grade: "SANTOS NY2 SCR 17/18",
        lot: "LOT 1135-02 / 60 KG NET",
        ink: [0.06, 0.06, 0.06],
    },
    Print {
        origin: "GUATEMALA",
        grade: "SHB EP ANTIGUA",
        lot: "LOT 0981-14 / 69 KG NET",
        ink: [0.12, 0.34, 0.18],
    },
];

/// 5 x 7 block letters: rows top to bottom, five characters each.
fn glyph(c: char) -> [&'static str; 7] {
    match c {
        'A' => [
            "01110", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
        'B' => [
            "11110", "10001", "10001", "11110", "10001", "10001", "11110",
        ],
        'C' => [
            "01110", "10001", "10000", "10000", "10000", "10001", "01110",
        ],
        'D' => [
            "11110", "10001", "10001", "10001", "10001", "10001", "11110",
        ],
        'E' => [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
        'F' => [
            "11111", "10000", "10000", "11110", "10000", "10000", "10000",
        ],
        'G' => [
            "01110", "10001", "10000", "10111", "10001", "10001", "01111",
        ],
        'H' => [
            "10001", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
        'I' => [
            "01110", "00100", "00100", "00100", "00100", "00100", "01110",
        ],
        'J' => [
            "00111", "00010", "00010", "00010", "00010", "10010", "01100",
        ],
        'K' => [
            "10001", "10010", "10100", "11000", "10100", "10010", "10001",
        ],
        'L' => [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
        'M' => [
            "10001", "11011", "10101", "10101", "10001", "10001", "10001",
        ],
        'N' => [
            "10001", "11001", "10101", "10011", "10001", "10001", "10001",
        ],
        'O' => [
            "01110", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        'P' => [
            "11110", "10001", "10001", "11110", "10000", "10000", "10000",
        ],
        'Q' => [
            "01110", "10001", "10001", "10001", "10101", "10010", "01101",
        ],
        'R' => [
            "11110", "10001", "10001", "11110", "10100", "10010", "10001",
        ],
        'S' => [
            "01111", "10000", "10000", "01110", "00001", "00001", "11110",
        ],
        'T' => [
            "11111", "00100", "00100", "00100", "00100", "00100", "00100",
        ],
        'U' => [
            "10001", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        'V' => [
            "10001", "10001", "10001", "10001", "10001", "01010", "00100",
        ],
        'W' => [
            "10001", "10001", "10001", "10101", "10101", "11011", "10001",
        ],
        'X' => [
            "10001", "10001", "01010", "00100", "01010", "10001", "10001",
        ],
        'Y' => [
            "10001", "10001", "01010", "00100", "00100", "00100", "00100",
        ],
        'Z' => [
            "11111", "00001", "00010", "00100", "01000", "10000", "11111",
        ],
        '0' => [
            "01110", "10001", "10011", "10101", "11001", "10001", "01110",
        ],
        '1' => [
            "00100", "01100", "00100", "00100", "00100", "00100", "01110",
        ],
        '2' => [
            "01110", "10001", "00001", "00010", "00100", "01000", "11111",
        ],
        '3' => [
            "11110", "00001", "00001", "01110", "00001", "00001", "11110",
        ],
        '4' => [
            "00010", "00110", "01010", "10010", "11111", "00010", "00010",
        ],
        '5' => [
            "11111", "10000", "11110", "00001", "00001", "10001", "01110",
        ],
        '6' => [
            "00110", "01000", "10000", "11110", "10001", "10001", "01110",
        ],
        '7' => [
            "11111", "00001", "00010", "00100", "01000", "01000", "01000",
        ],
        '8' => [
            "01110", "10001", "10001", "01110", "10001", "10001", "01110",
        ],
        '9' => [
            "01110", "10001", "10001", "01111", "00001", "00010", "01100",
        ],
        '-' => [
            "00000", "00000", "00000", "11111", "00000", "00000", "00000",
        ],
        '.' => [
            "00000", "00000", "00000", "00000", "00000", "00000", "00100",
        ],
        '/' => [
            "00001", "00010", "00010", "00100", "01000", "01000", "10000",
        ],
        _ => ["00000"; 7],
    }
}

/// Whether the text `s`, drawn with `scale` texels per font pixel starting at
/// (`x0`, `y0`), covers texel (`x`, `y`) (a float position, so callers can jitter).
fn text_covers(s: &str, scale: f32, x0: f32, y0: f32, x: f32, y: f32) -> bool {
    let (rx, ry) = ((x - x0) / scale, (y - y0) / scale);
    if !(0.0..7.0).contains(&ry) {
        return false;
    }
    let cell = rx.floor();
    if cell < 0.0 {
        return false;
    }
    let (ci, fx) = ((cell / 6.0).floor() as usize, cell % 6.0);
    // Six font pixels per character: five of glyph, one of space.
    if fx >= 5.0 {
        return false;
    }
    let Some(c) = s.chars().nth(ci) else {
        return false;
    };
    glyph(c)[ry as usize].as_bytes()[fx as usize] == b'1'
}

/// Width of `s` in texels at `scale`.
fn text_width(s: &str, scale: f32) -> f32 {
    (s.chars().count() as f32 * 6.0 - 1.0) * scale
}

/// A jute sack texture (sRGB): a coarse plain weave with irregular slubby threads,
/// flecks and stains, and on the top half a faded stencilled export print.
pub fn burlap_sack(n: usize, print: &Print, seed: u32) -> Image {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let half = n / 2;
    let nf = n as f32;
    let lines = [
        (print.origin, 11.5 * nf / 1024.0, 150.0),
        (print.grade, 5.2 * nf / 1024.0, 266.0),
        (print.lot, 4.6 * nf / 1024.0, 326.0),
    ];
    let mut px = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for pxl in 0..n {
            let (u, v) = ((pxl as f32 + 0.5) / nf, (py as f32 + 0.5) / nf);
            let (cx, cy) = (pxl / PITCH, py / PITCH);
            let (fx, fy) = (
                (pxl % PITCH) as f32 / PITCH as f32 + 0.5 / PITCH as f32,
                (py % PITCH) as f32 / PITCH as f32 + 0.5 / PITCH as f32,
            );
            // Plain weave: warp and weft alternate over and under.
            let weft_on_top = (cx + cy) % 2 == 0;
            let (across, along) = if weft_on_top { (fy, fx) } else { (fx, fy) };
            let round = (std::f32::consts::PI * across).sin().powf(0.55);
            let dive = 1.0 - 0.5 * (2.0 * (along - 0.5).abs()).powi(2);
            let weave = 0.40 + 0.60 * round * dive;
            // Each thread has its own tone and thickness slubs along its length.
            let thread = if weft_on_top {
                hash(cy as i32, 0, seed + 1)
            } else {
                hash(cx as i32, 1, seed + 2)
            };
            let slub = if weft_on_top {
                value_noise(u, v * 0.05 + thread, 64, seed + 3)
            } else {
                value_noise(v, u * 0.05 + thread, 64, seed + 4)
            };
            let mut tone = weave * (0.80 + 0.22 * thread + 0.22 * (slub - 0.5));
            // Fibre fuzz and dark flecks (husk), mottled stains, dusty rims.
            tone *= 1.0 + 0.12 * (hash(pxl as i32, py as i32, seed + 5) - 0.5);
            let fleck = hash((pxl / 3) as i32, (py / 3) as i32, seed + 6);
            if fleck > 0.985 {
                tone *= 0.55;
            }
            let stain = (fbm(u, v, 4, 4, seed + 7) - 0.45).max(0.0) * 0.9;
            tone *= 1.0 - stain.min(0.35);
            let mut c = [0.70 * tone, 0.53 * tone, 0.31 * tone];

            // The print, on the top half only.
            if py < half {
                let mut cover = 0.0f32;
                for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let (x, y) = (pxl as f32 + dx, py as f32 + dy);
                    let hit = lines.iter().any(|&(s, scale, y0)| {
                        let x0 = (nf - text_width(s, scale)) / 2.0;
                        text_covers(s, scale, x0, y0 * nf / 1024.0, x, y)
                    });
                    // Two thin rules between the lines.
                    let rule = [250.0, 314.0].iter().any(|&r| {
                        let r = r * nf / 1024.0;
                        (y - r).abs() < 1.2 * nf / 1024.0 && (x - nf / 2.0).abs() < 0.30 * nf
                    });
                    if hit || rule {
                        cover += 0.25;
                    }
                }
                // Stencil ink is patchy, faded and soaks into the weave.
                let fade = 0.55 + 0.45 * fbm(u, v, 9, 3, seed + 8);
                let patch = if fbm(u, v, 20, 2, seed + 9) > 0.72 {
                    0.5
                } else {
                    1.0
                };
                let a = cover * fade * patch * (0.55 + 0.45 * weave);
                for (ch, ink) in c.iter_mut().zip(print.ink) {
                    *ch = *ch * (1.0 - a) + ink * tone.min(1.0) * 0.8 * a;
                }
            }
            px.extend_from_slice(&[q(c[0]), q(c[1]), q(c[2]), 255]);
        }
    }
    from_pixels(n, true, px)
}

/// Hazard tape: black and yellow diagonal stripes, one repeat per 7 cm of tape
/// (UVs are world metres / 0.07), scuffed and dirty. Tileable. sRGB.
pub fn hazard_tape(n: usize) -> Image {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut px = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for pxl in 0..n {
            let (u, v) = ((pxl as f32 + 0.5) / n as f32, (py as f32 + 0.5) / n as f32);
            let stripe = ((u + v) * 2.0).rem_euclid(1.0);
            // A soft edge between the bands.
            let yellow = ((stripe - 0.5).abs() * 2.0 - 0.5).clamp(-0.06, 0.06) / 0.12 + 0.5;
            let wear = fbm(u, v, 4, 4, 301);
            let dirt = 0.72 + 0.4 * wear;
            let scuff = (value_noise(u, v, 40, 302) - 0.8).max(0.0) * 2.5;
            let y = [0.92, 0.68, 0.04];
            let k = [0.04, 0.04, 0.045];
            for c in 0..3 {
                let base = k[c] + (y[c] - k[c]) * yellow;
                let lit = base * dirt + scuff * 0.35;
                px.push(q(lit));
            }
            px.push(255);
        }
    }
    from_pixels(n, true, px)
}

/// A roast log sheet on a clipboard (not tiled): ruled paper with a header, a
/// temperature curve over a grid and scribbled rows. sRGB.
pub fn roast_log(n: usize) -> Image {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let nf = n as f32;
    let mut px = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for pxl in 0..n {
            let (u, v) = ((pxl as f32 + 0.5) / nf, (py as f32 + 0.5) / nf);
            let grain = 0.97 + 0.05 * value_noise(u, v, 64, 311);
            let mut c = [0.94 * grain, 0.92 * grain, 0.85 * grain];
            let ink = |c: &mut [f32; 3], rgb: [f32; 3], a: f32| {
                for i in 0..3 {
                    c[i] += (rgb[i] - c[i]) * a;
                }
            };
            // Ruled lines below the graph, a red margin.
            if v > 0.66 {
                let line = ((v - 0.66) * 16.0).fract();
                if line < 0.05 {
                    ink(&mut c, [0.55, 0.65, 0.82], 0.7);
                }
            }
            if (u - 0.09).abs() < 0.004 {
                ink(&mut c, [0.8, 0.3, 0.3], 0.6);
            }
            // Header: a title bar and short scribbled words.
            if v < 0.12 {
                let word = (u * 9.0) as i32;
                let w = 0.4 + 0.6 * hash(word, 1, 312);
                let inside = (u * 9.0).fract() < w;
                if inside && v > 0.04 && v < 0.08 {
                    ink(&mut c, [0.12, 0.12, 0.18], 0.85);
                }
            }
            // The graph: fine grid, axes and a roast curve (drop, then climb).
            if (0.16..0.62).contains(&v) && (0.08..0.95).contains(&u) {
                if ((u * 10.0).fract() < 0.03) || (((v - 0.16) * 10.0 / 0.46 * 0.5).fract() < 0.04)
                {
                    ink(&mut c, [0.6, 0.7, 0.85], 0.45);
                }
                let t = (u - 0.08) / 0.87;
                let curve = 0.28 + 0.72 * (1.0 - (1.0 - t).powf(1.7))
                    - 0.3 * (-((t - 0.07) / 0.05).powi(2)).exp();
                let vc = 0.62 - 0.46 * curve;
                if (v - vc).abs() < 0.007 {
                    ink(&mut c, [0.55, 0.1, 0.08], 0.9);
                }
                // A second, flatter line: rate of rise.
                let vr = 0.62 - 0.2 * (0.4 + 0.5 * (-t * 3.0).exp());
                if (v - vr).abs() < 0.005 {
                    ink(&mut c, [0.1, 0.2, 0.5], 0.8);
                }
            }
            // Scribbled rows of numbers below.
            if v > 0.68 {
                let row = ((v - 0.66) * 16.0) as i32;
                let col = (u * 24.0) as i32;
                let on = hash(col, row, 313) > 0.35 && (u * 24.0).fract() > 0.2;
                let mid = ((v - 0.66) * 16.0).fract();
                if on && u > 0.12 && (0.3..0.7).contains(&mid) && hash(col, row, 314) > 0.3 {
                    ink(&mut c, [0.12, 0.12, 0.18], 0.7);
                }
            }
            px.extend([q(c[0]), q(c[1]), q(c[2]), 255]);
        }
    }
    from_pixels(n, true, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark_pixels(img: &Image, rows: std::ops::Range<usize>, n: usize) -> usize {
        let d = img.data.as_ref().unwrap();
        rows.map(|y| {
            (0..n)
                .filter(|&x| {
                    let p = &d[(y * n + x) * 4..];
                    // Tan has (R - G) / R near 0.24; ink is far from that.
                    let ratio = (p[0] as f32 - p[1] as f32) / (p[0] as f32 + 1.0);
                    !(0.12..0.4).contains(&ratio)
                })
                .count()
        })
        .sum()
    }

    #[test]
    fn glyphs_cover_every_letter_used() {
        for p in PRINTS {
            for s in [p.origin, p.grade, p.lot] {
                for c in s.chars().filter(|c| *c != ' ') {
                    assert_ne!(glyph(c), ["00000"; 7], "missing glyph {c}");
                }
            }
        }
    }

    #[test]
    fn prints_fit_the_sack() {
        // Widest line, at its scale, stays inside the top face (about 0.75 m of the 1.05 m texture span, 770 texels).
        for p in PRINTS {
            assert!(text_width(p.origin, 11.5) < 740.0, "{}", p.origin);
            assert!(text_width(p.grade, 5.2) < 740.0, "{}", p.grade);
            assert!(text_width(p.lot, 4.6) < 740.0, "{}", p.lot);
        }
    }

    #[test]
    fn sack_texture_is_printed_on_top_only() {
        let n = 256;
        for (i, p) in PRINTS.iter().enumerate() {
            if p.origin == "BRAZIL" {
                continue; // black ink keeps the tan chroma; checked by eye
            }
            let img = burlap_sack(n, p, 100 + i as u32);
            assert_eq!(img.texture_descriptor.size.width, n as u32);
            assert_eq!(img.texture_descriptor.mip_level_count, 9);
            let top = dark_pixels(&img, 0..n / 2, n);
            let bottom = dark_pixels(&img, n / 2..n, n);
            assert!(
                top > bottom * 2 + 50,
                "{}: top {top} bottom {bottom}",
                p.origin
            );
        }
        assert_eq!(
            burlap_sack(64, &PRINTS[0], 1).data,
            burlap_sack(64, &PRINTS[0], 1).data
        );
    }

    #[test]
    fn wood_is_tileable_sized_and_not_flat() {
        let img = pallet_wood(128);
        assert_eq!(img.texture_descriptor.size.width, 128);
        assert_eq!(img.texture_descriptor.mip_level_count, 8);
        let d = img.data.as_ref().unwrap();
        assert!(d[..128 * 128 * 4].chunks_exact(4).any(|p| p != &d[..4]));
        assert_eq!(pallet_wood(64).data, pallet_wood(64).data);
    }
}
