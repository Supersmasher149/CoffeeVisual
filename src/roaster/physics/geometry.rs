//! Analytic colliders of the cooling pan, and the pure contact functions
//! that the custom simulation uses. No ECS here, so it is unit-testable.
//!
//! All positions are in the *pan frame*: x and z are relative to the pan
//! centre (world z = `PAN_CENTRE_Z` + z), y is the world height.

use super::super::parts::{AGITATOR_ARM_HALF, BLADE_YAW, PADDLE_HALF, PADDLE_R, PADDLE_YAW};
use bevy::prelude::*;

/// World z of the pan's centre line.
pub const PAN_CENTRE_Z: f32 = 0.795;
/// Top of the pan's perforated floor.
pub const FLOOR_Y: f32 = 0.804;
/// Inner radius of the pan wall.
pub const WALL_R: f32 = 0.412;
/// Mean bean radius (a sphere about the demo bean: 27 x 19 x 12 mm).
pub const BEAN_R: f32 = 0.009;
/// Largest bean radius (the grid cell must hold two of them).
pub const BEAN_R_MAX: f32 = BEAN_R * 1.08;
/// Agitator hub: a vertical cylinder, topped by the brass dome.
pub const HUB_R: f32 = 0.032;
pub const HUB_TOP: f32 = FLOOR_Y + 0.060;
/// The dome (a squashed ball in the model) as a sphere.
pub const DOME_R: f32 = 0.048;
pub const DOME_CENTRE: Vec3 = Vec3::new(0.0, FLOOR_Y + 0.056, 0.0);

/// An oriented box: `rot` has the box's local axes as columns.
#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub centre: Vec3,
    pub rot: Mat3,
    pub half: Vec3,
}

impl Obb {
    pub fn contains(&self, p: Vec3) -> bool {
        let l = self.rot.transpose() * (p - self.centre);
        l.abs().cmple(self.half).all()
    }
    /// Velocity of the box's material at `p` when it spins about the vertical
    /// axis through the pan centre at `omega` rad/s.
    pub fn surface_velocity(p: Vec3, omega: f32) -> Vec3 {
        // Rotation about +Y: x' = x cos + z sin, z' = -x sin + z cos.
        Vec3::new(omega * p.z, 0.0, -omega * p.x)
    }
}

/// Number of boxes in [`agitator_boxes`].
pub const AGITATOR_BOXES: usize = 10;

/// The agitator's steel parts at agitator angle `phi`: two crossed bars, four
/// blades and four outer paddles (see `parts.rs`).
pub fn agitator_boxes(phi: f32) -> [Obb; AGITATOR_BOXES] {
    let spin = Quat::from_rotation_y(phi);
    let at = |centre: Vec3, local: Quat, half: Vec3| {
        let q = spin * local;
        Obb {
            centre: spin * centre + Vec3::new(0.0, FLOOR_Y, 0.0),
            rot: Mat3::from_quat(q),
            half,
        }
    };
    let arm_half = Vec3::new(AGITATOR_ARM_HALF, 0.007, 0.011);
    let blade_half = Vec3::new(0.015, 0.0165, 0.045);
    let yaw0 = Quat::from_rotation_y(super::super::parts::AGITATOR_ARM_YAW);
    let yaw1 =
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 + super::super::parts::AGITATOR_ARM_YAW);
    let arm = |yaw: Quat| at(Vec3::new(0.0, 0.035, 0.0), yaw, arm_half);
    let blade = |yaw: Quat, s: f32| {
        at(
            yaw * Vec3::new(s * 0.30, 0.0165, 0.0),
            yaw * Quat::from_rotation_y(BLADE_YAW),
            blade_half,
        )
    };
    let paddle = |yaw: Quat, s: f32| {
        at(
            yaw * Vec3::new(s * PADDLE_R, PADDLE_HALF.y, 0.0),
            yaw * Quat::from_rotation_y(PADDLE_YAW),
            PADDLE_HALF,
        )
    };
    [
        arm(yaw0),
        arm(yaw1),
        blade(yaw0, -1.0),
        blade(yaw0, 1.0),
        blade(yaw1, -1.0),
        blade(yaw1, 1.0),
        paddle(yaw0, -1.0),
        paddle(yaw0, 1.0),
        paddle(yaw1, -1.0),
        paddle(yaw1, 1.0),
    ]
}

