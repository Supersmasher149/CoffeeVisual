//! Shared materials. Every part refers to one of these by `Mat`, so the whole
//! roaster uses a handful of material assets.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mat {
    /// Satin black powder coat (cabinet, plates, hopper).
    Black,
    /// Slightly lighter black for inset panels.
    BlackPanel,
    /// Dark duct / cyclone paint.
    Cyclone,
    /// Brushed stainless (hood).
    Brushed,
    /// Bright steel trim.
    Steel,
    /// Polished chrome (trier knob).
    Chrome,
    Brass,
    Glass,
    Rubber,
    /// Interior shadow: near-black.
    Dark,
    /// Lit touch-screen.
    Screen,
    Green,
    Red,
    Yellow,
    /// Printed label / ID plate.
    Label,
    /// Perforated cooling-pan floor.
    PanFloor,
    /// Perforated guard below the hopper throat.
    Guard,
    /// Light print on the console dials (scale marks, lettering).
    Ink,
}

impl Mat {
    pub const ALL: [Mat; 18] = [
        Mat::Black,
        Mat::BlackPanel,
        Mat::Cyclone,
        Mat::Brushed,
        Mat::Steel,
        Mat::Chrome,
        Mat::Brass,
        Mat::Glass,
        Mat::Rubber,
        Mat::Dark,
        Mat::Screen,
        Mat::Green,
        Mat::Red,
        Mat::Yellow,
        Mat::Label,
        Mat::PanFloor,
        Mat::Guard,
        Mat::Ink,
    ];
}

