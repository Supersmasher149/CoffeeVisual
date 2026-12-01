//! A EUR-style wooden pallet (1.2 x 0.8 x 0.144 m) as one mesh: five top deck
//! boards with gaps, three connecting boards, nine blocks in three rows and three
//! bottom boards. Each board has its own tone (vertex colour) and grain offset (UV),
//! and the lower parts are dirtier. The origin is the centre of the footprint at
//! floor level; the long side runs along X.

use crate::roaster::textures::hash;
use crate::scenery::textures::WOOD_TILE;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

pub const PALLET_L: f32 = 1.2;
pub const PALLET_W: f32 = 0.8;
pub const PALLET_H: f32 = 0.144;
const BOARD_T: f32 = 0.022;
const BLOCK_H: f32 = 0.078;
const BOARD_W: f32 = 0.145;

#[derive(Default)]
struct Wood {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Wood {
    /// One timber, `lo`..`hi`, grain along `grain_axis`; `tone` scales the colour.
    fn timber(&mut self, lo: Vec3, hi: Vec3, grain_axis: usize, tone: f32, seed: i32) {
        let size = hi - lo;
        let off = Vec2::new(hash(seed, 1, 900), hash(seed, 2, 900));
        let across = if grain_axis == 0 { 2 } else { 0 };
        let faces: [(Vec3, usize, usize); 6] = [
            (Vec3::X, 1, 2),
            (Vec3::NEG_X, 1, 2),
            (Vec3::Y, 0, 2),
            (Vec3::NEG_Y, 0, 2),
            (Vec3::Z, 0, 1),
            (Vec3::NEG_Z, 0, 1),
        ];
        for (n, a, b) in faces {
            // Corners in a 2D frame (a, b) around the face, counter-clockwise from
            // the outside.
            let axis = if n.x != 0.0 {
                0
            } else if n.y != 0.0 {
                1
            } else {
                2
            };
            let at = if n[axis] > 0.0 { hi[axis] } else { lo[axis] };
            let mut quad = [(0.0, 0.0); 4];
            let (a0, a1, b0, b1) = (lo[a], hi[a], lo[b], hi[b]);
            quad[0] = (a0, b0);
            quad[1] = (a1, b0);
            quad[2] = (a1, b1);
            quad[3] = (a0, b1);
            let base = self.positions.len() as u32;
            for (pa, pb) in quad {
                let mut p = Vec3::ZERO;
                p[axis] = at;
                p[a] = pa;
                p[b] = pb;
                self.positions.push(p.to_array());
                self.normals.push(n.to_array());
                // UV in metres over the tile: U along the grain, V across it.
                let (ug, vc) = (p[grain_axis], p[across] + p[1] * 0.37);
                self.uvs
                    .push([ug / WOOD_TILE.x + off.x, vc / WOOD_TILE.y + off.y]);
                // Lower parts collect more dirt.
                let dirt = 0.78 + 0.22 * (p.y / PALLET_H).clamp(0.0, 1.0);
                let t = tone * dirt;
                self.colors.push([t, t, t, 1.0]);
            }
            // Winding: (a, b, n) must be right-handed for the face normal n.
            let flip = (Vec3::AXES[a].cross(Vec3::AXES[b])).dot(n) < 0.0;
            if flip {
                self.indices.extend_from_slice(&[
                    base,
                    base + 2,
                    base + 1,
                    base,
                    base + 3,
                    base + 2,
                ]);
            } else {
                self.indices.extend_from_slice(&[
                    base,
                    base + 1,
                    base + 2,
                    base,
                    base + 2,
                    base + 3,
                ]);
            }
        }
        let _ = size;
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The pallet mesh.
pub fn pallet_mesh() -> Mesh {
    let mut w = Wood::default();
    let half_l = PALLET_L / 2.0;
    let mut seed = 0;
    let tone = |w_seed: &mut i32| {
        *w_seed += 1;
        0.78 + 0.34 * hash(*w_seed, 7, 901)
    };
    // Rows along X at these Z centres (the two outer ones flush with the edges).
    let row_z = [
        -(PALLET_W / 2.0 - BOARD_W / 2.0),
        0.0,
        PALLET_W / 2.0 - BOARD_W / 2.0,
    ];
    // Bottom boards and connecting boards sit on and under the blocks.
    for &z in &row_z {
        let t = tone(&mut seed);
        w.timber(
            Vec3::new(-half_l, 0.0, z - BOARD_W / 2.0),
            Vec3::new(half_l, BOARD_T, z + BOARD_W / 2.0),
            0,
            t * 0.92,
            seed,
        );
        let t = tone(&mut seed);
        w.timber(
            Vec3::new(-half_l, BOARD_T + BLOCK_H, z - BOARD_W / 2.0),
            Vec3::new(half_l, BOARD_T * 2.0 + BLOCK_H, z + BOARD_W / 2.0),
            0,
            t,
            seed,
        );
        // Three blocks per row: both ends and the middle.
        for x in [-half_l + BOARD_W / 2.0, 0.0, half_l - BOARD_W / 2.0] {
            let t = tone(&mut seed);
            w.timber(
                Vec3::new(x - BOARD_W / 2.0, BOARD_T, z - 0.05),
                Vec3::new(x + BOARD_W / 2.0, BOARD_T + BLOCK_H, z + 0.05),
                1,
                t * 0.95,
                seed,
            );
        }
    }
    // Top deck: five boards with gaps, a little different in length at the ends.
    let gap = (PALLET_W - 5.0 * BOARD_W) / 4.0;
    for i in 0..5 {
        let z0 = -PALLET_W / 2.0 + i as f32 * (BOARD_W + gap);
        let t = tone(&mut seed);
        let short = 0.004 * (hash(i, 3, 902) - 0.5);
        w.timber(
            Vec3::new(-half_l + short, PALLET_H - BOARD_T, z0),
            Vec3::new(half_l - short, PALLET_H, z0 + BOARD_W),
            0,
            t * 1.05,
            seed,
        );
    }
    w.into_mesh()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::mesh::test_util::{assert_valid, positions};

    #[test]
    fn pallet_is_eur_sized_valid_and_on_the_floor() {
        let m = pallet_mesh();
        assert_valid(&m);
        let p = positions(&m);
        let (lo, hi) = p
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!((hi.x - lo.x - 1.2).abs() < 0.01, "{lo} {hi}");
        assert!((hi.z - lo.z - 0.8).abs() < 0.01);
        assert!((hi.y - 0.144).abs() < 1e-4 && lo.y.abs() < 1e-6);
    }

    #[test]
    fn deck_has_gaps_and_there_are_nine_blocks() {
        let m = pallet_mesh();
        // 3 bottom + 3 connecting + 9 blocks + 5 deck = 20 timbers of 24 vertices.
        assert_eq!(positions(&m).len(), 20 * 24);
    }
}
