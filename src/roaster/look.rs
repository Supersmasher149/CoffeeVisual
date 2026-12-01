//! Lighting, environment and camera rendering: a procedural studio
//! environment map for image-based lighting, a soft three-light rig, the
//! roastery floor and the camera's tonemapping, bloom, anti-aliasing and SSAO.
//!
//! Env switches (read at startup, for comparing costs):
//! - `COFFEEVISUAL_LOOK=old` restores the previous flat look (no environment
//!   map, plain floor, default camera) for before/after comparisons.
//! - `COFFEEVISUAL_AA=msaa|smaa|taa|off` (default `smaa`).
//! - `COFFEEVISUAL_SSAO=0|1` (default 0, it costs about 9 ms/frame on a busy machine) and `COFFEEVISUAL_BLOOM=0|1` (default 1).

use bevy::anti_alias::smaa::Smaa;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{
    CascadeShadowConfigBuilder, DirectionalLightShadowMap, GeneratedEnvironmentMapLight,
    GlobalAmbientLight, ShadowFilteringMethod,
};
use bevy::pbr::{
    DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel,
};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::view::Hdr;

/// Where the lights aim.
pub(super) const FOCUS: Vec3 = Vec3::new(0.25, 0.95, 0.1);

/// Colour of the distant horizon; the fog and the clear colour match it.
const HORIZON: Color = Color::srgb(0.46, 0.48, 0.5);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Aa {
    Off,
    Msaa,
    Smaa,
    Taa,
}

/// Look settings parsed from the environment.
#[derive(Resource, Clone, Copy, Debug)]
pub(super) struct LookSettings {
    pub old: bool,
    pub aa: Aa,
    pub ssao: bool,
    pub bloom: bool,
}

impl LookSettings {
    pub(super) fn from_env() -> Self {
        let aa = match std::env::var("COFFEEVISUAL_AA").as_deref() {
            Ok("off") => Aa::Off,
            Ok("smaa") => Aa::Smaa,
            Ok("taa") => Aa::Taa,
            Ok("msaa") => Aa::Msaa,
            _ => Aa::Smaa,
        };
        let flag = |name: &str| std::env::var(name).map(|v| v != "0").unwrap_or(true);
        Self {
            old: std::env::var("COFFEEVISUAL_LOOK").as_deref() == Ok("old"),
            aa,
            ssao: std::env::var("COFFEEVISUAL_SSAO").as_deref() == Ok("1"),
            bloom: flag("COFFEEVISUAL_BLOOM"),
        }
    }
}

/// Spawns the lights, floor and environment (everything but the camera).
pub(super) fn spawn_stage(
    mut commands: Commands,
    settings: Res<LookSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    if settings.old {
        spawn_old_stage(&mut commands, &mut meshes, &mut materials);
        return;
    }
    commands.insert_resource(DirectionalLightShadowMap { size: 2048 });
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.9, 0.93, 1.0),
        brightness: 20.0,
        ..default()
    });
    commands.insert_resource(ClearColor(HORIZON));

    commands.spawn((
        Name::new("Floor"),
        Mesh3d(meshes.add(floor_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(images.add(concrete_texture())),
            perceptual_roughness: 0.62,
            reflectance: 0.35,
            ..default()
        })),
    ));

    // Key: a warm softbox from front-right above. Contact-hardening is not
    // available, so the softness comes from the Gaussian filter and bias.
    commands.spawn((
        Name::new("KeyLight"),
        DirectionalLight {
            illuminance: 9_000.0,
            color: Color::srgb(1.0, 0.96, 0.9),
            shadows_enabled: true,
            shadow_depth_bias: 0.04,
            shadow_normal_bias: 1.8,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 3,
            minimum_distance: 0.1,
            maximum_distance: 14.0,
            first_cascade_far_bound: 1.5,
            overlap_proportion: 0.3,
        }
        .build(),
        Transform::from_xyz(3.5, 6.0, 5.0).looking_at(FOCUS, Vec3::Y),
    ));
    // Fill: cool, from the left, no shadows.
    commands.spawn((
        Name::new("FillLight"),
        DirectionalLight {
            illuminance: 2_200.0,
            color: Color::srgb(0.85, 0.92, 1.0),
            ..default()
        },
        Transform::from_xyz(-5.0, 3.0, 3.0).looking_at(FOCUS, Vec3::Y),
    ));
    // Rim: from behind, picks out the edges of the steel.
    commands.spawn((
        Name::new("RearLight"),
        DirectionalLight {
            illuminance: 3_000.0,
            color: Color::srgb(1.0, 0.97, 0.92),
            ..default()
        },
        Transform::from_xyz(2.0, 4.0, -6.0).looking_at(FOCUS, Vec3::Y),
    ));
    commands.insert_resource(StudioEnv(images.add(studio_cubemap())));
}

#[derive(Resource)]
pub(super) struct StudioEnv(pub Handle<Image>);

