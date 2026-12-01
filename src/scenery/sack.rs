//! A jute coffee sack lying flat, as one soft mesh: a pillow of a rounded-rectangle
//! footprint (about 0.75 x 0.5 m) that slumps to roughly 0.3 m, a domed top and a
//! flatter underside, a lumpy fill (fuller toward one end), creases where it folds,
//! and pinched, tied corners (the ears). The origin is the centre of the footprint
//! on the floor (the underside's lowest point is y = 0).
//!
//! UVs are a top-down projection: the top face uses the upper half of the texture
//! (V 0..0.5, where the print is), the underside the lower half (plain weave).

use crate::roaster::textures::value_noise;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Half length and half width of the footprint.
pub const HALF_LEN: f32 = 0.375;
pub const HALF_WID: f32 = 0.25;
/// Overall height of the unscaled sack.
pub const HEIGHT: f32 = 0.30;
/// Conservative half-extents of the mesh bounding box in X and Z (ears reach out).
pub const BOUNDS_XZ: Vec2 = Vec2::new(0.42, 0.29);

/// Texture span in metres (U, V): a little larger than the sack, since distance
/// along the surface exceeds the footprint.
const UV_SPAN: Vec2 = Vec2::new(1.05, 1.45);

const RINGS: usize = 30;
const SEGMENTS: usize = 64;

/// The knobs that make one base mesh differ from another.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// Height of the dome above the mid-plane and depth of the belly below it.
    pub top: f32,
    pub bottom: f32,
    /// 0 = even fill, bigger = fuller at +X.
    pub lopsided: f32,
    /// Fractions of the length where the top creases (across the sack) are, and depth.
    pub creases: [(f32, f32); 2],
    /// Lumpiness amplitude (fraction of thickness).
    pub lumpy: f32,
    pub seed: u32,
}

/// A plump, fresh sack.
pub const PLUMP: Shape = Shape {
    top: 0.185,
    bottom: 0.115,
    lopsided: 0.12,
    creases: [(-0.38, 0.18), (0.30, 0.30)],
    lumpy: 0.12,
    seed: 11,
};

/// A slumped, slightly flatter sack with a deep fold.
pub const SLUMPED: Shape = Shape {
    top: 0.15,
    bottom: 0.09,
    lopsided: -0.18,
    creases: [(-0.15, 0.32), (0.42, 0.14)],
    lumpy: 0.18,
    seed: 29,
};

fn ear_scale(theta: f32) -> f32 {
    // The four corners of the superellipse sit at odd multiples of 45 degrees.
    let mut e = 0.0;
    for k in 0..4 {
        let c = PI / 4.0 + k as f32 * PI / 2.0;
        let d = (theta - c + PI).rem_euclid(TAU) - PI;
        e += (-(d / 0.10).powi(2)).exp();
    }
    1.0 + 0.14 * e
}

/// Footprint point for ring fraction `r` (0 centre, 1 rim) and angle `theta`.
fn footprint(r: f32, theta: f32) -> Vec2 {
    let n = 3.2f32;
    let (s, c) = theta.sin_cos();
    let rim = Vec2::new(
        HALF_LEN * c.signum() * c.abs().powf(2.0 / n),
        HALF_WID * s.signum() * s.abs().powf(2.0 / n),
    ) * ear_scale(theta);
    rim * r
}

/// Thickness profile: 1 in the middle, 0 at the rim, steep right at the edge.
fn profile(r: f32, rim_power: f32, round: f32) -> f32 {
    (1.0 - r.powf(rim_power)).max(0.0).powf(round)
}