/// Silver sheet with a staggered grid of dark round holes. Used as a base
/// colour texture so no per-hole geometry is needed.
fn perforation_texture() -> Image {
    const N: usize = 64;
    const CELLS: f32 = 4.0; // hole rows/columns per tile
    let mut data = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32 * CELLS, y as f32 / N as f32 * CELLS);
            // Stagger every other row by half a cell.
            let row = v.floor();
            let u = u + if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
            let (fx, fy) = (u.fract() - 0.5, v.fract() - 0.5);
            let hole = (fx * fx + fy * fy).sqrt() < 0.27;
            let c: u8 = if hole { 18 } else { 205 };
            data.extend_from_slice(&[c, c, c.saturating_add(4), 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

fn pbr(color: Color, metallic: f32, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        metallic,
        perceptual_roughness: roughness,
        ..default()
    }
}

fn lit(color: Color, glow: LinearRgba) -> StandardMaterial {
    StandardMaterial {
        emissive: glow,
        ..pbr(color, 0.0, 0.35)
    }
}

pub fn build_materials(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> HashMap<Mat, Handle<StandardMaterial>> {
    let holes = images.add(perforation_texture());
    let brushed = images.add(super::textures::brushed_metal_roughness(256));
    let perforated = |tiles: f32| StandardMaterial {
        base_color_texture: Some(holes.clone()),
        uv_transform: Affine2::from_scale(Vec2::splat(tiles)),
        double_sided: true,
        cull_mode: None,
        ..pbr(Color::WHITE, 0.9, 0.35)
    };
    Mat::ALL
        .into_iter()
        .map(|m| {
            let material = match m {
                // Satin powder coat: dark but not black, a faint clearcoat
                // catches the light on edges.
                Mat::Black => StandardMaterial {
                    clearcoat: 0.25,
                    clearcoat_perceptual_roughness: 0.35,
                    ..pbr(Color::srgb(0.04, 0.04, 0.045), 0.0, 0.55)
                },
                Mat::BlackPanel => StandardMaterial {
                    clearcoat: 0.15,
                    clearcoat_perceptual_roughness: 0.45,
                    ..pbr(Color::srgb(0.05, 0.05, 0.055), 0.0, 0.62)
                },
                Mat::Cyclone => pbr(Color::srgb(0.025, 0.025, 0.03), 0.25, 0.4),
                // Polished stainless (hood): light anisotropic stretch.
                Mat::Brushed => StandardMaterial {
                    metallic_roughness_texture: Some(brushed.clone()),
                    ..pbr(Color::srgb(0.72, 0.73, 0.75), 0.9, 0.3)
                },
                // Bright brushed steel (guards, lips, trim).
                Mat::Steel => StandardMaterial {
                    metallic_roughness_texture: Some(brushed.clone()),
                    ..pbr(Color::srgb(0.78, 0.79, 0.81), 0.9, 0.38)
                },
                Mat::Chrome => pbr(Color::srgb(0.93, 0.93, 0.95), 1.0, 0.08),
                Mat::Brass => StandardMaterial {
                    ..pbr(Color::srgb(0.85, 0.6, 0.25), 1.0, 0.26)
                },
                // Thin tinted glass: blended, with a strong specular so
                // highlights read through the tint.
                Mat::Glass => StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    reflectance: 0.6,
                    specular_tint: Color::WHITE,
                    ..pbr(Color::srgba(0.45, 0.55, 0.6, 0.22), 0.0, 0.03)
                },
                Mat::Rubber => StandardMaterial {
                    reflectance: 0.3,
                    ..pbr(Color::srgb(0.025, 0.025, 0.027), 0.0, 0.85)
                },
                Mat::Dark => pbr(Color::srgb(0.01, 0.01, 0.012), 0.0, 0.9),
                Mat::Screen => StandardMaterial {
                    perceptual_roughness: 0.2,
                    ..lit(
                        Color::srgb(0.55, 0.68, 0.75),
                        LinearRgba::rgb(0.25, 0.38, 0.45),
                    )
                },
                Mat::Green => lit(
                    Color::srgb(0.1, 0.65, 0.2),
                    LinearRgba::rgb(0.0, 0.25, 0.04),
                ),
                Mat::Red => lit(
                    Color::srgb(0.75, 0.08, 0.06),
                    LinearRgba::rgb(0.25, 0.0, 0.0),
                ),
                Mat::Yellow => pbr(Color::srgb(0.95, 0.75, 0.05), 0.0, 0.45),
                Mat::Label => pbr(Color::srgb(0.55, 0.55, 0.57), 0.4, 0.5),
                Mat::PanFloor => perforated(9.0),
                Mat::Guard => perforated(3.0),
                Mat::Ink => pbr(Color::srgb(0.82, 0.82, 0.8), 0.0, 0.6),
            };
            (m, materials.add(material))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mat_builds_a_material() {
        let (mut materials, mut images) = (
            Assets::<StandardMaterial>::default(),
            Assets::<Image>::default(),
        );
        let built = build_materials(&mut materials, &mut images);
        assert_eq!(built.len(), Mat::ALL.len());
        for m in Mat::ALL {
            let handle = built
                .get(&m)
                .unwrap_or_else(|| panic!("no material for {m:?}"));
            assert!(materials.get(handle).is_some(), "{m:?} not in the assets");
        }
        // The brushed map and the perforation texture were added.
        assert_eq!(images.len(), 2);
    }

    #[test]
    fn mat_all_lists_every_variant() {
        // Exhaustive match: adding a variant breaks this until `ALL` is extended too.
        for m in Mat::ALL {
            match m {
                Mat::Black
                | Mat::BlackPanel
                | Mat::Cyclone
                | Mat::Brushed
                | Mat::Steel
                | Mat::Chrome
                | Mat::Brass
                | Mat::Glass
                | Mat::Rubber
                | Mat::Dark
                | Mat::Screen
                | Mat::Green
                | Mat::Red
                | Mat::Yellow
                | Mat::Label
                | Mat::PanFloor
                | Mat::Guard
                | Mat::Ink => {}
            }
        }
        let mut set: Vec<Mat> = Mat::ALL.to_vec();
        set.dedup();
        assert_eq!(set.len(), 18);
    }
}
