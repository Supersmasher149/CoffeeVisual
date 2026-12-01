//! The bean entities: the batch's shared mesh and palette material, spawning, and the
//! per-frame update (scripted pose when physics is off, colour always).

use super::modes::BenchPlan;
use super::phase::{RoastCycle, roast_color};
use super::script::{Bean, bean_pose};
use crate::roaster::bean_material::{BeanExt, BeanMaterial, BeanPalette};
use crate::roaster::controls::AgitatorAngle;
use crate::roaster::settings::Settings;
use crate::roaster::shared::PhysicsMode;
use crate::util::smoothstep;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

/// Beans are drawn this much bigger than life (11 mm) so they read on screen.
pub(crate) const BEAN_DEMO_SCALE: f32 = 2.5;
pub(super) const COLOR_STEPS: usize = 40;
/// Per-bean material variants for each colour step: (brightness factor, roughness offset).
const BEAN_VARIANTS: usize = 4;
const BEAN_VARIANT_TWEAKS: [(f32, f32); BEAN_VARIANTS] =
    [(1.0, 0.0), (0.88, 0.05), (1.1, -0.05), (0.95, 0.08)];

/// The batch's shared mesh and material pool. Replaced as a whole when the beans are
/// respawned, so the old assets are freed with the old beans.
#[derive(Resource)]
pub(super) struct BeanMaterials {
    pub(super) material: Handle<BeanMaterial>,
    pub(super) mesh: Handle<Mesh>,
}

/// Builds the mesh and the one shared bean material. A bean's palette index (its
/// `MeshTag`) = colour step * BEAN_VARIANTS + variant. A variant nudges brightness
/// and roughness, so a batch is not uniform without one material per bean. Green
/// beans are matte; roasting adds a sheen.
pub(super) fn build_bean_assets(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<BeanMaterial>,
) -> BeanMaterials {
    let palette = BeanPalette::from_entries((0..COLOR_STEPS * BEAN_VARIANTS).map(|k| {
        let (step, variant) = (k / BEAN_VARIANTS, k % BEAN_VARIANTS);
        let s = step as f32 / (COLOR_STEPS - 1) as f32;
        let [r, g, b] = roast_color(s);
        let (bright, rough) = BEAN_VARIANT_TWEAKS[variant];
        let sheen = smoothstep(0.35, 0.8, s);
        (
            Color::srgb(
                (r * bright).min(1.0),
                (g * bright).min(1.0),
                (b * bright).min(1.0),
            ),
            (0.66 - 0.3 * sheen + rough).clamp(0.2, 0.9),
            0.3 + 0.1 * sheen,
        )
    }));
    BeanMaterials {
        material: materials.add(BeanMaterial {
            base: StandardMaterial::default(),
            extension: BeanExt { palette },
        }),
        mesh: meshes.add(crate::bean::coffee_bean_mesh(20, 14)),
    }
}

/// Spawns `count` beans on the scripted hopper pile. With `hidden` they start
/// invisible: the physics shows them once it has a settled pile for them.
pub(super) fn spawn_batch(
    commands: &mut Commands,
    assets: &BeanMaterials,
    count: usize,
    hidden: bool,
) {
    for i in 0..count {
        let bean = Bean::for_count(i as u32, count);
        commands.spawn((
            Name::new("RoastBean"),
            bean,
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(assets.material.clone()),
            MeshTag((i % BEAN_VARIANTS) as u32),
            NotShadowCaster,
            Transform::from_translation(bean.pile)
                .with_scale(Vec3::splat(crate::bean::BEAN_SCALE * BEAN_DEMO_SCALE)),
            if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
    }
}

pub(crate) fn spawn_beans(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeanMaterial>>,
    settings: Res<Settings>,
    mode: Res<PhysicsMode>,
) {
    let assets = build_bean_assets(&mut meshes, &mut materials);
    spawn_batch(
        &mut commands,
        &assets,
        settings.bean_count,
        *mode == PhysicsMode::Custom,
    );
    commands.insert_resource(assets);
}

/// Pool slot for a bean at colour parameter `s`: its step plus its fixed variant.
fn pool_index(bean: &Bean, s: f32) -> usize {
    let step = (s.clamp(0.0, 1.0) * (COLOR_STEPS - 1) as f32).round() as usize;
    step * BEAN_VARIANTS + bean.idx as usize % BEAN_VARIANTS
}

pub(crate) fn animate_beans(
    cycle: Res<RoastCycle>,
    agitator: Res<AgitatorAngle>,
    physics: Res<PhysicsMode>,
    mut q: Query<(&mut Bean, &mut Transform, &mut Visibility, &mut MeshTag)>,
    bench: Option<ResMut<BenchPlan>>,
) {
    let started = bench.as_ref().map(|_| std::time::Instant::now());
    // With physics on, the simulation poses (and shows) the beans in the pan;
    // only their colour is still ours.
    let simulated = physics.governs(cycle.phase);
    for (mut bean, mut t, mut vis, mut tag) in &mut q {
        let phi = agitator.0;
        if simulated {
            let idx = pool_index(
                &bean,
                bean.color_s(cycle.phase, cycle.elapsed, cycle.final_s()),
            );
            if idx != bean.mat {
                bean.mat = idx;
                tag.0 = idx as u32;
            }
            bean.phi_land = f32::NAN;
            continue;
        }
        let pose = bean_pose(cycle.phase, cycle.elapsed, &bean, phi);
        // Remember where the agitator was when the bean landed (a NaN
        // `phi_land` already poses it as landing now).
        let landed = pose.is_some_and(|p| p.landed);
        if landed == bean.phi_land.is_nan() {
            bean.phi_land = if landed { phi } else { f32::NAN };
        }
        let Some(p) = pose else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        let rot = Quat::from_rotation_y(p.yaw) * Quat::from_rotation_z(p.tumble);
        if t.translation != p.pos {
            t.translation = p.pos;
        }
        if t.rotation != rot {
            t.rotation = rot;
        }
        let s = bean.color_s(cycle.phase, cycle.elapsed, cycle.final_s());
        let idx = pool_index(&bean, s);
        if idx != bean.mat {
            bean.mat = idx;
            tag.0 = idx as u32;
        }
    }
    if let (Some(mut b), Some(t0)) = (bench, started) {
        b.animate_ms += t0.elapsed().as_secs_f64() * 1000.0;
    }
}
