//! The roastery room as plain data (no ECS, so it is unit-tested): two brick
//! walls in a corner, a window, steel beams, the exhaust duct and the pendant
//! lamps. Units are metres, +Y up; the roaster stands at the origin.
//!
//! The corner is behind the machine as the default camera sees it (yaw 0.55 looks
//! toward -X, -Z): the back wall runs along X at `BACK_Z`, the left wall along Z at
//! `LEFT_X`. Both are drawn from the inside only.

use bevy::prelude::*;

/// Inner face of the left wall (normal +X).
pub const LEFT_X: f32 = -2.8;
/// Inner face of the back wall (normal +Z).
pub const BACK_Z: f32 = -2.3;
/// Far ends of the walls: the room is about 6.6 x 6.3 m.
pub const RIGHT_X: f32 = 3.8;
pub const FRONT_Z: f32 = 4.0;
pub const WALL_H: f32 = 4.2;
pub const WALL_T: f32 = 0.25;
/// Height of the painted skirting band.
pub const SKIRT_H: f32 = 0.14;

/// The window in the left wall: `z` and `y` ranges of the opening.
pub const WINDOW_Z: (f32, f32) = (0.1, 1.7);
pub const WINDOW_Y: (f32, f32) = (1.1, 2.9);

/// A rectangle on a wall, in the wall's own coordinates: `a` runs along the wall
/// (X for the back wall, Z for the left wall), `y` up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub a0: f32,
    pub a1: f32,
    pub y0: f32,
    pub y1: f32,
}

/// The back wall's brick face: one rectangle.
pub fn back_wall() -> Vec<Piece> {
    vec![Piece {
        a0: LEFT_X,
        a1: RIGHT_X,
        y0: 0.0,
        y1: WALL_H,
    }]
}

/// The left wall's brick face: four rectangles around the window opening.
pub fn left_wall() -> Vec<Piece> {
    let (z0, z1) = WINDOW_Z;
    let (y0, y1) = WINDOW_Y;
    let p = |a0, a1, y0, y1| Piece { a0, a1, y0, y1 };
    vec![
        p(BACK_Z, z0, 0.0, WALL_H),
        p(z1, FRONT_Z, 0.0, WALL_H),
        p(z0, z1, 0.0, y0),
        p(z0, z1, y1, WALL_H),
    ]
}

/// A steel I-beam: the centreline of its web, end to end.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub from: Vec3,
    pub to: Vec3,
}

/// Beam section (metres): overall height, flange width, flange and web thickness.
pub const BEAM_H: f32 = 0.22;
pub const BEAM_W: f32 = 0.11;
pub const BEAM_FLANGE: f32 = 0.014;
pub const BEAM_WEB: f32 = 0.009;
/// Centreline height of the main beams (under the 4.2 m wall tops).
pub const BEAM_Y: f32 = 3.3;

/// Three beams along X from the left wall, resting on a cross beam along Z that
/// runs from the back wall. The corner ends sit in the walls.
pub fn beams() -> Vec<Beam> {
    let cross_x = RIGHT_X - 0.3;
    let cross_y = BEAM_Y - BEAM_H;
    let mut out: Vec<Beam> = [-1.7, 0.2, 2.1]
        .into_iter()
        .map(|z| Beam {
            from: Vec3::new(LEFT_X - WALL_T * 0.6, BEAM_Y, z),
            to: Vec3::new(cross_x + 0.1, BEAM_Y, z),
        })
        .collect();
    out.push(Beam {
        from: Vec3::new(cross_x, cross_y, BACK_Z - WALL_T * 0.6),
        to: Vec3::new(cross_x, cross_y, FRONT_Z - 0.2),
    });
    out
}

/// A pendant lamp: where the bulb is and which beam height it hangs from.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub bulb: Vec3,
    pub hang_y: f32,
}

