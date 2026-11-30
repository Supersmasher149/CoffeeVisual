//! The feed hopper as a [`Scene`]: the funnel's real inner profile (a surface
//! of revolution taken from the lathe in `parts.rs`), a straight neck below
//! the throat and the sliding gate plate that closes it.
//!
//! Positions are in the *hopper frame*: x and z relative to the funnel axis
//! (world z = `AXIS_Z` + z), y is the world height.
//!
//! Beans keep [`WALL_CLEARANCE`] (half a bean's length, as the scripted pile
//! does) from the funnel wall, whatever their orientation, so none can poke
//! through it. A bean that is nevertheless found outside is pushed back in.

use super::geometry::BEAN_R;
use super::sim::{Audit, Hits, Scene, Sim};
use crate::roaster::parts::{HOPPER_FUNNEL, funnel_profile};
use bevy::prelude::*;

pub type HopperSim = Sim<HopperScene>;

/// World z of the funnel axis.
pub const AXIS_Z: f32 = 0.50;
pub const RIM_Y: f32 = 1.9558;
/// Where the gate plate's top surface is (beans rest on it while shut).
pub const GATE_Y: f32 = 1.553;
/// Local x of the gate lever pivot when shut, and how far the visible lever
/// slides when fully open (see `controls.rs`).
pub const GATE_REST_X: f32 = 0.06;
pub const GATE_TRAVEL: f32 = 0.05;
/// The plate slides this far (m) between shut and open (`p` = 0..1).
const PLATE_SLIDE: f32 = 0.14;
const PLATE_HALF: Vec3 = Vec3::new(0.075, 0.003, 0.075);
/// Beans below this height have dropped into the drum (hidden in the housing).
pub const EXIT_Y: f32 = 1.515;
/// Half the demo bean's length: the least a bean may come to the wall.
pub const WALL_CLEARANCE: f32 = 0.5 * 0.011 * 2.5;
/// The pile's top stays this far under the rim.
const PILE_FREEBOARD: f32 = 0.05;

/// Inner wall of the funnel from the rim down to the throat, then the neck
/// down to the gate, as (radius, height) points.
fn wall_polyline() -> Vec<Vec2> {
    let (throat_y, rim_r, throat_r, wall) = HOPPER_FUNNEL;
    let p = funnel_profile(throat_y, RIM_Y, rim_r, throat_r, wall);
    // Same slice as the scripted pile's test: after the outer wall and rim,
    // the inner wall from the rim to the throat.
    let mut inner: Vec<Vec2> = p[p.len() - 13..p.len() - 1].to_vec();
    // A tall safety wall above the rim, and the neck below the throat.
    let top = *inner.first().expect("profile has points");
    inner.insert(0, Vec2::new(top.x, RIM_Y + 0.6));
    let bottom = *inner.last().expect("profile has points");
    inner.push(Vec2::new(bottom.x, EXIT_Y - 0.05));
    // Order bottom to top so segment directions point up.
    inner.reverse();
    inner
}

pub struct HopperScene {
    /// Gate progress 0 (shut) .. 1 (open).
    p: f32,
    plate_vel: f32,
    segs: Vec<(Vec2, Vec2)>,
    /// Wall radius by height: `table[k]` is at `TABLE_Y0 + k * TABLE_DY`.
    table: Vec<f32>,
    gravity: f32,
}

const TABLE_Y0: f32 = EXIT_Y - 0.05;
const TABLE_DY: f32 = 0.0005;

impl HopperScene {
    pub fn new(gravity: f32) -> Self {
        let poly = wall_polyline();
        let segs: Vec<(Vec2, Vec2)> = poly.windows(2).map(|w| (w[0], w[1])).collect();
        let top = RIM_Y + 0.6;
        let n = ((top - TABLE_Y0) / TABLE_DY) as usize + 2;
        let table = (0..n)
            .map(|k| radius_on(&segs, TABLE_Y0 + k as f32 * TABLE_DY))
            .collect();
        Self {
            p: f32::NAN,
            plate_vel: 0.0,
            segs,
            table,
            gravity,
        }
    }