/// The sack mesh.
pub fn sack_mesh(shape: &Shape) -> Mesh {
    let mid = shape.bottom;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let height = |p: Vec2, r: f32, top: bool| -> f32 {
        let lump = 1.0
            + shape.lumpy
                * 2.0
                * (value_noise(p.x / 1.6 + 0.5, p.y / 1.6 + 0.5, 7, shape.seed + top as u32) - 0.5);
        let lopsided = 1.0 + shape.lopsided * p.x / HALF_LEN;
        if top {
            let mut crease = 1.0;
            for (xc, depth) in shape.creases {
                let d = (p.x - xc * HALF_LEN * 2.0) / 0.045;
                // A fold across the sack, deeper toward the middle of the width.
                crease -= depth * (-d * d).exp() * (1.0 - 0.5 * (p.y / HALF_WID).powi(2));
            }
            shape.top * profile(r, 3.0, 0.55) * lump * lopsided * crease
        } else {
            shape.bottom * profile(r, 5.0, 0.42) * (0.9 + 0.1 * lump) * (0.96 + 0.04 * lopsided)
        }
    };
    for top in [true, false] {
        let first = positions.len() as u32;
        let v_off = if top { 0.0 } else { 0.5 };
        let sign = if top { 1.0 } else { -1.0 };
        // The surface points per ring and angle, then UVs from the distance along
        // the surface from the centre (not a top-down projection, which would
        // stretch the weave on the steep flanks).
        let grid: Vec<Vec<(Vec2, f32)>> = (1..=RINGS)
            .map(|i| {
                let r = (PI / 2.0 * i as f32 / RINGS as f32).sin();
                (0..SEGMENTS)
                    .map(|j| {
                        let p = footprint(r, TAU * j as f32 / SEGMENTS as f32);
                        (p, mid + sign * height(p, r, top))
                    })
                    .collect()
            })
            .collect();
        let centre_y = mid + sign * height(Vec2::ZERO, 0.0, top);
        let mut push = |uv_pos: Vec2, p: Vec2, y: f32, shade: f32| {
            positions.push([p.x, y, p.y]);
            uvs.push([
                0.5 + uv_pos.x / UV_SPAN.x,
                0.25 + v_off + uv_pos.y / UV_SPAN.y,
            ]);
            colors.push([shade, shade, shade, 1.0]);
        };
        push(Vec2::ZERO, Vec2::ZERO, centre_y, 1.0);
        // Distance along the surface so far, per angle.
        let mut along = vec![0.0f32; SEGMENTS];
        let mut prev: Vec<(Vec2, f32)> = vec![(Vec2::ZERO, centre_y); SEGMENTS];
        for (i, row) in grid.iter().enumerate() {
            let r = (PI / 2.0 * (i + 1) as f32 / RINGS as f32).sin();
            for (j, &(p, y)) in row.iter().enumerate() {
                let (pp, py) = prev[j];
                along[j] += (p - pp).extend(y - py).length();
                let theta = TAU * j as f32 / SEGMENTS as f32;
                let dir = footprint(1.0, theta).normalize_or_zero();
                // Darker toward the rim and the underside: where dust and shadow sit.
                let under = if top { 1.0 } else { 1.0 - 0.2 * (1.0 - r) }; // equal at the rim
                let shade = under * (1.0 - 0.28 * r.powi(6));
                push(dir * along[j], p, y, shade);
                prev[j] = (p, y);
            }
        }
        let ring = |i: usize, j: usize| first + 1 + ((i - 1) * SEGMENTS + j % SEGMENTS) as u32;
        // Winding: increasing theta runs X to Z, clockwise seen from above.
        for j in 0..SEGMENTS {
            let tri = [first, ring(1, j + 1), ring(1, j)];
            if top {
                indices.extend_from_slice(&tri);
            } else {
                indices.extend_from_slice(&[tri[0], tri[2], tri[1]]);
            }
        }
        for i in 1..RINGS {
            for j in 0..SEGMENTS {
                let (a, b, c, d) = (
                    ring(i, j),
                    ring(i, j + 1),
                    ring(i + 1, j + 1),
                    ring(i + 1, j),
                );
                if top {
                    indices.extend_from_slice(&[a, b, c, a, c, d]);
                } else {
                    indices.extend_from_slice(&[a, c, b, a, d, c]);
                }
            }
        }
    }
    // Smooth normals from the triangles (the two faces are separate vertices, so the
    // rim stays a seam).
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for t in indices.chunks(3) {
        let p = |i: u32| Vec3::from(positions[i as usize]);
        let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
        for &i in t {
            normals[i as usize] += n;
        }
    }
    // The first (top) triangles wind clockwise from above, so flip if needed: the
    // geometric normal of a top face must point up.
    // Share the rim's normal between top and underside, so the edge is one rounded
    // seam instead of a hard line.
    let face = 1 + RINGS * SEGMENTS;
    for j in 0..SEGMENTS {
        let (a, b) = (face - SEGMENTS + j, 2 * face - SEGMENTS + j);
        let n = (normals[a].normalize_or_zero() + normals[b].normalize_or_zero()) * 0.5;
        normals[a] = n;
        normals[b] = n;
    }
    let top_up = normals[0].y;
    let sgn = if top_up < 0.0 { -1.0 } else { 1.0 };
    let normals: Vec<[f32; 3]> = normals
        .iter()
        .map(|n| (*n * sgn).normalize_or_zero().to_array())
        .collect();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    if sgn < 0.0 {
        // Winding opposite to the intended one: reverse every triangle.
        for t in indices.chunks_mut(3) {
            t.swap(1, 2);
        }
    }
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::mesh::test_util::{assert_valid, positions};

    fn bounds(m: &Mesh) -> (Vec3, Vec3) {
        positions(m)
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), v| (l.min(*v), h.max(*v)))
    }

    #[test]
    fn sacks_are_valid_and_about_the_right_size() {
        for shape in [PLUMP, SLUMPED] {
            let m = sack_mesh(&shape);
            assert_valid(&m);
            let (lo, hi) = bounds(&m);
            assert!(lo.y.abs() < 0.02, "underside on the floor: {lo}");
            let h = hi.y - lo.y;
            assert!((0.22..=0.32).contains(&h), "height {h}");
            let (l, w) = (hi.x - lo.x, hi.z - lo.z);
            assert!((0.70..=0.85).contains(&l), "length {l}");
            assert!((0.46..=0.56).contains(&w), "width {w}");
            assert!(lo.x >= -BOUNDS_XZ.x && hi.x <= BOUNDS_XZ.x);
            assert!(lo.z >= -BOUNDS_XZ.y && hi.z <= BOUNDS_XZ.y);
        }
    }

    #[test]
    fn top_is_domed_and_has_creases() {
        let m = sack_mesh(&PLUMP);
        let p = positions(&m);
        // Top half is the first RINGS * SEGMENTS + 1 vertices.
        let n = RINGS * SEGMENTS + 1;
        let ymax = p[..n].iter().map(|v| v.y).fold(0.0, f32::max);
        let ymin = p[n..].iter().map(|v| v.y).fold(1.0, f32::min);
        assert!(ymax > 0.25 && ymin < 0.01);
        // A crease: along the centre line (z = 0: angles 0 and 180 degrees) the top
        // dips at the crease against both sides.
        let ring = |r: usize, j: usize| 1 + (r - 1) * SEGMENTS + j;
        let mut line: Vec<(f32, f32)> = Vec::new();
        for r in 1..=RINGS {
            for j in [0, SEGMENTS / 2] {
                let v = p[ring(r, j)];
                line.push((v.x, v.y));
            }
        }
        let h = |x: f32| {
            line.iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
                .unwrap()
                .1
        };
        let xc = PLUMP.creases[1].0 * HALF_LEN * 2.0;
        let dip = (h(xc - 0.1) + h(xc + 0.1)) / 2.0 - h(xc);
        assert!(dip > 0.012, "crease dip {dip}");
    }

    #[test]
    fn uvs_use_the_top_half_for_the_top_face() {
        let m = sack_mesh(&PLUMP);
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            m.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!()
        };
        let n = RINGS * SEGMENTS + 1;
        assert!(uv[..n].iter().all(|t| (0.0..=0.5).contains(&t[1])));
        assert!(uv[n..].iter().all(|t| (0.5..=1.0).contains(&t[1])));
        assert!(uv.iter().all(|t| (0.0..=1.0).contains(&t[0])));
    }
}