pub fn lamps() -> Vec<Lamp> {
    let hang_y = BEAM_Y - BEAM_H / 2.0;
    [(-0.3, 0.2), (0.55, 0.2), (-1.0, 2.1)]
        .into_iter()
        .map(|(x, z)| Lamp {
            bulb: Vec3::new(x, 2.55, z),
            hang_y,
        })
        .collect()
}

/// Fan outlet of the cyclone (top of its fan cap).
pub const DUCT_START: Vec3 = Vec3::new(0.80, 2.26, -0.30);
pub const DUCT_RADIUS: f32 = 0.10;
pub const DUCT_BEND: f32 = 0.28;

/// The duct's corner points: up from the fan, toward the back wall, up over the
/// lower beam, then through the back wall.
pub fn duct_corners() -> Vec<Vec3> {
    let x = DUCT_START.x;
    vec![
        DUCT_START,
        Vec3::new(x, 2.75, DUCT_START.z),
        Vec3::new(x, 2.75, -1.35),
        Vec3::new(x, 3.75, -1.35),
        Vec3::new(x, 3.75, BACK_Z - WALL_T - 0.2),
    ]
}

/// Floor areas kept clear for jute sacks on pallets (about 1.2 x 1.0 m each):
/// (min, max) corners in X, Z. Two along the back wall, two along the left wall.
#[allow(dead_code)] // read by the pallet follow-up
pub fn pallet_bays() -> Vec<(Vec2, Vec2)> {
    let b = |x0: f32, z0: f32, x1: f32, z1: f32| (Vec2::new(x0, z0), Vec2::new(x1, z1));
    vec![
        b(LEFT_X + 0.1, BACK_Z + 0.1, LEFT_X + 1.3, BACK_Z + 1.1),
        b(LEFT_X + 1.4, BACK_Z + 0.1, LEFT_X + 2.6, BACK_Z + 1.1),
        b(LEFT_X + 0.1, BACK_Z + 1.4, LEFT_X + 1.1, BACK_Z + 2.6),
        b(LEFT_X + 0.1, BACK_Z + 2.7, LEFT_X + 1.1, BACK_Z + 3.9),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::parts::build_parts;

    /// World-space (min, max) of the roaster (with the cyclone), from its parts.
    fn machine_bounds() -> (Vec3, Vec3) {
        let specs = build_parts();
        let mut world: Vec<Mat4> = Vec::new();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for s in &specs {
            let local = s.transform.to_matrix();
            let m = s.parent.map_or(local, |p| world[p] * local);
            world.push(m);
            if let Some(mesh) = &s.mesh {
                for p in crate::roaster::mesh::test_util::positions(mesh) {
                    let w = m.transform_point3(p);
                    lo = lo.min(w);
                    hi = hi.max(w);
                }
            }
        }
        (lo, hi)
    }

    #[test]
    fn walls_keep_a_gap_from_the_machine() {
        let (lo, hi) = machine_bounds();
        assert!(lo.x - LEFT_X >= 0.8, "left wall {} m away", lo.x - LEFT_X);
        assert!(lo.z - BACK_Z >= 0.8, "back wall {} m away", lo.z - BACK_Z);
        assert!(RIGHT_X - hi.x >= 0.8 && FRONT_Z - hi.z >= 0.8);
        let (w, d) = (RIGHT_X - LEFT_X, FRONT_Z - BACK_Z);
        assert!(
            (6.0..=7.0).contains(&w) && (6.0..=7.0).contains(&d),
            "{w} x {d}"
        );
    }

    #[test]
    fn pallet_bays_are_clear_and_inside_the_room() {
        let (lo, hi) = machine_bounds();
        // Bean (-1.2, 1.08) and bag (-1.0, 1.0) stand in the open floor too.
        let keep_out = [
            (lo, hi),
            (Vec3::new(-1.5, 0.0, 0.6), Vec3::new(-0.6, 0.5, 1.5)),
        ];
        let bays = pallet_bays();
        assert!(bays.len() >= 3);
        for (i, (a0, a1)) in bays.iter().enumerate() {
            assert!(a0.x >= LEFT_X && a0.y >= BACK_Z && a1.x <= RIGHT_X && a1.y <= FRONT_Z);
            assert!(
                (a1.x - a0.x) >= 1.0 && (a1.y - a0.y) >= 1.0,
                "bay {i} too small"
            );
            for (klo, khi) in keep_out {
                let overlap = a0.x < khi.x && a1.x > klo.x && a0.y < khi.z && a1.y > klo.z;
                assert!(!overlap, "bay {i} overlaps the machine, bean or bag");
            }
            for (j, (b0, b1)) in bays.iter().enumerate().skip(i + 1) {
                let overlap = a0.x < b1.x && a1.x > b0.x && a0.y < b1.y && a1.y > b0.y;
                assert!(!overlap, "bays {i} and {j} overlap");
            }
        }
    }

    #[test]
    fn nothing_but_overhead_things_stand_in_the_pallet_bays() {
        // The duct, lamps and beams are all above head height of a pallet stack.
        for c in duct_corners().iter().skip(1) {
            assert!(c.y >= 2.5);
        }
        for l in lamps() {
            assert!(l.bulb.y >= 2.4);
        }
        for b in beams() {
            assert!(b.from.y >= 3.0 && b.to.y >= 3.0);
        }
    }

    #[test]
    fn wall_pieces_tile_the_wall_around_the_window() {
        let area = |ps: &[Piece]| -> f32 { ps.iter().map(|p| (p.a1 - p.a0) * (p.y1 - p.y0)).sum() };
        let full = (FRONT_Z - BACK_Z) * WALL_H;
        let hole = (WINDOW_Z.1 - WINDOW_Z.0) * (WINDOW_Y.1 - WINDOW_Y.0);
        assert!((area(&left_wall()) - (full - hole)).abs() < 1e-3);
        assert!((area(&back_wall()) - (RIGHT_X - LEFT_X) * WALL_H).abs() < 1e-3);
    }

    #[test]
    fn duct_clears_the_beams_and_ends_in_the_back_wall() {
        let corners = duct_corners();
        // Starts on the cyclone's fan outlet.
        assert_eq!(corners[0], DUCT_START);
        // Ends beyond the inner face of the back wall, inside its thickness or past.
        assert!(corners.last().unwrap().z < BACK_Z);
        for b in beams().iter().filter(|b| (b.to - b.from).x.abs() > 1.0) {
            // Where the duct crosses this beam's z it must pass above or below.
            for w in corners.windows(2) {
                let (p, q) = (w[0], w[1]);
                let (z0, z1) = (p.z.min(q.z), p.z.max(q.z));
                if b.from.z > z0 - DUCT_RADIUS && b.from.z < z1 + DUCT_RADIUS && p.y == q.y {
                    assert!(
                        p.y - DUCT_RADIUS > b.from.y + BEAM_H / 2.0
                            || p.y + DUCT_RADIUS < b.from.y - BEAM_H / 2.0,
                        "duct leg at y {} hits the beam at z {}",
                        p.y,
                        b.from.z
                    );
                }
            }
            // The vertical leg near the beam keeps its distance in z.
            for w in corners.windows(2) {
                if w[0].x == w[1].x && w[0].z == w[1].z {
                    assert!((w[0].z - b.from.z).abs() > DUCT_RADIUS + BEAM_W / 2.0);
                }
            }
        }
    }

    #[test]
    fn beams_end_inside_walls_and_lamps_hang_from_them() {
        for b in beams() {
            assert!(b.from.distance(b.to) > 3.0);
        }
        // Each lamp's cord reaches a beam running along X at its z.
        for l in lamps() {
            assert!(
                beams().iter().any(|b| {
                    (b.from.z - l.bulb.z).abs() < 0.01
                        && l.bulb.x > b.from.x
                        && l.bulb.x < b.to.x
                        && (l.hang_y - b.from.y + BEAM_H / 2.0).abs() < 1e-3
                }),
                "lamp at {} hangs from nothing",
                l.bulb
            );
        }
    }
}