fn spawn_old_stage(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.9, 1.0),
        brightness: 350.0,
        ..default()
    });
    commands.insert_resource(ClearColor(Color::srgb(0.62, 0.68, 0.74)));
    commands.spawn((
        Name::new("Floor"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(120.0, 120.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.42, 0.42, 0.4),
            perceptual_roughness: 0.92,
            ..default()
        })),
    ));
    let lights = [
        ("KeyLight", 11_000.0, Vec3::new(3.5, 6.0, 5.0), true),
        ("FillLight", 3_500.0, Vec3::new(-5.0, 3.0, -2.0), false),
        ("RearLight", 3_000.0, Vec3::new(2.0, 4.0, -6.0), false),
    ];
    for (name, illuminance, pos, shadows) in lights {
        let mut e = commands.spawn((
            Name::new(name),
            DirectionalLight {
                illuminance,
                shadows_enabled: shadows,
                ..default()
            },
            Transform::from_translation(pos).looking_at(FOCUS, Vec3::Y),
        ));
        if shadows {
            e.insert(
                CascadeShadowConfigBuilder {
                    maximum_distance: 18.0,
                    first_cascade_far_bound: 4.0,
                    ..default()
                }
                .build(),
            );
        }
    }
}

/// Brightness of the studio environment map.
const ENV_INTENSITY: f32 = 600.0;

/// Frames the environment-map generator runs before it is switched off.
const ENV_GENERATE_FRAMES: u32 = 30;

/// `GeneratedEnvironmentMapLight` re-filters the (static) studio cubemap on the
/// GPU every frame, which also keeps allocating GPU memory (about 4 GB
/// of footprint after a few seconds). Once the filtered maps exist, drop the
/// generator component: the `EnvironmentMapLight` it added keeps lighting.
pub(super) fn stop_env_generation(
    mut commands: Commands,
    mut cameras: Query<(Entity, &mut EnvironmentMapLight), With<GeneratedEnvironmentMapLight>>,
    mut frames: Local<u32>,
) {
    if cameras.is_empty() {
        return;
    }
    *frames += 1;
    if *frames >= ENV_GENERATE_FRAMES {
        for (e, mut light) in &mut cameras {
            light.intensity = ENV_INTENSITY;
            commands.entity(e).remove::<GeneratedEnvironmentMapLight>();
        }
    }
}

/// Components for the camera entity, following [`LookSettings`].
pub(super) fn camera_look(
    commands: &mut EntityCommands,
    settings: &LookSettings,
    env: Option<Handle<Image>>,
) {
    if settings.old {
        commands.insert(Msaa::Sample4);
        return;
    }
    commands.insert((
        Hdr,
        Tonemapping::AgX,
        ShadowFilteringMethod::Gaussian,
        DistanceFog {
            color: HORIZON,
            falloff: FogFalloff::Linear {
                start: 14.0,
                end: 48.0,
            },
            ..default()
        },
    ));
    if let Some(env) = env {
        commands.insert(GeneratedEnvironmentMapLight {
            environment_map: env,
            intensity: ENV_INTENSITY,
            ..default()
        });
    }
    if settings.bloom {
        commands.insert(Bloom {
            intensity: 0.08,
            ..Bloom::NATURAL
        });
    }
    // SSAO needs MSAA off, so SMAA stands in for it.
    let aa = if settings.ssao && settings.aa == Aa::Msaa {
        Aa::Smaa
    } else {
        settings.aa
    };
    match aa {
        Aa::Msaa => {
            commands.insert(Msaa::Sample4);
        }
        Aa::Smaa => {
            commands.insert((Msaa::Off, Smaa::default()));
        }
        Aa::Taa => {
            commands.insert((Msaa::Off, TemporalAntiAliasing::default()));
        }
        Aa::Off => {
            commands.insert(Msaa::Off);
        }
    }
    if settings.ssao {
        // SSAO needs MSAA off and its own depth/normal prepass.
        commands.insert((
            Msaa::Off,
            ScreenSpaceAmbientOcclusion {
                quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
                constant_object_thickness: 0.25,
            },
        ));
    }
}

// ---------------------------------------------------------------- floor

const FLOOR_SIZE: f32 = 120.0;
/// Metres covered by one repeat of the concrete texture (a 2 m slab).
const SLAB: f32 = 2.4;

fn floor_mesh() -> Mesh {
    let mut mesh = Plane3d::default()
        .mesh()
        .size(FLOOR_SIZE, FLOOR_SIZE)
        .build();
    let repeats = FLOOR_SIZE / SLAB;
    if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
    {
        for v in uv {
            v[0] *= repeats;
            v[1] *= repeats;
        }
    }
    mesh
}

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

/// Tileable value noise: lattice of `period` cells wrapping around.
fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |dx: i32, dy: i32| {
        hash(
            (xi + dx).rem_euclid(period),
            (yi + dy).rem_euclid(period),
            seed,
        )
    };
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * sx;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * sx;
    a + (b - a) * sy
}

