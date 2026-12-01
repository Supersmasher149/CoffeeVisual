//! Where the pallets and sacks stand, as plain data (no ECS, unit-tested): one
//! pallet in each of the four bays `room::pallet_bays` keeps clear, with sacks
//! stacked in two interlocking layers, one partly used stack and a single sack
//! leaning against it. Each sack gets a little squash, turn and print of its own.

use super::pallet::PALLET_H;
use super::room::pallet_bays;
use super::sack::{BOUNDS_XZ, HEIGHT};
use super::textures::PRINTS;
use crate::roaster::textures::hash;
use bevy::prelude::*;

/// A pallet on the floor: centre in X, Z and its turn about Y (0 = long side on X).
#[derive(Clone, Copy, Debug)]
pub struct Pallet {
    pub pos: Vec2,
    pub yaw: f32,
}

impl Pallet {
    pub fn transform(&self) -> Transform {
        Transform::from_xyz(self.pos.x, 0.0, self.pos.y)
            .with_rotation(Quat::from_rotation_y(self.yaw))
    }
}

/// A sack: its world transform (scale squashes the base mesh), which base mesh
/// (0 plump, 1 slumped) and which print.
#[derive(Clone, Copy, Debug)]
pub struct Sack {
    pub transform: Transform,
    pub shape: usize,
    pub print: usize,
    /// Which pallet it stands on (None: on the floor) and its layer (0 bottom).
    pub pallet: Option<usize>,
    pub layer: usize,
}

/// Rough height of a base mesh's dome (the test checks it against the real mesh).
const SHAPE_HEIGHT: [f32; 2] = [HEIGHT, 0.245];

pub struct Props {
    pub pallets: Vec<Pallet>,
    pub sacks: Vec<Sack>,
}

/// The eight corners of a sack's bounding box, in its own frame.
pub fn local_corners() -> [Vec3; 8] {
    let mut c = [Vec3::ZERO; 8];
    for (i, v) in c.iter_mut().enumerate() {
        *v = Vec3::new(
            if i & 1 == 0 {
                -BOUNDS_XZ.x
            } else {
                BOUNDS_XZ.x
            },
            if i & 2 == 0 { 0.0 } else { HEIGHT },
            if i & 4 == 0 {
                -BOUNDS_XZ.y
            } else {
                BOUNDS_XZ.y
            },
        );
    }
    c
}

/// The sack's bounding box in the world (min, max).
pub fn world_bounds(t: &Transform) -> (Vec3, Vec3) {
    local_corners()
        .iter()
        .map(|c| t.transform_point(*c))
        .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
}

/// One layer: (local x, local z, turn) of each slot. Layer 0 has two long sacks
/// side by side and one crosswise; layer 1 mirrors it so the sacks interlock.
const LAYERS: [[(f32, f32, f32); 3]; 2] = [
    [
        (-0.215, -0.21, 0.0),
        (-0.215, 0.21, 0.0),
        (0.36, 0.0, std::f32::consts::FRAC_PI_2),
    ],
    [
        (-0.36, 0.0, std::f32::consts::FRAC_PI_2),
        (0.215, -0.21, 0.0),
        (0.215, 0.21, 0.0),
    ],
];

