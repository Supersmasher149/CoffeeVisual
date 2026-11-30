//! Procedural stand-up coffee pouch.
//!
//! The pouch is a stack of rounded-rectangle cross-sections. At the bottom the
//! section is wide and deep (the gusset); higher up it flattens until the front
//! and back panels meet at a crimped top seal. Vertex colours darken the seal
//! and leave a lighter label band on the front, which `StandardMaterial`
//! multiplies into its base colour.

use crate::roaster::textures::kraft_paper;
use bevy::asset::RenderAssetUsages;
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

const HEIGHT: f32 = 2.6;
const HALF_WIDTH: f32 = 0.9; // along X
const HALF_DEPTH: f32 = 0.5; // along Z, at the gusseted bottom
const SEAL_DEPTH: f32 = 0.025; // half-thickness of the pinched top
const SQUARENESS: f32 = 3.0; // superellipse exponent: 2 = ellipse, higher = boxier
const SEAL_START: f32 = 0.9; // fraction of height where the crimp begins

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rounded-rectangle point for angle `theta`, half extents `w`/`d`.
fn section(theta: f32, w: f32, d: f32) -> (f32, f32) {
    let p = 2.0 / SQUARENESS;
    let (s, c) = theta.sin_cos();
    (
        w * c.signum() * c.abs().powf(p),
        d * s.signum() * s.abs().powf(p),
    )
}

/// Returns (position, vertex colour) for height fraction `t` (0..1) and
/// section angle `theta`. `scale` shrinks the section toward the centre and is
/// used to close the flat base.
fn bag_point(t: f32, theta: f32, scale: f32) -> (Vec3, [f32; 3]) {
    // Sides pinch in slightly toward the top; the body bulges a little mid-way.
    let w = HALF_WIDTH * (1.0 - 0.1 * smoothstep(0.5, 1.0, t));
    let belly = 1.0 + 0.12 * (std::f32::consts::PI * t).sin();
    let flatten = smoothstep(0.5, SEAL_START + 0.05, t);
    let mut d = (HALF_DEPTH * belly * (1.0 - flatten)).max(SEAL_DEPTH);

    let (x, mut z) = section(theta, w * scale, d * scale);

    // Crimped seal: a fine corrugation of the thin top.
    let seal = smoothstep(SEAL_START, SEAL_START + 0.04, t);
    d = z.signum() * 0.012 * seal;
    z += d * (x * 38.0).sin();

    let y = t * HEIGHT - HEIGHT / 2.0;

    // Dark seal, light front label band, mid-tone elsewhere.
    let front = smoothstep(-0.1, 0.3, z / HALF_DEPTH);
    let label = smoothstep(0.29, 0.31, t)
        * smoothstep(0.69, 0.67, t)
        * smoothstep(0.84, 0.8, (x / HALF_WIDTH).abs())
        * front;
    // Crimp: darker troughs along the seal. The label is a cream, brighter
    // tint (above 1.0 on purpose: it multiplies the darker kraft texture).
    let crimp = 1.0 - 0.18 * seal * (0.5 + 0.5 * (x * 38.0).sin());
    let body = (0.85 + 0.15 * (1.0 - label)) * (1.0 - 0.35 * seal) * crimp;
    let shade = [
        body + 0.62 * label,
        body + 0.78 * label,
        body + 0.92 * label,
    ];
    (Vec3::new(x, y, z), shade)
}

