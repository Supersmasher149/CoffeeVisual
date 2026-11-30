//! One shared material for every roast bean. The per-bean variation and the roast
//! colour are carried per instance as a [`MeshTag`] (an index into a palette
//! uniform), so Bevy batches all beans into a few draw calls instead of one per
//! material. The look is `StandardMaterial` lighting with the palette's colour,
//! roughness and reflectance.

use bevy::asset::embedded_asset;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Palette slots: colour steps x per-bean variants (see `cycle/beans.rs`).
pub const PALETTE_SIZE: usize = 160;

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct BeanPalette {
    /// Two entries per tag: (linear rgb, perceptual roughness), then (reflectance, 0, 0, 0).
    pub data: [Vec4; PALETTE_SIZE * 2],
}

impl BeanPalette {
    /// Palette from `(base colour, roughness, reflectance)` per tag.
    pub fn from_entries(entries: impl Iterator<Item = (Color, f32, f32)>) -> Self {
        let mut data = [Vec4::ZERO; PALETTE_SIZE * 2];
        for (i, (c, rough, refl)) in entries.take(PALETTE_SIZE).enumerate() {
            let l = c.to_linear();
            data[i * 2] = Vec4::new(l.red, l.green, l.blue, rough);
            data[i * 2 + 1] = Vec4::new(refl, 0.0, 0.0, 0.0);
        }
        Self { data }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct BeanExt {
    #[uniform(100)]
    pub palette: BeanPalette,
}

impl MaterialExtension for BeanExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://coffee_visual/roaster/bean_material.wgsl".into()
    }
}

pub type BeanMaterial = ExtendedMaterial<StandardMaterial, BeanExt>;

pub struct BeanMaterialPlugin;

impl Plugin for BeanMaterialPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "bean_material.wgsl");
        app.add_plugins(MaterialPlugin::<BeanMaterial>::default());
    }
}
