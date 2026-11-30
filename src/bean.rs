//! Procedural coffee bean mesh.
//!
//! The bean is an ellipsoid (long axis = X, flat side facing +Y) with a
//! sinuous centre crease carved into the top. Vertices in the crease are
//! darkened via vertex colours, which `StandardMaterial` multiplies into its
//! base colour.

use crate::util::smoothstep;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

const LENGTH: f32 = 1.0; // half-extent along X
const WIDTH: f32 = 0.68; // half-extent along Z
const THICKNESS: f32 = 0.46; // half-extent along Y
const CREASE_DEPTH: f32 = 0.22;
const CREASE_WIDTH: f32 = 0.07;

/// Uniform scale taking the ~2-unit bean mesh to a real arabica bean, about 11 mm long
/// (real size: 10-12 mm long, ~8 mm wide, 5-6 mm thick; the scene is in metres).
pub(crate) const BEAN_SCALE: f32 = 0.0055;
/// Where the bean rests, in metres, on the floor in front of the roaster beside the bag.
pub(crate) const BEAN_POSITION: Vec3 = Vec3::new(-1.2, THICKNESS * BEAN_SCALE, 1.08);

/// The hero bean: a slowly spinning, real-size bean resting on the floor beside the bag.
pub struct BeanPlugin;

impl Plugin for BeanPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hero_bean)
            .add_systems(Update, spin);
    }
}

#[derive(Component)]
struct Spin;

fn spawn_hero_bean(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("HeroBean"),
        // Rest the bean on the floor beside the bag: Y is its scaled half-thickness.
        Transform::from_translation(BEAN_POSITION).with_scale(Vec3::splat(BEAN_SCALE)),
        Mesh3d(meshes.add(coffee_bean_mesh(96, 64))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.36, 0.2, 0.1),
            perceptual_roughness: 0.4,
            reflectance: 0.35,
            clearcoat: 0.25,
            clearcoat_perceptual_roughness: 0.3,
            ..default()
        })),
        Spin,
    ));
}

fn spin(time: Res<Time>, mut q: Query<&mut Transform, With<Spin>>) {
    for mut t in &mut q {
        t.rotate_y(time.delta_secs());
    }
}

/// Returns (position, crease amount 0..1) for a point on the unit sphere
/// parametrised by `phi` (0..PI, pole to pole along X) and `lambda` (0..TAU).
fn bean_point(phi: f32, lambda: f32) -> (Vec3, f32) {
    let ux = phi.cos();
    let r = phi.sin();
    let uy = -r * lambda.cos(); // seam (lambda = 0) lands on the underside
    let uz = r * lambda.sin();

    let x = ux * LENGTH;
    let z = uz * WIDTH;
    let mut y = uy * THICKNESS;

    // Weight so only the top face is creased.
    let top = smoothstep(-0.1, 0.5, uy);
    // S-shaped crease centre line, fading out toward both tips.
    let centre = 0.08 * (ux * 2.6).sin();
    let taper = smoothstep(1.0, 0.7, ux.abs());
    let d = z - centre;
    let crease = (-(d / CREASE_WIDTH).powi(2)).exp() * taper * top;

    y -= crease * CREASE_DEPTH;
    (Vec3::new(x, y, z), crease)
}

/// Build a coffee bean mesh. `lon`/`lat` are the subdivision counts
/// (e.g. 64 and 48 give a smooth result).
pub fn coffee_bean_mesh(lon: u32, lat: u32) -> Mesh {
    let (lon, lat) = (lon.max(3) as usize, lat.max(3) as usize);
    let stride = lon + 1;

    let mut positions = Vec::with_capacity((lat + 1) * stride);
    let mut colors = Vec::with_capacity((lat + 1) * stride);
    let mut uvs = Vec::with_capacity((lat + 1) * stride);

    for i in 0..=lat {
        let phi = PI * i as f32 / lat as f32;
        for j in 0..=lon {
            let lambda = TAU * j as f32 / lon as f32;
            let (p, crease) = bean_point(phi, lambda);
            positions.push(p.to_array());
            let shade = 1.0 - 0.55 * crease;
            colors.push([shade, shade, shade, 1.0]);
            uvs.push([j as f32 / lon as f32, i as f32 / lat as f32]);
        }
    }

    let mut indices: Vec<u32> = Vec::with_capacity(lat * lon * 6);
    for i in 0..lat {
        for j in 0..lon {
            let a = (i * stride + j) as u32;
            let b = a + stride as u32;
            indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        }
    }

    // Smooth normals, welding the seam column and the two poles so there are
    // no visible lighting discontinuities.
    let weld = |i: usize, j: usize| -> usize {
        match i {
            0 => 0,
            i if i == lat => 1,
            _ => 2 + (i - 1) * lon + (j % lon),
        }
    };
    let mut sums = vec![Vec3::ZERO; 2 + (lat - 1) * lon];
    for tri in indices.chunks_exact(3) {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let pa = Vec3::from(positions[a]);
        let n = (Vec3::from(positions[b]) - pa).cross(Vec3::from(positions[c]) - pa);
        for v in [a, b, c] {
            sums[weld(v / stride, v % stride)] += n; // area-weighted
        }
    }
    let normals: Vec<[f32; 3]> = (0..=lat)
        .flat_map(|i| (0..=lon).map(move |j| (i, j)))
        .map(|(i, j)| {
            let n = sums[weld(i, j)];
            // Poles are degenerate; they point straight along the long axis.
            let n = if i == 0 {
                Vec3::X
            } else if i == lat {
                Vec3::NEG_X
            } else {
                n.normalize_or_zero()
            };
            n.to_array()
        })
        .collect();

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normals_point_outward() {
        let mesh = coffee_bean_mesh(48, 32);
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let nor = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .unwrap()
            .as_float3()
            .unwrap();
        let outward = pos
            .iter()
            .zip(nor)
            .filter(|(p, n)| Vec3::from(**p).dot(Vec3::from(**n)) > 0.0)
            .count();
        assert!(
            outward as f32 / pos.len() as f32 > 0.95,
            "winding is inverted"
        );
    }
}
