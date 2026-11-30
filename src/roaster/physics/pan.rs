//! The cooling pan as a [`Scene`]: perforated floor, wall, hub, dome and the
//! agitator's bars and blades (moving, driven by the agitator angle).

use super::super::parts::PADDLE_HALF;
use super::geometry::*;
use super::sim::{Audit, Hits, MU_COLLIDER, MU_WALL, Scene, Sim};
use bevy::prelude::*;

pub type PanSim = Sim<PanScene>;

pub struct PanScene {
    phi: f32,
    omega: f32,
    boxes: [Obb; AGITATOR_BOXES],
}

impl PanScene {
    pub fn new() -> Self {
        Self {
            phi: f32::NAN,
            omega: 0.0,
            boxes: agitator_boxes(0.0),
        }
    }
}

impl Scene for PanScene {
    fn bounds(&self) -> (Vec3, Vec3) {
        (
            Vec3::new(-0.43, FLOOR_Y - 0.03, -0.43),
            Vec3::new(0.43, FLOOR_Y + 0.5, 0.43),
        )
    }

    fn value(&self) -> f32 {
        self.phi
    }

    fn move_to(&mut self, u: f32, dt: f32) {
        self.omega = if self.phi.is_nan() {
            0.0
        } else {
            (u - self.phi) / dt
        };
        self.phi = u;
        self.boxes = agitator_boxes(u);
    }

    fn moving_top(&self) -> f32 {
        FLOOR_Y + 2.0 * PADDLE_HALF.y + BEAN_R_MAX
    }

    fn static_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        // Order: floor, wall, hub, dome.
        for (k, c) in sphere_static(p, r).into_iter().enumerate() {
            out.push_mu(c, Vec3::ZERO, if k == 1 { MU_WALL } else { MU_COLLIDER });
        }
    }

    fn moving_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        for b in &self.boxes {
            // Most beans are far from most boxes: reject by bounding sphere.
            let reach = b.half.length() + r;
            if (p - b.centre).length_squared() > reach * reach {
                continue;
            }
            out.push(sphere_obb(p, r, b), Obb::surface_velocity(p, self.omega));
        }
    }

    fn audit(&self, p: Vec3, r: f32) -> Audit {
        let d = (p.x * p.x + p.z * p.z).sqrt();
        Audit {
            below_floor: d < WALL_R && p.y < FLOOR_Y - 0.5 * r,
            outside_wall: d > WALL_R + 0.001,
            in_moving: self.boxes.iter().any(|b| b.contains(p)),
        }
    }
}