/// Build a coffee pouch mesh centred on the origin. `lon` is the number of
/// segments around the section, `rows` the number along the height.
pub fn coffee_bag_mesh(lon: u32, rows: u32) -> Mesh {
    let (lon, rows) = (lon.max(8) as usize, rows.max(4) as usize);
    let cap = 6; // rings that close the flat base
    let rings = cap + rows;
    let stride = lon + 1;

    let mut positions = Vec::with_capacity((rings + 1) * stride);
    let mut colors = Vec::with_capacity((rings + 1) * stride);
    let mut uvs = Vec::with_capacity((rings + 1) * stride);

    for r in 0..=rings {
        let (t, scale) = if r <= cap {
            (0.0, r as f32 / cap as f32)
        } else {
            ((r - cap) as f32 / rows as f32, 1.0)
        };
        for j in 0..=lon {
            let theta = TAU * j as f32 / lon as f32;
            let (p, shade) = bag_point(t, theta, scale);
            positions.push(p.to_array());
            colors.push([shade[0], shade[1], shade[2], 1.0]);
            uvs.push([j as f32 / lon as f32, r as f32 / rings as f32]);
        }
    }

    let mut indices: Vec<u32> = Vec::with_capacity(rings * lon * 6);
    for r in 0..rings {
        for j in 0..lon {
            let a = (r * stride + j) as u32;
            let b = a + stride as u32;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }

    // Smooth normals; weld the seam column and the base centre.
    let weld = |r: usize, j: usize| -> usize {
        if r == 0 {
            0
        } else {
            1 + (r - 1) * lon + (j % lon)
        }
    };
    let mut sums = vec![Vec3::ZERO; 1 + rings * lon];
    for tri in indices.chunks_exact(3) {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let pa = Vec3::from(positions[a]);
        let n = (Vec3::from(positions[b]) - pa).cross(Vec3::from(positions[c]) - pa);
        for v in [a, b, c] {
            sums[weld(v / stride, v % stride)] += n;
        }
    }
    let normals: Vec<[f32; 3]> = (0..=rings)
        .flat_map(|r| (0..=lon).map(move |j| (r, j)))
        .map(|(r, j)| {
            let n = if r == 0 {
                Vec3::NEG_Y
            } else {
                sums[weld(r, j)].normalize_or_zero()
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

/// Spawns the coffee bag beside the bean and rotates it slowly.
pub struct BagPlugin;

impl Plugin for BagPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_bag)
            .add_systems(Update, sway);
    }
}

const BASE_SCALE: f32 = 0.12;

#[derive(Component)]
struct Bag;

fn spawn_bag(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.spawn((
        Mesh3d(meshes.add(coffee_bag_mesh(96, 64))),
        MeshMaterial3d(materials.add(StandardMaterial {
            // Kraft paper: fibre texture (vertex colours add the label and seal).
            base_color_texture: Some(images.add(kraft_paper(512))),
            uv_transform: Affine2::from_scale(Vec2::new(4.0, 3.0)),
            perceptual_roughness: 0.95,
            reflectance: 0.08,
            ..default()
        })),
        // The mesh is ~2.6 units tall; scale to a ~0.3 m pouch resting on the floor, beside the bean.
        Transform::from_xyz(-1.0, 0.16, 1.0)
            .with_scale(Vec3::splat(BASE_SCALE))
            .with_rotation(Quat::from_rotation_y(-0.5)),
        Bag,
    ));
}

/// Gentle turntable motion so the gusset and seal show from several angles.
fn sway(time: Res<Time>, mut q: Query<&mut Transform, With<Bag>>) {
    for mut t in &mut q {
        t.rotation = Quat::from_rotation_y(-0.5 + 0.6 * (time.elapsed_secs() * 0.5).sin());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attr(mesh: &Mesh, id: bevy::mesh::MeshVertexAttribute) -> Vec<[f32; 3]> {
        mesh.attribute(id).unwrap().as_float3().unwrap().to_vec()
    }

    #[test]
    fn counts_match_grid() {
        let mesh = coffee_bag_mesh(32, 16);
        let verts = (6 + 16 + 1) * 33;
        assert_eq!(mesh.count_vertices(), verts);
        assert_eq!(mesh.indices().unwrap().len(), (6 + 16) * 32 * 6);
    }

    #[test]
    fn normals_are_unit_and_outward() {
        let mesh = coffee_bag_mesh(48, 32);
        let pos = attr(&mesh, Mesh::ATTRIBUTE_POSITION);
        let nor = attr(&mesh, Mesh::ATTRIBUTE_NORMAL);
        let mut outward = 0;
        for (p, n) in pos.iter().zip(&nor) {
            let n = Vec3::from(*n);
            assert!((n.length() - 1.0).abs() < 1e-3, "non-unit normal {n}");
            let radial = Vec3::new(p[0], 0.0, p[2]);
            if radial.dot(n) >= 0.0 || n.y < -0.9 {
                outward += 1;
            }
        }
        assert!(
            outward as f32 / pos.len() as f32 > 0.95,
            "winding is inverted"
        );
    }

    #[test]
    fn top_is_pinched_flat() {
        let mesh = coffee_bag_mesh(48, 32);
        let pos = attr(&mesh, Mesh::ATTRIBUTE_POSITION);
        let top_y = HEIGHT / 2.0;
        let depth = |y: f32| {
            pos.iter()
                .filter(|p| (p[1] - y).abs() < 1e-4)
                .map(|p| p[2].abs())
                .fold(0.0, f32::max)
        };
        assert!(depth(top_y) < 0.05);
        assert!(depth(-HEIGHT / 2.0) > 0.4);
    }
}