/// Builds the layout. `seed` jitters the sacks; the shipped layout uses 0.
pub fn layout() -> Props {
    let bays = pallet_bays();
    let pallets: Vec<Pallet> = bays
        .iter()
        .enumerate()
        .map(|(i, (lo, hi))| {
            let along_x = hi.x - lo.x >= hi.y - lo.y;
            let yaw = if along_x {
                0.0
            } else {
                std::f32::consts::FRAC_PI_2
            };
            let jitter = (hash(i as i32, 1, 910) - 0.5) * 0.06;
            Pallet {
                pos: (*lo + *hi) / 2.0,
                yaw: yaw + jitter,
            }
        })
        .collect();
    // Slots filled per pallet: (layer 0 count, layer 1 mask).
    let fill: [(usize, [bool; 3]); 4] = [
        (3, [true, true, true]),
        (3, [true, false, false]), // the partly used stack
        (3, [true, true, true]),
        (3, [false, true, true]),
    ];
    let mut sacks = Vec::new();
    let mut seed = 0;
    for (pi, pallet) in pallets.iter().enumerate() {
        let base = pallet.transform();
        let mut layer_top = PALLET_H;
        for (layer, slots) in LAYERS.iter().enumerate() {
            let mut this_top = layer_top;
            for (slot, &(x, z, turn)) in slots.iter().enumerate() {
                let present = if layer == 0 {
                    slot < fill[pi].0
                } else {
                    fill[pi].1[slot]
                };
                if !present {
                    continue;
                }
                seed += 1;
                let r = |k: i32| hash(seed, k, 911) - 0.5;
                // Bottom layer sacks are mostly plump, the top ones slump more.
                let shape = usize::from(hash(seed, 9, 911) < if layer == 0 { 0.2 } else { 0.4 });
                let scale = Vec3::new(1.0 + 0.10 * r(1), 0.94 + 0.10 * r(2), 0.94 + 0.12 * r(3));
                let local = Transform::from_xyz(x + 0.03 * r(4), layer_top, z + 0.03 * r(5))
                    .with_rotation(Quat::from_rotation_y(turn + 0.14 * r(6)))
                    .with_scale(scale);
                sacks.push(Sack {
                    transform: base * local,
                    shape,
                    print: (hash(seed, 8, 911) * PRINTS.len() as f32) as usize % PRINTS.len(),
                    pallet: Some(pi),
                    layer,
                });
                this_top = this_top.max(layer_top + SHAPE_HEIGHT[shape] * scale.y * 0.96);
            }
            // The next layer rests on the highest dome of this one.
            if layer == 0 {
                layer_top = this_top;
            }
        }
    }
    // One sack leaning on the partly used stack (pallet 1), print outward.
    let p = &pallets[1];
    let face = sacks
        .iter()
        .filter(|s| s.pallet == Some(1) && s.layer == 0)
        .map(|s| world_bounds(&s.transform).1.z)
        .fold(f32::MIN, f32::max);
    let lean = 0.22;
    let rot = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_z(lean)
        * Quat::from_rotation_y(std::f32::consts::PI)
        * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let scale = Vec3::new(0.98, 1.0, 0.96);
    let probe = Transform::from_rotation(rot).with_scale(scale);
    let (lo, _) = world_bounds(&probe);
    sacks.push(Sack {
        transform: Transform::from_xyz(p.pos.x - 0.42, -lo.y + 0.004, face - lo.z + 0.01)
            .with_rotation(rot)
            .with_scale(scale),
        shape: 0,
        print: 1,
        pallet: None,
        layer: 0,
    });
    Props { pallets, sacks }
}

#[cfg(test)]
mod tests {
    use super::super::pallet::{PALLET_L, PALLET_W};
    use super::super::room::*;
    use super::*;

    fn aabb_overlap(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
        a.0.cmplt(b.1).all() && a.1.cmpgt(b.0).all()
    }

    /// Footprint corners (x, z) of a pallet, turned about its centre.
    fn pallet_bounds(p: &Pallet) -> (Vec3, Vec3) {
        let t = p.transform();
        let h = Vec3::new(PALLET_L / 2.0, 0.0, PALLET_W / 2.0);
        let mut lo = Vec3::MAX;
        let mut hi = Vec3::MIN;
        for sx in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let c = t.transform_point(h * Vec3::new(sx, 1.0, sz));
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
        hi.y = PALLET_H;
        (lo, hi)
    }

    #[test]
    fn counts_are_as_briefed() {
        let props = layout();
        assert_eq!(props.pallets.len(), 4);
        for pi in 0..4 {
            let n = props.sacks.iter().filter(|s| s.pallet == Some(pi)).count();
            assert!((4..=6).contains(&n), "pallet {pi} has {n} sacks");
        }
        // Two layers high on every pallet, one partly used stack, one leaning sack.
        assert!(props.sacks.iter().any(|s| s.layer == 1));
        assert_eq!(props.sacks.iter().filter(|s| s.pallet.is_none()).count(), 1);
        let used: Vec<usize> = (0..4)
            .map(|pi| {
                props
                    .sacks
                    .iter()
                    .filter(|s| s.pallet == Some(pi) && s.layer == 1)
                    .count()
            })
            .collect();
        assert!(used.iter().any(|&n| n < 3) && used.contains(&3), "{used:?}");
        // Prints vary.
        let prints: std::collections::HashSet<usize> =
            props.sacks.iter().map(|s| s.print).collect();
        assert!(prints.len() >= 3);
    }

    #[test]
    fn pallets_stand_on_the_floor_in_their_bays() {
        let props = layout();
        for (p, (lo, hi)) in props.pallets.iter().zip(pallet_bays()) {
            let (a, b) = pallet_bounds(p);
            assert!(
                a.x >= lo.x - 0.01
                    && b.x <= hi.x + 0.01
                    && a.z >= lo.y - 0.01
                    && b.z <= hi.y + 0.01,
                "{a} {b} vs {lo} {hi}"
            );
        }
        // Pallets do not overlap each other.
        for (i, p) in props.pallets.iter().enumerate() {
            for q in &props.pallets[i + 1..] {
                assert!(!aabb_overlap(pallet_bounds(p), pallet_bounds(q)));
            }
        }
    }