    /// Closes the gate plate at once (no velocity).
    pub fn snap_shut(&mut self) {
        self.p = 0.0;
        self.plate_vel = 0.0;
    }

    /// Wall radius at height `y` (clamped to the profile's ends).
    pub fn wall_radius(&self, y: f32) -> f32 {
        let f = ((y - TABLE_Y0) / TABLE_DY).max(0.0);
        let k = (f as usize).min(self.table.len() - 2);
        let t = (f - k as f32).min(1.0);
        self.table[k] + (self.table[k + 1] - self.table[k]) * t
    }

    /// Shortest distance from the point (`d`, `y`) in the meridian plane to
    /// the wall, and the unit vector from the wall point towards it.
    pub fn wall_distance(&self, d: f32, y: f32) -> (f32, Vec2) {
        let q = Vec2::new(d, y);
        let mut best = (f32::MAX, Vec2::X);
        for &(a, b) in &self.segs {
            let ab = b - a;
            let t = ((q - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let c = a + ab * t;
            let w = q - c;
            let dist = w.length();
            if dist < best.0 {
                best = (dist, if dist > 1e-9 { w / dist } else { Vec2::X });
            }
        }
        best
    }

    /// Largest radius at which a bean's centre at height `y` keeps `clear`
    /// from the wall (a little conservative: the wall below counts).
    pub fn centre_limit(&self, y: f32, clear: f32) -> f32 {
        (self.wall_radius(y - clear) - clear).max(0.0)
    }

    fn plate(&self) -> crate::roaster::physics::geometry::Obb {
        let slide = self.p.max(0.0) * PLATE_SLIDE;
        crate::roaster::physics::geometry::Obb {
            centre: Vec3::new(slide, GATE_Y - PLATE_HALF.y, 0.0),
            rot: Mat3::IDENTITY,
            half: PLATE_HALF,
        }
    }
}

/// Radius of the polyline at height `y` (it is monotone in `y`).
fn radius_on(segs: &[(Vec2, Vec2)], y: f32) -> f32 {
    for &(a, b) in segs {
        if y >= a.y && y <= b.y {
            let t = if b.y > a.y {
                (y - a.y) / (b.y - a.y)
            } else {
                0.0
            };
            return a.x + (b.x - a.x) * t;
        }
    }
    if y < segs[0].0.y {
        segs[0].0.x
    } else {
        segs[segs.len() - 1].1.x
    }
}

impl Scene for HopperScene {
    fn gravity(&self) -> f32 {
        self.gravity
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let r = HOPPER_FUNNEL.1 + 0.02;
        (
            Vec3::new(-r, EXIT_Y - 0.02, -r),
            Vec3::new(r, RIM_Y + 0.1, r),
        )
    }

    fn value(&self) -> f32 {
        self.p
    }

    fn move_to(&mut self, u: f32, dt: f32) {
        let u = u.clamp(0.0, 1.0);
        self.plate_vel = if self.p.is_nan() {
            0.0
        } else {
            (u - self.p) * PLATE_SLIDE / dt
        };
        self.p = u;
    }

    fn moving_top(&self) -> f32 {
        GATE_Y + WALL_CLEARANCE
    }

    fn static_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        use super::geometry::Contact;
        let clear = WALL_CLEARANCE.max(r);
        let d = (p.x * p.x + p.z * p.z).sqrt();
        let inside_r = self.wall_radius(p.y);
        // Quick reject: nothing within reach of the wall.
        if d + clear + 0.001 < self.wall_radius(p.y - clear) {
            return;
        }
        let radial = if d > 1e-6 {
            Vec3::new(p.x, 0.0, p.z) / d
        } else {
            Vec3::X
        };
        if d >= inside_r {
            // Outside the wall (should not happen): bring it back inside.
            out.push(
                Some(Contact {
                    normal: -radial,
                    depth: d - (inside_r - clear),
                }),
                Vec3::ZERO,
            );
            return;
        }
        let (dist, n) = self.wall_distance(d, p.y);
        if dist < clear {
            out.push(
                Some(Contact {
                    normal: radial * n.x + Vec3::Y * n.y,
                    depth: clear - dist,
                }),
                Vec3::ZERO,
            );
        }
    }

    fn moving_contacts(&self, p: Vec3, r: f32, out: &mut Hits) {
        out.push(
            super::geometry::sphere_obb(p, r, &self.plate()),
            Vec3::new(self.plate_vel, 0.0, 0.0),
        );
    }

    fn exits(&self, p: Vec3) -> bool {
        p.y < EXIT_Y
    }

    fn audit(&self, p: Vec3, r: f32) -> Audit {
        let d = (p.x * p.x + p.z * p.z).sqrt();
        Audit {
            below_floor: self.p < 0.01 && p.y < GATE_Y - r,
            outside_wall: d > self.wall_radius(p.y) || p.y > RIM_Y,
            in_moving: self.plate().contains(p),
        }
    }
}

/// Smallest bean radius the pile may shrink to (half the real one).
const MIN_PILE_R: f32 = 0.5 * BEAN_R;

/// Bean radius and starting slots for a hopper of `count` beans: the
/// physical radius when they fit, smaller (so the pile still fits the
/// funnel) when there are many. If even the smallest radius cannot hold them
/// all, the slots that do fit are returned (fewer than `count`) and the
/// caller leaves the rest out rather than stacking them on one spot.
pub fn pile_layout(scene: &HopperScene, count: usize) -> (f32, Vec<Vec3>) {
    let mut r = BEAN_R;
    loop {
        let (slots, fits) = fill_slots(scene, count, r);
        if fits || r * 0.97 < MIN_PILE_R {
            return (r, slots);
        }
        r *= 0.97;
    }
}

/// Positions of `count` beans packed in a hex lattice from the gate up, each
/// layer clipped to the funnel; `None` when the pile would rise above the
/// freeboard line. Bottom layers come first.
#[cfg(test)]
pub fn pile_slots(scene: &HopperScene, count: usize, r: f32) -> Option<Vec<Vec3>> {
    let (slots, fits) = fill_slots(scene, count, r);
    fits.then_some(slots)
}

/// As [`pile_slots`], but returns what fitted and whether that was all.
fn fill_slots(scene: &HopperScene, count: usize, r: f32) -> (Vec<Vec3>, bool) {
    let rmax = r * 1.08;
    let s = 2.0 * rmax * 1.04;
    let dy = s * 0.8;
    let clear = WALL_CLEARANCE.max(rmax);
    let top = RIM_Y - PILE_FREEBOARD;
    let mut out = Vec::with_capacity(count);
    let mut layer = 0;
    while out.len() < count {
        let y = GATE_Y + rmax * 1.05 + layer as f32 * dy;
        if y > top {
            return (out, false);
        }
        let limit = scene.centre_limit(y, clear);
        let shift = if layer % 2 == 1 {
            Vec2::new(s * 0.5, s * 0.289)
        } else {
            Vec2::ZERO
        };
        let n = (limit / s).ceil() as i32 + 1;
        let mut row: Vec<Vec3> = Vec::new();
        for j in -n..=n {
            for i in -n..=n {
                let x = (i as f32 + 0.5 * (j & 1) as f32) * s + shift.x;
                let z = j as f32 * s * 0.866 + shift.y;
                if x.hypot(z) <= limit {
                    row.push(Vec3::new(x, y, z));
                }
            }
        }
        // A partial top layer fills from the middle outwards.
        row.sort_by(|a, b| (a.x.hypot(a.z)).total_cmp(&b.x.hypot(b.z)));
        let room = count - out.len();
        out.extend(row.into_iter().take(room));
        layer += 1;
        if layer > 400 {
            return (out, false);
        }
    }
    (out, true)
}
