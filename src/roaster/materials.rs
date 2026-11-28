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
}

impl Mat {
    pub const ALL: [Mat; 17] = [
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
        RenderAssetUsages::default(),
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
    let perforated = |tiles: f32| StandardMaterial {
        base_color_texture: Some(holes.clone()),
        uv_transform: Affine2::from_scale(Vec2::splat(tiles)),
        double_sided: true,
        cull_mode: None,
        ..pbr(Color::WHITE, 0.55, 0.4)
    };
    Mat::ALL
        .into_iter()
        .map(|m| {
            let material = match m {
                Mat::Black => pbr(Color::srgb(0.035, 0.035, 0.04), 0.1, 0.5),
                Mat::BlackPanel => pbr(Color::srgb(0.06, 0.06, 0.065), 0.1, 0.6),
                Mat::Cyclone => pbr(Color::srgb(0.025, 0.025, 0.03), 0.25, 0.4),
                Mat::Brushed => pbr(Color::srgb(0.72, 0.73, 0.75), 0.7, 0.38),
                Mat::Steel => pbr(Color::srgb(0.8, 0.8, 0.82), 0.8, 0.28),
                Mat::Chrome => pbr(Color::srgb(0.9, 0.9, 0.92), 0.9, 0.12),
                Mat::Brass => pbr(Color::srgb(0.78, 0.55, 0.2), 0.85, 0.3),
                Mat::Glass => StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    ..pbr(Color::srgba(0.25, 0.3, 0.35, 0.45), 0.0, 0.05)
                },
                Mat::Rubber => pbr(Color::srgb(0.02, 0.02, 0.02), 0.0, 0.9),
                Mat::Dark => pbr(Color::srgb(0.01, 0.01, 0.012), 0.0, 0.9),
                Mat::Screen => lit(
                    Color::srgb(0.85, 0.92, 0.95),
                    LinearRgba::rgb(0.35, 0.5, 0.6),
                ),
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
            };
            (m, materials.add(material))
        })
        .collect()
}