/// A contact: push the sphere along `normal` (unit, out of the collider) by
/// `depth`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub normal: Vec3,
    pub depth: f32,
}

/// Sphere against the floor plane.
pub fn sphere_floor(p: Vec3, r: f32) -> Option<Contact> {
    let depth = FLOOR_Y + r - p.y;
    (depth > 0.0 && p.x * p.x + p.z * p.z < WALL_R * WALL_R).then_some(Contact {
        normal: Vec3::Y,
        depth,
    })
}

/// Sphere inside the cylindrical wall.
pub fn sphere_wall(p: Vec3, r: f32) -> Option<Contact> {
    let d = (p.x * p.x + p.z * p.z).sqrt();
    let depth = d - (WALL_R - r);
    (depth > 0.0 && d > 1e-6).then(|| Contact {
        normal: -Vec3::new(p.x, 0.0, p.z) / d,
        depth,
    })
}

/// Sphere against the outside of a vertical cylinder of radius `cr` (the hub)
/// that reaches up to `top`.
pub fn sphere_vertical_cylinder(p: Vec3, r: f32, cr: f32, top: f32) -> Option<Contact> {
    if p.y > top {
        return None;
    }
    let d = (p.x * p.x + p.z * p.z).sqrt();
    let depth = cr + r - d;
    if depth <= 0.0 {
        return None;
    }
    let normal = if d > 1e-6 {
        Vec3::new(p.x, 0.0, p.z) / d
    } else {
        Vec3::X
    };
    Some(Contact { normal, depth })
}

/// Sphere against the outside of a sphere.
pub fn sphere_sphere_static(p: Vec3, r: f32, c: Vec3, cr: f32) -> Option<Contact> {
    let d = p - c;
    let len = d.length();
    let depth = cr + r - len;
    (depth > 0.0).then(|| Contact {
        normal: if len > 1e-6 { d / len } else { Vec3::Y },
        depth,
    })
}

/// Sphere against an oriented box (also handles the centre being inside).
pub fn sphere_obb(p: Vec3, r: f32, b: &Obb) -> Option<Contact> {
    let l = b.rot.transpose() * (p - b.centre);
    let closest = l.clamp(-b.half, b.half);
    let d = l - closest;
    let d2 = d.length_squared();
    if d2 > r * r {
        return None;
    }
    if d2 > 1e-12 {
        let len = d2.sqrt();
        return Some(Contact {
            normal: b.rot * (d / len),
            depth: r - len,
        });
    }
    // Centre inside: leave through the nearest face.
    let pen = b.half - l.abs();
    let (axis, depth) = if pen.x <= pen.y && pen.x <= pen.z {
        (0, pen.x)
    } else if pen.y <= pen.z {
        (1, pen.y)
    } else {
        (2, pen.z)
    };
    let mut n = Vec3::ZERO;
    n[axis] = if l[axis] >= 0.0 { 1.0 } else { -1.0 };
    Some(Contact {
        normal: b.rot * n,
        depth: depth + r,
    })
}

