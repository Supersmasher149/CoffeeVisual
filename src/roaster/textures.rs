//! Small procedural textures, generated at startup (no asset files).
//! Every texture is tileable and carries a full mip chain.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

pub(crate) fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Tileable value noise: `period` lattice cells across the unit square.
pub(crate) fn value_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |dx: i32, dy: i32| {
        hash(
            (xi + dx).rem_euclid(period),
            (yi + dy).rem_euclid(period),
            seed,
        )
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bot = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    top + (bot - top) * sy
}

/// Fractal noise over a few octaves, 0..1.
pub(crate) fn fbm(u: f32, v: f32, base: i32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 1.0, 0.0, base);
    for o in 0..octaves {
        sum += amp * value_noise(u, v, p, seed + o);
        norm += amp;
        amp *= 0.5;
        p *= 2;
    }
    sum / norm
}

/// Builds an RGBA8 image from `f(u, v) -> [f32; 4]` (0..1), with a box-filtered
/// mip chain and repeat addressing.
fn build(n: usize, srgb: bool, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
    let mut level: Vec<u8> = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let c = f((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            level.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        }
    }
    from_pixels(n, srgb, level)
}

/// An `n` x `n` RGBA8 image from finished top-level pixels: adds the mip chain and
/// repeat addressing.
pub(crate) fn from_pixels(n: usize, srgb: bool, mut level: Vec<u8>) -> Image {
    let mut data = level.clone();
    let (mut size, mut mips) = (n, 1);
    while size > 1 {
        let half = size / 2;
        let mut next = Vec::with_capacity(half * half * 4);
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| {
                        level[((2 * y + dy) * size + 2 * x + dx) * 4 + c] as u32
                    };
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        data.extend_from_slice(&next);
        level = next;
        size = half;
        mips += 1;
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; n * n * 4],
        if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        },
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = mips;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Brushed-metal grain as a metallic-roughness map (G = roughness, B =
/// metallic): fine streaks along U, so the grain runs horizontally in UV space.
pub fn brushed_metal_roughness(n: usize) -> Image {
    build(n, false, |u, v| {
        // Stretched noise: many cells across V, few along U.
        let streak = value_noise(u * 0.25, v, 128, 5) * 0.6 + value_noise(u * 0.5, v, 64, 6) * 0.4;
        let rough = 0.82 + 0.36 * (streak - 0.5);
        [1.0, rough, 1.0, 1.0]
    })
}

/// Kraft paper: warm fibres and soft mottling, sRGB base colour.
pub fn kraft_paper(n: usize) -> Image {
    build(n, true, |u, v| {
        let mottle = fbm(u, v, 4, 4, 21);
        // Short fibres in two directions.
        let f1 = value_noise(u * 0.5, v, 96, 22);
        let f2 = value_noise(u, v * 0.5, 80, 23);
        let fibre = ((f1 - 0.5) * 0.6 + (f2 - 0.5) * 0.4).clamp(-0.5, 0.5);
        let speck = if hash((u * 997.0) as i32, (v * 991.0) as i32, 9) > 0.992 {
            -0.18
        } else {
            0.0
        };
        let k = 0.9 + 0.22 * (mottle - 0.5) + 0.16 * fibre + speck;
        [0.72 * k, 0.52 * k, 0.32 * k, 1.0]
    })
}

/// Bricks across one repeat of the brick textures.
pub const BRICK_COLS: usize = 8;
/// Courses (rows of bricks) in one repeat; even, so the running bond tiles.
pub const BRICK_ROWS: usize = 16;
/// A standard brick and its mortar joint, in millimetres.
const BRICK_W: f32 = 215.0;
const BRICK_H: f32 = 65.0;
const JOINT: f32 = 10.0;
/// One repeat of the brick textures, in metres: `BRICK_COLS` bricks wide.
pub const BRICK_TILE_W: f32 = BRICK_COLS as f32 * (BRICK_W + JOINT) / 1000.0;
/// One repeat in metres: `BRICK_ROWS` courses tall.
pub const BRICK_TILE_H: f32 = BRICK_ROWS as f32 * (BRICK_H + JOINT) / 1000.0;

/// The three maps of the brick wall: base colour (sRGB), tangent-space normal map
/// (linear, OpenGL convention) and metallic-roughness (G = roughness).
pub struct BrickMaps {
    pub color: Image,
    pub normal: Image,
    pub metal_rough: Image,
}

/// Running-bond brick wall, tileable over `BRICK_TILE_W` x `BRICK_TILE_H` metres:
/// real 215 x 65 mm bricks with 10 mm joints, each brick its own colour and
/// roughness, recessed mortar with a matching normal map, soot and a few chips.
pub fn brick_maps(n: usize) -> BrickMaps {
    let mut color = Vec::with_capacity(n * n * 4);
    let mut rough = Vec::with_capacity(n * n * 4);
    let mut height = vec![0.0f32; n * n];
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for py in 0..n {
        for px in 0..n {
            let (u, v) = ((px as f32 + 0.5) / n as f32, (py as f32 + 0.5) / n as f32);
            let y = v * BRICK_ROWS as f32;
            let course = y.floor() as i32;
            let fy = y - course as f32;
            let x = u * BRICK_COLS as f32 + if course % 2 != 0 { 0.5 } else { 0.0 };
            let col = x.floor() as i32;
            let fx = x - col as f32;
            let id = col.rem_euclid(BRICK_COLS as i32);
            // Distance in mm to the nearest brick edge (negative inside the joint).
            let ex = fx.min(1.0 - fx) * (BRICK_W + JOINT) - JOINT / 2.0;
            let ey = fy.min(1.0 - fy) * (BRICK_H + JOINT) - JOINT / 2.0;
            let d = ex.min(ey);
            // Brick face 1, mortar 0, with a softly rounded arris.
            let edge = ((d + 0.5) / 2.5).clamp(0.0, 1.0);
            let edge = edge * edge * (3.0 - 2.0 * edge);

            // Per-brick character.
            let (r1, r2, r3) = (
                hash(id, course, 31),
                hash(id, course, 32),
                hash(id, course, 33),
            );
            let fine = fbm(u, v, 64, 3, 41) - 0.5;
            let blotch = fbm(u, v, 12, 3, 42) - 0.5;
            let tone = 0.62 + 0.36 * r1 + 0.16 * blotch + 0.22 * fine;
            let warm = r2; // 0 = dark plum, 1 = orange
            let brick = [
                (0.38 + 0.20 * warm) * tone,
                (0.15 + 0.09 * warm) * tone,
                (0.11 + 0.05 * warm) * tone,
            ];
            // Mortar: pale grey, grainy, a little dirty.
            let grain = hash(px as i32, py as i32, 51) - 0.5;
            let m = 0.40 + 0.10 * fbm(u, v, 24, 3, 43) + 0.12 * grain;
            let mortar = [m * 1.02, m, m * 0.92];
            // Soot: broad dark clouds over everything, plus the odd chipped brick.
            let soot = (fbm(u, v, 3, 4, 44) - 0.30).max(0.0) * 1.1;
            // The odd worn brick: a few pale scuffs from noise, not from the edges.
            let chip = if r3 > 0.9 {
                (fbm(u, v, 96, 2, 53) - 0.6).max(0.0) * 1.2
            } else {
                0.0
            };
            let k = 1.0 - soot.min(0.45) - chip;
            let a = edge;
            for c in 0..3 {
                color.push(q((mortar[c] * (1.0 - a) + brick[c] * a) * k));
            }
            color.push(255);
            let rg = (0.97 - 0.18 * a * (1.0 - r1 * 0.9) - 0.05 * fine).clamp(0.4, 1.0);
            rough.extend_from_slice(&[255, q(rg), 0, 255]);
            height[py * n + px] = edge * (0.8 + 0.2 * (fine + 0.5)) - chip * 0.5;
        }
    }
    // Normal map from the height field, wrapping at the borders. Strength is in
    // mm of relief per texel step.
    let (relief_x, relief_y) = (
        2.0 * BRICK_TILE_W * 1000.0 / n as f32,
        2.0 * BRICK_TILE_H * 1000.0 / n as f32,
    );
    let depth = 5.0; // mm between brick face and mortar
    let h = |x: usize, y: usize| height[(y % n) * n + (x % n)];
    let mut normal = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for px in 0..n {
            let dx = (h(px + 1, py) - h(px + n - 1, py)) * depth / relief_x;
            // Texture v runs down the wall; the normal map's +Y is up the wall.
            let dy = (h(px, py + 1) - h(px, py + n - 1)) * depth / relief_y;
            let nrm = Vec3::new(-dx, dy, 1.0).normalize();
            normal.extend_from_slice(&[
                q(nrm.x * 0.5 + 0.5),
                q(nrm.y * 0.5 + 0.5),
                q(nrm.z * 0.5 + 0.5),
                255,
            ]);
        }
    }
    BrickMaps {
        color: from_pixels(n, true, color),
        normal: from_pixels(n, false, normal),
        metal_rough: from_pixels(n, false, rough),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (name, generator, size, format) for every generated texture.
    fn all() -> Vec<(&'static str, Image, u32, TextureFormat)> {
        vec![
            (
                "brushed",
                brushed_metal_roughness(256),
                256,
                TextureFormat::Rgba8Unorm,
            ),
            (
                "brushed small",
                brushed_metal_roughness(64),
                64,
                TextureFormat::Rgba8Unorm,
            ),
            (
                "kraft",
                kraft_paper(256),
                256,
                TextureFormat::Rgba8UnormSrgb,
            ),
        ]
    }

    #[test]
    fn brick_maps_are_tileable_sized_and_not_flat() {
        let maps = brick_maps(128);
        for (name, img, srgb) in [
            ("color", &maps.color, true),
            ("normal", &maps.normal, false),
            ("rough", &maps.metal_rough, false),
        ] {
            assert_eq!(img.texture_descriptor.size.width, 128, "{name}");
            assert_eq!(img.texture_descriptor.mip_level_count, 8, "{name}");
            assert_eq!(
                img.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb,
                srgb,
                "{name} format"
            );
            let data = img.data.as_ref().unwrap();
            let first = &data[..4];
            assert!(data.chunks_exact(4).any(|px| px != first), "{name} is flat");
        }
        // Mortar joints are recessed: the normal map tilts at the joint edges.
        let data = maps.normal.data.as_ref().unwrap();
        assert!(
            data[..128 * 128 * 4]
                .chunks_exact(4)
                .any(|px| px[0] != px[1])
        );
        assert_eq!(
            brick_maps(64).color.data,
            brick_maps(64).color.data,
            "deterministic"
        );
    }

    #[test]
    fn brick_tile_has_real_brick_scale() {
        // 8 bricks of 225 mm pitch and 16 courses of 75 mm.
        assert!((BRICK_TILE_W - 1.8).abs() < 1e-4);
        assert!((BRICK_TILE_H - 1.2).abs() < 1e-4);
    }

    #[test]
    fn size_format_and_mips() {
        for (name, img, n, format) in all() {
            assert_eq!(img.texture_descriptor.size.width, n, "{name} width");
            assert_eq!(img.texture_descriptor.size.height, n, "{name} height");
            assert_eq!(img.texture_descriptor.format, format, "{name} format");
            let mips = n.ilog2() + 1;
            assert_eq!(img.texture_descriptor.mip_level_count, mips, "{name} mips");
            // The data holds the whole chain: n*n + (n/2)^2 + ... + 1, four bytes each.
            let texels: u32 = (0..mips).map(|l| (n >> l) * (n >> l)).sum();
            assert_eq!(
                img.data.as_ref().expect("has data").len() as u32,
                texels * 4,
                "{name} data length"
            );
        }
    }

    #[test]
    fn not_a_single_colour() {
        for (name, img, _, _) in all() {
            let data = img.data.as_ref().unwrap();
            let first = &data[..4];
            assert!(
                data.chunks_exact(4).any(|px| px != first),
                "{name} is all one colour"
            );
        }
    }

    #[test]
    fn generation_is_deterministic() {
        let again = all();
        for ((name, a, ..), (_, b, ..)) in all().into_iter().zip(again) {
            assert_eq!(a.data, b.data, "{name} differs between runs");
        }
    }
}