    #[test]
    fn sacks_sit_on_their_pallet_or_the_floor() {
        let props = layout();
        for (i, s) in props.sacks.iter().enumerate() {
            let (lo, hi) = world_bounds(&s.transform);
            match s.pallet {
                Some(pi) => {
                    let (plo, phi) = pallet_bounds(&props.pallets[pi]);
                    // A sack may overhang the deck by a hand's width, no more.
                    assert!(
                        lo.x >= plo.x - 0.16
                            && hi.x <= phi.x + 0.16
                            && lo.z >= plo.z - 0.16
                            && hi.z <= phi.z + 0.16,
                        "sack {i} hangs off pallet {pi}: {lo} {hi} vs {plo} {phi}"
                    );
                    let floor = PALLET_H - 0.01;
                    assert!(lo.y >= floor, "sack {i} sinks into the pallet: {}", lo.y);
                }
                None => {
                    assert!(lo.y > -0.005 && lo.y < 0.02, "leaning sack bottom {}", lo.y);
                }
            }
            assert!(hi.y < 1.0, "sack {i} too tall: {}", hi.y);
        }
    }

    #[test]
    fn everything_stays_in_the_room_and_off_the_machine() {
        let (mlo, mhi) = crate::scenery::room::machine_bounds();
        let machine = (mlo, mhi);
        // The hero bean and bag stand on the open floor too.
        let hero = (Vec3::new(-1.5, 0.0, 0.6), Vec3::new(-0.6, 0.5, 1.5));
        let props = layout();
        let mut boxes: Vec<(String, (Vec3, Vec3))> = Vec::new();
        for (i, p) in props.pallets.iter().enumerate() {
            boxes.push((format!("pallet {i}"), pallet_bounds(p)));
        }
        for (i, s) in props.sacks.iter().enumerate() {
            boxes.push((format!("sack {i}"), world_bounds(&s.transform)));
        }
        for (name, b) in &boxes {
            assert!(
                b.0.x > LEFT_X && b.0.z > BACK_Z && b.1.x < RIGHT_X && b.1.z < FRONT_Z,
                "{name} outside the room: {:?}",
                b
            );
            assert!(!aabb_overlap(*b, machine), "{name} overlaps the machine");
            assert!(!aabb_overlap(*b, hero), "{name} overlaps the bean or bag");
            // Paths stay clear: 0.4 m from the machine's footprint.
            let gap_x = (mlo.x - b.1.x).max(b.0.x - mhi.x);
            let gap_z = (mlo.z - b.1.z).max(b.0.z - mhi.z);
            assert!(
                gap_x.max(gap_z) >= 0.4,
                "{name} crowds the machine: {b:?} vs {machine:?}"
            );
            // Duct, beams and lamps are overhead; the window sill is above the stacks.
            assert!(b.1.y < WINDOW_Y.0);
        }
    }

    #[test]
    fn sacks_in_a_layer_do_not_overlap() {
        // Shrunk footprints (0.33 x 0.2 half extents) as oriented rectangles.
        let props = layout();
        let corners = |s: &Sack| {
            let t = &s.transform;
            let mut out = Vec::new();
            for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let p = t.transform_point(Vec3::new(0.33 * sx, 0.0, 0.2 * sz));
                out.push(Vec2::new(p.x, p.z));
            }
            out
        };
        let separated = |a: &[Vec2], b: &[Vec2]| {
            for poly in [a, b] {
                for i in 0..4 {
                    let e = poly[(i + 1) % 4] - poly[i];
                    let n = Vec2::new(-e.y, e.x);
                    let pr = |q: &[Vec2]| {
                        q.iter()
                            .map(|p| p.dot(n))
                            .fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d), h.max(d)))
                    };
                    let (pa, pb) = (pr(a), pr(b));
                    if pa.1 < pb.0 || pb.1 < pa.0 {
                        return true;
                    }
                }
            }
            false
        };
        for (i, a) in props.sacks.iter().enumerate() {
            for b in &props.sacks[i + 1..] {
                if a.pallet == b.pallet && a.pallet.is_some() && a.layer == b.layer {
                    assert!(
                        separated(&corners(a), &corners(b)),
                        "sacks overlap on pallet {:?}",
                        a.pallet
                    );
                }
            }
        }
    }

    #[test]
    fn dome_heights_match_the_meshes() {
        use super::super::sack::{PLUMP, SLUMPED, sack_mesh};
        for (i, shape) in [PLUMP, SLUMPED].iter().enumerate() {
            let m = sack_mesh(shape);
            let top = crate::roaster::mesh::test_util::positions(&m)
                .iter()
                .map(|p| p.y)
                .fold(0.0, f32::max);
            assert!((top - SHAPE_HEIGHT[i]).abs() < 0.04, "shape {i}: {top}");
        }
    }
}
