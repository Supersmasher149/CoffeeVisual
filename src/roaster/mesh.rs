//! Procedural mesh helpers: lathe (surface of revolution) and extrusion of a
//! convex 2D profile, plus a few profile builders.
//!
//! Profile convention: the solid's interior is on the *left* of the travel
//! direction, so the outward normal is on the right. For a lathe profile in
//! (radius, y) that means "go up the outside, come back down the inside"; for
//! an extrusion profile it means counter-clockwise order.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Neighbouring profile edges whose normals are closer than this (cosine of
/// ~35 degrees) are shaded smooth; sharper corners stay crisp.
const SMOOTH_COS: f32 = 0.82;

#[derive(Default)]
struct MeshData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshData {
    fn vertex(&mut self, p: Vec3, n: Vec3, uv: Vec2) -> u32 {
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.uvs.push(uv.to_array());
        (self.positions.len() - 1) as u32
    }

    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Per-edge `[start normal, end normal]`, smoothed across gentle corners.
/// Zero-length edges get zero normals and must be skipped by the caller.
fn edge_normals(pts: &[Vec2], closed: bool) -> Vec<[Vec2; 2]> {
    let n = pts.len();
    let edges = if closed { n } else { n - 1 };
    let flat: Vec<Vec2> = (0..edges)
        .map(|i| {
            let t = (pts[(i + 1) % n] - pts[i]).normalize_or_zero();
            Vec2::new(t.y, -t.x)
        })
        .collect();
    let blend = |a: Vec2, b: Vec2| {
        if a != Vec2::ZERO && a.dot(b) > SMOOTH_COS {
            (a + b).normalize()
        } else {
            b
        }
    };
    (0..edges)
        .map(|i| {
            let prev = if i > 0 {
                Some(flat[i - 1])
            } else if closed {
                Some(flat[edges - 1])
            } else {
                None
            };
            let next = if i + 1 < edges {
                Some(flat[i + 1])
            } else if closed {
                Some(flat[0])
            } else {
                None
            };
            [
                prev.map_or(flat[i], |p| blend(p, flat[i])),
                next.map_or(flat[i], |p| blend(p, flat[i])),
            ]
        })
        .collect()
}

/// Revolve a (radius, y) profile around the Y axis through `a0..a1` radians
/// (angle 0 faces +Z, increasing toward +X).
pub fn lathe_arc(profile: &[Vec2], segments: usize, a0: f32, a1: f32) -> Mesh {
    let segments = segments.max(3);
    let normals = edge_normals(profile, false);
    let mut d = MeshData::default();
    let mut v_acc = 0.0;
    for (i, w) in profile.windows(2).enumerate() {
        let (p0, p1) = (w[0], w[1]);
        let len = p0.distance(p1);
        if len < 1e-6 {
            continue;
        }
        let [n0, n1] = normals[i];
        let (v0, v1) = (v_acc, v_acc + len);
        v_acc = v1;
        for j in 0..segments {
            let ta = a0 + (a1 - a0) * j as f32 / segments as f32;
            let tb = a0 + (a1 - a0) * (j + 1) as f32 / segments as f32;
            let (ua, ub) = (j as f32 / segments as f32, (j + 1) as f32 / segments as f32);
            let at = |p: Vec2, n: Vec2, t: f32, u: f32, v: f32, d: &mut MeshData| {
                let (s, c) = t.sin_cos();
                d.vertex(
                    Vec3::new(p.x * s, p.y, p.x * c),
                    Vec3::new(n.x * s, n.y, n.x * c),
                    Vec2::new(u, v),
                )
            };
            let v00 = at(p0, n0, ta, ua, v0, &mut d);
            let v01 = at(p0, n0, tb, ub, v0, &mut d);
            let v10 = at(p1, n1, ta, ua, v1, &mut d);
            let v11 = at(p1, n1, tb, ub, v1, &mut d);
            d.tri(v00, v01, v10);
            d.tri(v10, v01, v11);
        }
    }
    d.into_mesh()
}

/// Full revolution of a (radius, y) profile.
pub fn lathe(profile: &[Vec2], segments: usize) -> Mesh {
    lathe_arc(profile, segments, 0.0, TAU)
}

/// Extrude a convex counter-clockwise XY profile along Z, centred on z = 0.
pub fn extrude(profile: &[Vec2], depth: f32) -> Mesh {
    let n = profile.len();
    let h = depth * 0.5;
    let normals = edge_normals(profile, true);
    let mut d = MeshData::default();
    let mut u_acc = 0.0;
    for i in 0..n {
        let (p0, p1) = (profile[i], profile[(i + 1) % n]);
        let len = p0.distance(p1);
        if len < 1e-6 {
            continue;
        }
        let [n0, n1] = normals[i];
        let (u0, u1) = (u_acc, u_acc + len);
        u_acc = u1;
        let a0 = d.vertex(p0.extend(-h), n0.extend(0.0), Vec2::new(u0, 0.0));
        let a1 = d.vertex(p1.extend(-h), n1.extend(0.0), Vec2::new(u1, 0.0));
        let b1 = d.vertex(p1.extend(h), n1.extend(0.0), Vec2::new(u1, depth));
        let b0 = d.vertex(p0.extend(h), n0.extend(0.0), Vec2::new(u0, depth));
        d.tri(a0, a1, b1);
        d.tri(a0, b1, b0);
    }
    let centre = profile.iter().copied().sum::<Vec2>() / n as f32;
    let uv = |p: Vec2| p - centre + Vec2::splat(0.5);
    let fc = d.vertex(centre.extend(h), Vec3::Z, uv(centre));
    let bc = d.vertex(centre.extend(-h), Vec3::NEG_Z, uv(centre));
    for i in 0..n {
        let (p0, p1) = (profile[i], profile[(i + 1) % n]);
        let f0 = d.vertex(p0.extend(h), Vec3::Z, uv(p0));
        let f1 = d.vertex(p1.extend(h), Vec3::Z, uv(p1));
        d.tri(fc, f0, f1);
        let k0 = d.vertex(p0.extend(-h), Vec3::NEG_Z, uv(p0));
        let k1 = d.vertex(p1.extend(-h), Vec3::NEG_Z, uv(p1));
        d.tri(bc, k1, k0);
    }
    d.into_mesh()
}

/// Counter-clockwise rounded rectangle centred on the origin. `radii` are
/// bottom-left, bottom-right, top-right, top-left.
pub fn rounded_rect(half_w: f32, half_h: f32, radii: [f32; 4], seg: usize) -> Vec<Vec2> {
    let corners = [
        (Vec2::new(-half_w, -half_h), PI),
        (Vec2::new(half_w, -half_h), PI + FRAC_PI_2),
        (Vec2::new(half_w, half_h), 0.0),
        (Vec2::new(-half_w, half_h), FRAC_PI_2),
    ];
    let mut pts = Vec::new();
    for ((corner, start), r) in corners.into_iter().zip(radii) {
        if r <= 0.0 {
            pts.push(corner);
            continue;
        }
        // Arc centre sits r inside the corner, diagonally.
        let centre = corner - Vec2::new(corner.x.signum(), corner.y.signum()) * r;
        for k in 0..=seg {
            let a = start + FRAC_PI_2 * k as f32 / seg as f32;
            pts.push(centre + Vec2::new(a.cos(), a.sin()) * r);
        }
    }
    pts
}

/// Counter-clockwise arch: flat bottom at `y0`, vertical sides up to
/// `y_spring`, then a semicircular top of radius `half_w`.
pub fn arch_profile(half_w: f32, y0: f32, y_spring: f32, seg: usize) -> Vec<Vec2> {
    let mut pts = vec![Vec2::new(-half_w, y0), Vec2::new(half_w, y0)];
    for k in 0..=seg {
        let a = PI * k as f32 / seg as f32;
        pts.push(Vec2::new(half_w * a.cos(), y_spring + half_w * a.sin()));
    }
    pts
}

/// Box-like slab with rounded corners, extruded along Y (profile is in the XZ
/// plane: `half_w` along X, `half_d` along Z). `front_r` rounds the +Z corners,
/// `back_r` the -Z corners. Centred on the origin.
pub fn rounded_slab(half_w: f32, half_d: f32, height: f32, front_r: f32, back_r: f32) -> Mesh {
    // Profile y becomes world z once rotated about X by +90 degrees.
    extrude(
        &rounded_rect(half_w, half_d, [back_r, back_r, front_r, front_r], 8),
        height,
    )
    .rotated_by(Quat::from_rotation_x(FRAC_PI_2))
}

#[cfg(test)]
pub(crate) mod test_util {
    use bevy::mesh::VertexAttributeValues;
    use bevy::prelude::*;