/// Deepest contact of a sphere with the static pan parts and the dome. Cheap
/// rejections come first: most beans touch none of them.
pub fn sphere_static(p: Vec3, r: f32) -> [Option<Contact>; 4] {
    let d2 = p.x * p.x + p.z * p.z;
    let wall = WALL_R - r;
    let hub = HUB_R + r;
    let dome = DOME_R + r;
    let dome_d = p - DOME_CENTRE;
    [
        (p.y < FLOOR_Y + r).then(|| sphere_floor(p, r)).flatten(),
        (d2 > wall * wall).then(|| sphere_wall(p, r)).flatten(),
        (d2 < hub * hub && p.y <= HUB_TOP)
            .then(|| sphere_vertical_cylinder(p, r, HUB_R, HUB_TOP))
            .flatten(),
        (dome_d.length_squared() < dome * dome)
            .then(|| sphere_sphere_static(p, r, DOME_CENTRE, DOME_R))
            .flatten(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_contact_pushes_up() {
        let c = sphere_floor(Vec3::new(0.1, FLOOR_Y + 0.005, 0.0), 0.009).unwrap();
        assert_eq!(c.normal, Vec3::Y);
        assert!((c.depth - 0.004).abs() < 1e-6);
        assert!(sphere_floor(Vec3::new(0.1, FLOOR_Y + 0.02, 0.0), 0.009).is_none());
        // Outside the pan radius there is no floor.
        assert!(sphere_floor(Vec3::new(0.5, FLOOR_Y, 0.0), 0.009).is_none());
    }

    #[test]
    fn wall_contact_pushes_inward() {
        let p = Vec3::new(WALL_R - 0.004, 0.9, 0.0);
        let c = sphere_wall(p, 0.009).unwrap();
        assert!((c.normal - Vec3::NEG_X).length() < 1e-6);
        assert!((c.depth - 0.005).abs() < 1e-6);
        assert!(sphere_wall(Vec3::new(0.3, 0.9, 0.1), 0.009).is_none());
        let diag = Vec3::new(0.3, 0.9, 0.3);
        let c = sphere_wall(diag, 0.009).unwrap();
        assert!(c.normal.dot(diag) < 0.0);
    }

    #[test]
    fn box_contact_face_edge_and_inside() {
        let b = Obb {
            centre: Vec3::new(0.0, 1.0, 0.0),
            rot: Mat3::from_rotation_y(0.7),
            half: Vec3::new(0.2, 0.01, 0.02),
        };
        // Above the top face.
        let c = sphere_obb(Vec3::new(0.0, 1.015, 0.0), 0.009, &b).unwrap();
        assert!((c.normal - Vec3::Y).length() < 1e-5);
        assert!((c.depth - 0.004).abs() < 1e-5);
        // Far away.
        assert!(sphere_obb(Vec3::new(0.0, 1.05, 0.0), 0.009, &b).is_none());
        // Beside the long side, in the box's own frame.
        let side = b.rot * Vec3::new(0.0, 0.0, 0.025);
        let c = sphere_obb(b.centre + side, 0.009, &b).unwrap();
        assert!(c.normal.dot(side) > 0.99 * side.length());
        // Centre inside: pushed out through the nearest face, ends clear of it.
        let inside = b.centre + b.rot * Vec3::new(0.05, 0.004, 0.0);
        let c = sphere_obb(inside, 0.009, &b).unwrap();
        let pushed = inside + c.normal * c.depth;
        assert!(sphere_obb(pushed, 0.009 - 1e-4, &b).is_none());
    }

    #[test]
    fn hub_and_dome_push_out() {
        let c =
            sphere_vertical_cylinder(Vec3::new(0.035, 0.82, 0.0), 0.009, HUB_R, HUB_TOP).unwrap();
        assert!((c.normal - Vec3::X).length() < 1e-6);
        assert!(
            sphere_vertical_cylinder(Vec3::new(0.035, 1.0, 0.0), 0.009, HUB_R, HUB_TOP).is_none()
        );
        let c = sphere_sphere_static(
            DOME_CENTRE + Vec3::new(0.0, 0.05, 0.0),
            0.009,
            DOME_CENTRE,
            DOME_R,
        )
        .unwrap();
        assert!((c.normal - Vec3::Y).length() < 1e-6);
    }

    #[test]
    fn agitator_boxes_rotate_with_phi() {
        let a = agitator_boxes(0.0);
        let b = agitator_boxes(std::f32::consts::FRAC_PI_2);
        // A quarter turn maps the first bar onto the second.
        assert!((a[1].centre - b[0].centre).length() < 1e-5);
        let tip = a[0].centre + a[0].rot * Vec3::new(AGITATOR_ARM_HALF - 0.01, 0.0, 0.0);
        assert!(a[0].contains(tip));
        assert!(!a[0].contains(tip + a[0].rot * Vec3::new(0.05, 0.0, 0.0)));
    }
}
