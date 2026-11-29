//! The cooling pan as a [`Scene`]: perforated floor, wall, hub, dome and the
//! agitator's bars and blades (moving, driven by the agitator angle).

use super::geometry::*;
use super::sim::{Audit, Hits, Scene, Sim};
use bevy::prelude::*;

pub type PanSim = Sim<PanScene>;

pub struct PanScene {
    phi: f32,
    omega: f32,
    boxes: [Obb; 6],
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
        FLOOR_Y + 0.036 + 0.007 + BEAN_R_MAX
    }

    fn static_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        for c in sphere_static(p, r) {
            out.push(c, Vec3::ZERO);
        }
    }

    fn moving_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        for b in &self.boxes {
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