    pub fn positions(mesh: &Mesh) -> Vec<Vec3> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from(*p)).collect(),
            _ => panic!("mesh has no positions"),
        }
    }

    pub fn normals(mesh: &Mesh) -> Vec<Vec3> {
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from(*p)).collect(),
            _ => panic!("mesh has no normals"),
        }
    }

    pub fn indices(mesh: &Mesh) -> Vec<u32> {
        mesh.indices()
            .expect("indexed")
            .iter()
            .map(|i| i as u32)
            .collect()
    }

    /// Valid indices, finite data, unit normals and outward-facing winding.
    pub fn assert_valid(mesh: &Mesh) {
        let (pos, nor, idx) = (positions(mesh), normals(mesh), indices(mesh));
        assert_eq!(pos.len(), nor.len());
        assert!(!idx.is_empty() && idx.len() % 3 == 0);
        assert!(idx.iter().all(|&i| (i as usize) < pos.len()));
        assert!(pos.iter().all(|p| p.is_finite()));
        for n in &nor {
            assert!((n.length() - 1.0).abs() < 1e-3, "normal not unit: {n}");
        }
        for t in idx.chunks(3) {
            let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
            let g = (b - a).cross(c - a);
            if g.length() < 1e-9 {
                continue; // degenerate sliver at a lathe pole
            }
            let avg = nor[t[0] as usize] + nor[t[1] as usize] + nor[t[2] as usize];
            assert!(g.dot(avg) > 0.0, "triangle winding opposes its normals");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::*;
    use super::*;

    #[test]
    fn lathe_is_valid() {
        let profile = [
            Vec2::new(0.0, 0.0),
            Vec2::new(0.5, 0.0),
            Vec2::new(0.5, 1.0),
            Vec2::new(0.45, 1.0),
            Vec2::new(0.45, 0.05),
            Vec2::new(0.0, 0.05),
        ];
        assert_valid(&lathe(&profile, 24));
    }

    #[test]
    fn lathe_normals_point_outward() {
        let profile = [Vec2::new(0.5, 0.0), Vec2::new(0.5, 1.0)];
        let mesh = lathe(&profile, 16);
        for (p, n) in positions(&mesh).iter().zip(normals(&mesh)) {
            assert!(Vec3::new(p.x, 0.0, p.z).normalize().dot(n) > 0.99);
        }
    }

    #[test]
    fn lathe_arc_covers_requested_angles() {
        let profile = [Vec2::new(0.5, 0.0), Vec2::new(0.5, 1.0)];
        let mesh = lathe_arc(&profile, 8, -FRAC_PI_2, FRAC_PI_2);
        assert_valid(&mesh);
        assert!(positions(&mesh).iter().all(|p| p.z >= -1e-4));
    }

    #[test]
    fn extrude_arch_is_valid_and_sized() {
        let mesh = extrude(&arch_profile(0.4, 0.0, 0.5, 12), 0.3);
        assert_valid(&mesh);
        let pos = positions(&mesh);
        let max_y = pos.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let max_z = pos.iter().map(|p| p.z).fold(f32::MIN, f32::max);
        assert!((max_y - 0.9).abs() < 1e-4);
        assert!((max_z - 0.15).abs() < 1e-5);
    }

    #[test]
    fn rounded_slab_is_valid_and_sized() {
        let mesh = rounded_slab(0.4, 0.5, 0.9, 0.08, 0.01);
        assert_valid(&mesh);
        let pos = positions(&mesh);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in pos {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        assert!((hi - lo - Vec3::new(0.8, 0.9, 1.0)).abs().max_element() < 1e-4);
    }

    #[test]
    fn rounded_rect_is_counter_clockwise() {
        let pts = rounded_rect(1.0, 0.5, [0.1, 0.0, 0.2, 0.1], 6);
        let area: f32 = (0..pts.len())
            .map(|i| pts[i].perp_dot(pts[(i + 1) % pts.len()]))
            .sum::<f32>()
            * 0.5;
        assert!(area > 1.5 && area < 2.0);
    }
}