/// A tileable polished-concrete look: mottled grey, fine grain and a faint
/// expansion joint around the edge of each slab.
fn concrete_texture() -> Image {
    const N: usize = 1024;
    let mut data = Vec::with_capacity(N * N * 4);
    for py in 0..N {
        for px in 0..N {
            let (u, v) = (px as f32 / N as f32, py as f32 / N as f32);
            let mut n = 0.0;
            let mut amp = 0.5;
            let mut period = 4;
            for o in 0..5 {
                n += amp * noise(u * period as f32, v * period as f32, period, o);
                amp *= 0.5;
                period *= 2;
            }
            let grain = hash(px as i32, py as i32, 99) - 0.5;
            let mut l = 0.27 + (n - 0.5) * 0.10 + grain * 0.04;
            // Joint line.
            let edge = (px.min(N - 1 - px)).min(py.min(N - 1 - py)) as f32;
            l *= 1.0 - 0.35 * (1.0 - edge / 3.0).clamp(0.0, 1.0);
            let warm = (noise(u * 3.0, v * 3.0, 3, 7) - 0.5) * 0.03;
            let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
            data.extend_from_slice(&[c(l + warm), c(l), c(l - warm), 255]);
        }
    }
    let mut img = Image::new(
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
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: bevy::image::ImageFilterMode::Linear,
        min_filter: bevy::image::ImageFilterMode::Linear,
        mipmap_filter: bevy::image::ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    img
}

// ------------------------------------------------------ studio environment

/// Radiance of the studio seen along `d` (relative units; the light's
/// `intensity` scales it): a dim roastery room with a large overhead softbox,
/// a key softbox front-right, a strip light on the left and a bright window
/// behind.
fn studio_radiance(d: Vec3) -> Vec3 {
    let up = d.y;
    // Room: darker floor, mid walls, lighter ceiling.
    let mut c = if up < 0.0 {
        Vec3::splat(0.10) + Vec3::new(0.03, 0.025, 0.02) * (-up)
    } else {
        Vec3::new(0.30, 0.32, 0.34).lerp(Vec3::new(0.55, 0.57, 0.6), up)
    };
    let boxes: [(Vec3, f32, Vec3); 4] = [
        // direction, angular radius (cos), radiance
        (Vec3::new(0.0, 1.0, 0.1), 0.80, Vec3::new(5.0, 5.0, 5.2)),
        (Vec3::new(0.55, 0.5, 0.67), 0.93, Vec3::new(9.0, 8.4, 7.6)),
        (Vec3::new(-0.8, 0.25, 0.2), 0.95, Vec3::new(3.6, 3.9, 4.4)),
        (Vec3::new(0.2, 0.35, -0.9), 0.93, Vec3::new(5.5, 5.5, 5.5)),
    ];
    for (dir, cos_r, rad) in boxes {
        let t = d.dot(dir.normalize());
        // Soft edge.
        let k = ((t - cos_r) / (1.0 - cos_r) * 4.0).clamp(0.0, 1.0);
        c += rad * (k * k * (3.0 - 2.0 * k));
    }
    c
}

fn f16_bits(x: f32) -> u16 {
    // Non-negative finite values only.
    let b = x.max(0.0).to_bits();
    let exp = ((b >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    if exp >= 31 {
        return 0x7BFF;
    }
    ((exp as u16) << 10) | ((b >> 13) & 0x3FF) as u16
}

fn studio_cubemap() -> Image {
    const N: u32 = 128;
    let mut data = Vec::with_capacity((N * N * 6 * 8) as usize);
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                let u = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let d = match face {
                    0 => Vec3::new(1.0, -v, -u),
                    1 => Vec3::new(-1.0, -v, u),
                    2 => Vec3::new(u, 1.0, v),
                    3 => Vec3::new(u, -1.0, -v),
                    4 => Vec3::new(u, -v, 1.0),
                    _ => Vec3::new(-u, -v, -1.0),
                }
                .normalize();
                let c = studio_radiance(d);
                for ch in [c.x, c.y, c.z, 1.0] {
                    data.extend_from_slice(&f16_bits(ch).to_le_bytes());
                }
            }
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_roundtrip_close() {
        for x in [0.1f32, 1.0, 5.0, 9.0] {
            let h = f16_bits(x);
            let e = ((h >> 10) & 31) as i32 - 15;
            let m = 1.0 + (h & 0x3FF) as f32 / 1024.0;
            let back = m * 2f32.powi(e);
            assert!((back - x).abs() / x < 0.002, "{x} -> {back}");
        }
    }

    #[test]
    fn cubemap_size_matches() {
        let img = studio_cubemap();
        assert_eq!(img.data.as_ref().unwrap().len(), 128 * 128 * 6 * 8);
    }

    #[test]
    fn concrete_is_tileable_sized() {
        assert_eq!(
            concrete_texture().data.as_ref().unwrap().len(),
            1024 * 1024 * 4
        );
    }
}
