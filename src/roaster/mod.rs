//! Procedural Probat P12-2 (2016, black and stainless) coffee roaster.
//!
//! Units are metres, +Y up, +Z toward the operator, +X to the operator's
//! right, root at the floor under the main cabinet. `parts` describes the
//! geometry as plain data (unit-tested); this file spawns it into the ECS and
//! animates the moving parts. Sizes are artistic estimates tuned to the seller
//! envelope (X 1.0668, Y 1.9558, Z 1.9304 m, cyclone excluded).

mod bean_material;
mod controls;
mod cycle;
mod demo;
pub use controls::{RoasterCommand, RoasterControls};
pub use cycle::{CycleAction, RoastCycle, RoastPhase, bean_swatch, first_crack, format_clock};
pub use demo::{CameraView, headless};
pub use physics::PhysicsMode;
pub use settings::{
    BEAN_STEPS, BeanSettling, SPEED_STEPS, Settings, SettingsRequest, Step, can_step, speed_label,
    step_in, thousands,
};
mod look;
mod materials;
mod mesh;
mod parts;
mod physics;
mod settings;
pub(crate) mod textures;

use bevy::prelude::*;
use materials::build_materials;
use parts::build_parts;

/// Spawns the roaster plus a demo floor, lighting and orbit camera.
pub struct RoasterPlugin;

impl Plugin for RoasterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            bean_material::BeanMaterialPlugin,
            demo::DemoPlugin,
            controls::ControlsPlugin,
            physics::PhysicsPlugin,
            cycle::CyclePlugin,
        ))
        .add_systems(Startup, spawn_roaster);
    }
}

/// Cooling-pan stirrer; spins about Y.
#[derive(Component)]
pub struct Agitator;
/// Roasting drum (hidden inside the hood); spins about its Z axis.
#[derive(Component)]
pub struct Drum;
/// Hopper sliding-gate lever pivot.
#[derive(Component)]
pub struct HopperGate;
/// Discharge gate hinge pivot.
#[derive(Component)]
pub struct DischargeGate;
/// Trier pivot at the front plate.
#[derive(Component)]
pub struct Trier;
/// Console push button (1..=3) pivot: 1 drum, 2 agitator, 3 discharge.
#[derive(Component)]
pub struct ConsoleButton(pub u8);

fn spawn_roaster(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mats = build_materials(&mut materials, &mut images);
    let mut entities: Vec<Entity> = Vec::new();
    for spec in build_parts() {
        let mut e = commands.spawn((
            Name::new(spec.name.clone()),
            spec.transform,
            Visibility::default(),
        ));
        if let Some(mesh) = spec.mesh {
            e.insert((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(mats[&spec.mat].clone()),
            ));
        }
        match spec.name.as_str() {
            "Agitator" => drop(e.insert(Agitator)),
            "Drum" => drop(e.insert(Drum)),
            "HopperGate" => drop(e.insert(HopperGate)),
            "DischargeGate" => drop(e.insert(DischargeGate)),
            "Trier" => drop(e.insert(Trier)),
            "Button1" => drop(e.insert(ConsoleButton(1))),
            "Button2" => drop(e.insert(ConsoleButton(2))),
            "Button3" => drop(e.insert(ConsoleButton(3))),
            _ => {}
        }
        if let Some(parent) = spec.parent {
            e.insert(ChildOf(entities[parent]));
        }
        entities.push(e.id());
    }
}

#[cfg(test)]
mod tests {
    use super::mesh::test_util::{assert_valid, positions};
    use super::parts::{Group, Spec, build_parts};
    use bevy::prelude::*;

    /// World-space (min, max) per spec that has a mesh.
    fn world_boxes(specs: &[Spec]) -> Vec<(usize, Vec3, Vec3)> {
        let mut world: Vec<Mat4> = Vec::new();
        for s in specs {
            let local = s.transform.to_matrix();
            world.push(s.parent.map_or(local, |p| world[p] * local));
        }
        specs
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let m = s.mesh.as_ref()?;
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for p in positions(m) {
                    let w = world[i].transform_point3(p);
                    lo = lo.min(w);
                    hi = hi.max(w);
                }
                Some((i, lo, hi))
            })
            .collect()
    }

    #[test]
    fn every_mesh_is_valid() {
        for s in build_parts() {
            if let Some(m) = &s.mesh {
                // Only our own meshes carry the strict winding guarantee;
                // Bevy primitives are checked too since they must be sane.
                assert_valid(m);
            }
        }
    }

    #[test]
    fn parents_come_before_children_and_names_exist() {
        let specs = build_parts();
        for (i, s) in specs.iter().enumerate() {
            assert!(
                s.parent.is_none_or(|p| p < i),
                "{} has a later parent",
                s.name
            );
        }
        for name in [
            "Drum",
            "Agitator",
            "HopperGate",
            "DischargeGate",
            "Trier",
            "Button1",
            "Button2",
            "Button3",
            "Cyclone",
            "CoolingPan",
            "Hopper",
            "Console",
        ] {
            assert!(specs.iter().any(|s| s.name == name), "missing {name}");
        }
    }

    #[test]
    fn roaster_fits_seller_envelope() {
        let specs = build_parts();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (i, l, h) in world_boxes(&specs) {
            if specs[i].group == Group::Roaster {
                lo = lo.min(l);
                hi = hi.max(h);
            }
        }
        let size = hi - lo;
        println!("roaster bounds {lo} .. {hi}, size {size}");
        let want = Vec3::new(1.0668, 1.9558, 1.9304);
        assert!(
            (size - want).abs().max_element() < 0.03,
            "size {size} vs {want}"
        );
        assert!(
            lo.y.abs() < 0.005,
            "feet should sit on the floor, min y {}",
            lo.y
        );
    }

    #[test]
    fn cyclone_matches_listing() {
        let specs = build_parts();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (i, l, h) in world_boxes(&specs) {
            if specs[i].name.starts_with("Cyclone")
                || specs[i].name == "FanHousing"
                || specs[i].name == "FanCap" && specs[i].group == Group::Cyclone
                || specs[i].name == "CollectionCan"
            {
                lo = lo.min(l);
                hi = hi.max(h);
            }
        }
        let size = hi - lo;
        assert!((size.x - 0.4572).abs() < 0.03, "width {}", size.x);
        assert!((size.y - 2.2606).abs() < 0.03, "height {}", size.y);
        assert!(size.z <= 0.6096 + 0.01, "depth {}", size.z);
        assert!(lo.y.abs() < 0.005);
    }

    #[test]
    fn no_floating_parts() {
        let boxes = world_boxes(&build_parts());
        let n = boxes.len();
        let mut group: Vec<usize> = (0..n).collect();
        fn find(g: &mut Vec<usize>, i: usize) -> usize {
            if g[i] != i {
                let r = find(g, g[i]);
                g[i] = r;
            }
            g[i]
        }
        let eps = Vec3::splat(0.004);
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&boxes[i], &boxes[j]);
                if (a.1 - eps).cmple(b.2).all() && (b.1 - eps).cmple(a.2).all() {
                    let (ra, rb) = (find(&mut group, i), find(&mut group, j));
                    group[ra] = rb;
                }
            }
        }
        let specs = build_parts();
        let root = find(&mut group, 0);
        for i in 0..n {
            assert_eq!(
                find(&mut group, i),
                root,
                "{} floats free",
                specs[boxes[i].0].name
            );
        }
    }
}
