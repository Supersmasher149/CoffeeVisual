//! Small procedural textures, generated at startup (no asset files).
//! Every texture is tileable and carries a full mip chain.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

fn hash(x: i32, y: i32, seed: u32) -> f32 {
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
fn value_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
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
fn fbm(u: f32, v: f32, base: i32, octaves: u32, seed: u32) -> f32 {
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
        RenderAssetUsages::default(),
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
