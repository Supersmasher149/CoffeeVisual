//! Mesh helpers for the room: one-sided textured quads (with tangents for the
//! brick normal map), cuboids, a tube swept along a bent path, and rings.

use crate::roaster::mesh::lathe;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Flat quads that share one mesh. Corners are counter-clockwise seen from the
/// side `normal` points to, so back-face culling hides them from behind.
#[derive(Default)]
pub struct Quads {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tangents: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Quads {
    /// `tangent` is the world direction of increasing U.
    pub fn quad(&mut self, c: [Vec3; 4], uv: [Vec2; 4], normal: Vec3, tangent: Vec3) {
        let base = self.positions.len() as u32;
        for i in 0..4 {
            self.positions.push(c[i].to_array());
            self.normals.push(normal.to_array());
            self.uvs.push(uv[i].to_array());
            self.tangents.push([tangent.x, tangent.y, tangent.z, 1.0]);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// An axis-aligned box centred at `center`.
pub fn cuboid(center: Vec3, size: Vec3) -> Mesh {
    Cuboid::from_size(size).mesh().build().translated_by(center)
}

/// Merges meshes with the same attributes into one.
pub fn merged(parts: impl IntoIterator<Item = Mesh>) -> Mesh {
    let mut it = parts.into_iter();
    let mut first = it.next().expect("at least one mesh");
    for m in it {
        first.merge(&m).expect("meshes share attributes");
    }
    first
}

/// A path of straight legs joined by circular bends.
pub struct Path {
    /// Points along the centreline, dense on bends.
    pub points: Vec<Vec3>,
    /// The straight legs (start, end).
    pub legs: Vec<(Vec3, Vec3)>,
}

/// Rounds the corners of the polyline `corners` with bends of radius `bend`.
pub fn bent_path(corners: &[Vec3], bend: f32, arc_steps: usize) -> Path {
    let n = corners.len();
    assert!(n >= 2);
    let mut points = vec![corners[0]];
    let mut legs = Vec::new();
    let mut leg_start = corners[0];
    for i in 1..n - 1 {
        let d_in = (corners[i] - corners[i - 1]).normalize();
        let d_out = (corners[i + 1] - corners[i]).normalize();
        let cos = d_in.dot(d_out).clamp(-1.0, 1.0);
        let theta = cos.acos();
        if theta < 1e-4 {
            continue;
        }
        let tangent_len = bend * (theta / 2.0).tan();
        let a = corners[i] - d_in * tangent_len;
        legs.push((leg_start, a));
        let inward = (d_out - d_in * cos).normalize();
        let centre = a + inward * bend;
        for s in 0..=arc_steps {
            let phi = theta * s as f32 / arc_steps as f32;
            points.push(centre - inward * bend * phi.cos() + d_in * bend * phi.sin());
        }
        leg_start = corners[i] + d_out * tangent_len;
    }
    legs.push((leg_start, corners[n - 1]));
    points.push(corners[n - 1]);
    Path { points, legs }
}

/// A smooth open tube of `radius` swept along `points`.
pub fn tube(points: &[Vec3], radius: f32, sides: usize) -> Mesh {
    let n = points.len();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut frame_n = Vec3::ZERO;
    let mut along = 0.0;
    for i in 0..n {
        let prev = points[i.saturating_sub(1)];
        let next = points[(i + 1).min(n - 1)];
        let t = (next - prev).normalize();
        if i == 0 {
            let helper = if t.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            frame_n = t.cross(helper).normalize();
        } else {
            frame_n = (frame_n - t * frame_n.dot(t)).normalize();
            along += points[i].distance(points[i - 1]);
        }
        let b = t.cross(frame_n);
        for j in 0..=sides {
            let a = std::f32::consts::TAU * j as f32 / sides as f32;
            let dir = frame_n * a.cos() + b * a.sin();
            positions.push((points[i] + dir * radius).to_array());
            normals.push(dir.to_array());
            uvs.push([j as f32 / sides as f32, along]);
        }
    }
    let row = (sides + 1) as u32;
    let mut indices = Vec::new();
    for i in 0..n as u32 - 1 {
        for j in 0..sides as u32 {
            let (v00, v01) = (i * row + j, i * row + j + 1);
            let (v10, v11) = (v00 + row, v01 + row);
            indices.extend_from_slice(&[v00, v01, v10, v10, v01, v11]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// A clamp band around a pipe of `radius` at `at`, the pipe running along `dir`.
pub fn ring(at: Vec3, dir: Vec3, radius: f32, width: f32) -> Mesh {
    let h = width / 2.0;
    let o = radius + 0.016;
    let profile = [
        Vec2::new(o, -h),
        Vec2::new(o, h),
        Vec2::new(radius, h),
        Vec2::new(radius, -h),
        Vec2::new(o, -h),
    ];
    lathe(&profile, 24).transformed_by(Transform {
        translation: at,
        rotation: Quat::from_rotation_arc(Vec3::Y, dir.normalize()),
        scale: Vec3::ONE,
    })
}

#[cfg(test)]
pub mod test_util {
    use bevy::mesh::VertexAttributeValues;
    use bevy::prelude::*;

    pub fn positions(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from(*p)).collect(),
            _ => panic!("no positions"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::positions;
    use super::*;

    #[test]
    fn quad_is_one_sided_toward_its_normal() {
        let mut q = Quads::default();
        q.quad(
            [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            [Vec2::ZERO; 4],
            Vec3::Z,
            Vec3::X,
        );
        let m = q.into_mesh();
        let p = positions(&m);
        let Some(Indices::U32(i)) = m.indices() else {
            panic!("indices")
        };
        let n = (p[i[1] as usize] - p[i[0] as usize]).cross(p[i[2] as usize] - p[i[0] as usize]);
        assert!(n.z > 0.0, "winding faces away from the normal");
    }

    #[test]
    fn bent_path_turns_corners_with_the_radius() {
        let corners = [
            Vec3::ZERO,
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, -2.0),
        ];
        let path = bent_path(&corners, 0.3, 8);
        assert_eq!(path.legs.len(), 2);
        // The bend starts and ends 0.3 m before and after the corner.
        assert!((path.legs[0].1 - Vec3::new(0.0, 1.7, 0.0)).length() < 1e-4);
        assert!((path.legs[1].0 - Vec3::new(0.0, 2.0, -0.3)).length() < 1e-4);
        // Every bend point is 0.3 m from the bend centre (0, 1.7, -0.3).
        for p in &path.points[1..path.points.len() - 1] {
            if p.y > 1.7 && p.z > -0.3 {
                assert!((p.distance(Vec3::new(0.0, 1.7, -0.3)) - 0.3).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn tube_vertices_stay_on_the_radius() {
        let path = bent_path(
            &[
                Vec3::ZERO,
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(2.0, 2.0, 0.0),
            ],
            0.3,
            8,
        );
        let m = tube(&path.points, 0.1, 16);
        let pts = positions(&m);
        for p in pts {
            let d = path
                .points
                .iter()
                .map(|c| c.distance(p))
                .fold(f32::MAX, f32::min);
            assert!(d < 0.12 && d > 0.05, "vertex {d} m from the centreline");
        }
    }
}
