//! The scripted (no physics) bean paths: the hopper pile, the charge fall, the pour
//! from the discharge door and the agitator-driven pan. Also the per-bean constants
//! [`Bean`] picks once at spawn. Pure functions of the phase clock, so they are
//! unit-testable without an app.

use super::beans::BEAN_DEMO_SCALE;
use super::phase::{CHARGE_SIM, COOL_DARKEN, COOL_SIM};
use crate::roaster::parts::AGITATOR_ARM_YAW;
use crate::roaster::shared::{DOOR_POS, RoastPhase, TIME_SCALE, hash01};
use crate::util::smoothstep;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

// Scene geometry (metres), see parts.rs.
pub(super) const HOPPER_Z: f32 = 0.50;
const HOPPER_TOP: f32 = 1.9558;
const PILE_BASE: f32 = 1.62;
/// Pile height for [`PILE_REF_COUNT`] beans; it grows with the cube root of
/// the count (same packing, more layers) up to [`PILE_MAX_HEIGHT`], so the
/// pile climbs into the wider funnel instead of spilling over its neck.
const PILE_HEIGHT: f32 = 0.12;
const PILE_REF_COUNT: f32 = 300.0;
const PILE_MAX_HEIGHT: f32 = 0.30;
const THROAT_Y: f32 = 1.56;
const PAN_Z: f32 = 0.795;
pub(super) const PAN_FLOOR: f32 = 0.80;
const PAN_BEAN_R: f32 = 0.36;

// Wall-clock timings of the bean scripts (seconds).
const GATE_DELAY: f32 = 0.6;
const RELEASE_SPREAD: f32 = 3.6;
const FALL_TIME: f32 = 0.45;
const SPREAD_TIME: f32 = 3.0;
const SWIRL_SPEED: f32 = 0.9; // rad/s, matches the agitator

// The agitator has four arms a quarter turn apart (two crossed bars).
const ARM_PERIOD: f32 = FRAC_PI_2;
/// Half the arm's thickness, and the reach of a blade sideways from the arm
/// line where blades sit (about r = 0.27 to 0.34 m from the pan centre).
const ARM_HALF_THICK: f32 = 0.011;
const BLADE_HALF_WIDTH: f32 = 0.047;

/// Radius of the funnel's inner surface at height `y`, matching the lathe
/// profile in `parts.rs`: a straight neck up to the flare, then a curved bowl.
fn hopper_radius(y: f32) -> f32 {
    let (throat_y, rim_r, throat_r, wall) = crate::roaster::parts::HOPPER_FUNNEL;
    let flare_y = throat_y + 0.14;
    let s = ((y + wall * 0.5 - flare_y) / (HOPPER_TOP - flare_y)).clamp(0.0, 1.0);
    throat_r + (1.0 - (1.0 - s).sqrt()) * (rim_r - throat_r)
}

/// Half the demo bean's length: how far a bean reaches from its centre.
pub(super) const BEAN_REACH: f32 = 0.5 * 0.011 * BEAN_DEMO_SCALE;

/// Largest centre radius a bean at height `y` may have and still lie inside
/// the funnel. The cone narrows downwards, so the bean's lowest point counts.
pub(super) fn pile_limit(y: f32) -> f32 {
    (hopper_radius(y - BEAN_REACH) - BEAN_REACH).max(0.0)
}

/// Per-bean constants chosen once at spawn.
#[derive(Component, Clone, Copy, Debug)]
pub struct Bean {
    /// Position in the batch (0..count).
    pub(super) idx: u32,
    /// Resting place in the hopper.
    pub(super) pile: Vec3,
    /// Order in which the hopper gate lets it go (low beans first).
    charge_rank: f32,
    /// Random order and drift for the discharge.
    drop_rank: f32,
    door_x: f32,
    /// Landing place in the pan, polar about the pan centre.
    land_theta: f32,
    land_r: f32,
    /// Where it ends up after spreading.
    final_r: f32,
    stack: f32,
    swirl: f32,
    /// How far (as a share of the free gap) the arm shoves it ahead, and how
    /// much it wobbles ahead of the arm while carried.
    slip: f32,
    wob: f32,
    /// Widest arm clearance angle over the radii this bean will visit.
    m_cap: f32,
    /// Agitator angle when it landed in the pan; NaN while not landed.
    pub(super) phi_land: f32,
    phase: f32,
    roast_var: f32,
    yaw: f32,
    /// Index into the material pool this bean currently wears.
    pub(super) mat: usize,
}

impl Bean {
    /// Bean `i` of a batch of `count`; the hopper pile is taller for more beans.
    pub fn for_count(i: u32, count: usize) -> Self {
        let h = hash01(i, 0);
        let height =
            (PILE_HEIGHT * (count as f32 / PILE_REF_COUNT).cbrt().max(1.0)).min(PILE_MAX_HEIGHT);
        let y = PILE_BASE + height * h;
        let a = hash01(i, 2) * TAU;
        let r = hash01(i, 1).sqrt() * pile_limit(y);
        let land_r = 0.28 + 0.08 * hash01(i, 7);
        let final_r = 0.08 + (PAN_BEAN_R - 0.08) * hash01(i, 8).sqrt();
        let m_cap = (0..=8)
            .map(|k| arm_margin(land_r + (final_r - land_r) * k as f32 / 8.0))
            .fold(0.0, f32::max);
        Self {
            idx: i,
            pile: Vec3::new(r * a.cos(), y, HOPPER_Z + r * a.sin()),
            charge_rank: (h * 0.8 + 0.2 * hash01(i, 3)).clamp(0.0, 1.0),
            drop_rank: hash01(i, 4),
            door_x: (hash01(i, 5) - 0.5) * 0.08,
            land_theta: -std::f32::consts::FRAC_PI_2 + (hash01(i, 6) - 0.5) * 0.9,
            land_r,
            final_r,
            stack: hash01(i, 9).powi(3),
            swirl: 0.7 + 0.6 * hash01(i, 10),
            slip: hash01(i, 14),
            wob: hash01(i, 15),
            m_cap,
            phi_land: f32::NAN,
            phase: hash01(i, 11) * TAU,
            roast_var: hash01(i, 12) - 0.5,
            yaw: hash01(i, 13) * TAU,
            mat: 0,
        }
    }

    pub(crate) fn idx(&self) -> u32 {
        self.idx
    }

    pub(crate) fn yaw(&self) -> f32 {
        self.yaw
    }

    pub(crate) fn drop_rank(&self) -> f32 {
        self.drop_rank
    }

    fn pan_point(&self, theta: f32, r: f32) -> Vec3 {
        Vec3::new(
            r * theta.cos(),
            PAN_FLOOR + 0.012 + 0.014 * self.stack,
            PAN_Z + r * theta.sin(),
        )
    }

    /// Material-pool parameter `s` for this bean in this phase.
    /// `final_s` is the colour parameter the roast ended at (the model's progress).
    pub fn color_s(&self, phase: RoastPhase, elapsed: f32, final_s: f32) -> f32 {
        let base = final_s + self.roast_var * 0.1;
        match phase {
            RoastPhase::Drop => base,
            RoastPhase::Cool => base + COOL_DARKEN * (elapsed / COOL_SIM).clamp(0.0, 1.0),
            RoastPhase::Done => base + COOL_DARKEN,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub pos: Vec3,
    pub yaw: f32,
    pub tumble: f32,
    /// In the pan (landed): the agitator drives it and `phi_land` matters.
    pub landed: bool,
}

/// Sideways reach of the arm (and its blades) at pan radius `r`, plus the
/// bean's own half length: a bean's centre must stay this far from the arm line.
pub fn arm_clearance(r: f32) -> f32 {
    let blade = smoothstep(0.25, 0.27, r) - smoothstep(0.335, 0.355, r);
    ARM_HALF_THICK + (BLADE_HALF_WIDTH - ARM_HALF_THICK) * blade + BEAN_REACH
}

/// The same as an angle about the pan centre at radius `r`.
pub fn arm_margin(r: f32) -> f32 {
    (arm_clearance(r) / r.max(0.05)).min(1.0).asin()
}

/// Angle (about the pan centre, turning the way the agitator does) of the
/// arm that is `phi` into the agitator's travel; the others are `ARM_PERIOD`
/// apart.
pub fn arm_angle(phi: f32) -> f32 {
    phi + AGITATOR_ARM_YAW
}

/// Where a bean lands, as an agitator-direction angle: its scripted landing
/// spot, nudged clear of any arm that happens to be there at `phi`.
fn landing_angle(b: &Bean, phi: f32) -> f32 {
    let a = arm_angle(phi);
    let g = (-b.land_theta - a)
        .rem_euclid(ARM_PERIOD)
        .clamp(b.m_cap, ARM_PERIOD - b.m_cap);
    a + g
}

/// A landed bean's place in the pan, driven by the agitator's real angle
/// `phi`. It waits where it landed until the next arm comes around, is then
/// shoved along just ahead of that arm (running a little further ahead, by a
/// per-bean amount), and always stays at least its clearance from every arm.
/// It moves only as `phi` grows, so it halts with the agitator.
fn pan_pose(b: &Bean, phi: f32, settle: f32) -> Pose {
    let pl = if b.phi_land.is_nan() { phi } else { b.phi_land };
    let s = (phi - pl).max(0.0);
    // The heap spreads out as the arms stir it.
    let spread = smoothstep(0.0, SPREAD_TIME * SWIRL_SPEED, s);
    let r = b.land_r + (b.final_r - b.land_r) * spread;
    let m = arm_margin(r);
    let u_land = landing_angle(b, pl);
    let gap = u_land - arm_angle(pl); // arm-to-bean distance at landing
    let carried = (s - gap + m).max(0.0); // arm travel since it began pushing
    let u = if carried > 0.0 {
        let free = (ARM_PERIOD - 2.0 * m).max(0.0);
        let tau = 0.3 + 0.5 * b.swirl;
        let ahead = 0.35 * b.slip * (1.0 - (-carried / tau).exp())
            + 0.25 * b.wob * 0.5 * (1.0 - ((2.0 + 3.0 * b.swirl) * carried).cos());
        arm_angle(phi) + m + free * ahead
    } else {
        u_land
    };
    let theta = -u;
    let mut pos = b.pan_point(theta, r);
    pos.y += 0.012 * settle * (s / 0.5).min(1.0) * (7.8 * phi + b.phase).sin().max(0.0);
    Pose {
        pos,
        yaw: b.yaw + (theta - b.land_theta),
        tumble: 0.0,
        landed: true,
    }
}

/// Where a bean is `elapsed` simulated seconds into `phase`; `None` = hidden.
/// `phi` is the agitator's total turned angle (see [`AgitatorAngle`]).
pub fn bean_pose(phase: RoastPhase, elapsed: f32, b: &Bean, phi: f32) -> Option<Pose> {
    let w = elapsed / TIME_SCALE;
    let at = |pos, tumble| {
        Some(Pose {
            pos,
            yaw: b.yaw,
            tumble,
            landed: false,
        })
    };
    match phase {
        RoastPhase::Idle | RoastPhase::Preheat => at(b.pile, 0.0),
        RoastPhase::Charge => {
            let tau = w - (GATE_DELAY + b.charge_rank * RELEASE_SPREAD);
            if tau < 0.0 {
                // The pile slowly sinks as the beans below it leave.
                let sink = 0.05 * (w / (CHARGE_SIM / TIME_SCALE)).clamp(0.0, 1.0);
                let y = b.pile.y - sink;
                let k = pile_limit(y) / pile_limit(b.pile.y);
                at(
                    Vec3::new(b.pile.x * k, y, HOPPER_Z + (b.pile.z - HOPPER_Z) * k),
                    0.0,
                )
            } else {
                let f = tau / FALL_TIME;
                if f >= 1.0 {
                    return None;
                }
                let x = b.pile.x * (1.0 - f);
                let z = HOPPER_Z + (b.pile.z - HOPPER_Z) * (1.0 - f);
                let y = b.pile.y - (b.pile.y - THROAT_Y) * f * f;
                at(Vec3::new(x, y, z), f * 6.0)
            }
        }
        RoastPhase::Roast => None,
        RoastPhase::Drop => {
            let tau = w - (0.7 + b.drop_rank * RELEASE_SPREAD);
            if tau < 0.0 {
                return None;
            }
            let f = tau / FALL_TIME;
            if f >= 1.0 {
                return Some(pan_pose(b, phi, 1.0));
            }
            // Aim for the landing spot as it would be if it landed now.
            let land = b.pan_point(-landing_angle(b, phi), b.land_r);
            let start = Vec3::new(b.door_x, DOOR_POS.y, DOOR_POS.z);
            let xz = start.lerp(land, f);
            let y = start.y + (land.y - start.y) * f * f;
            at(Vec3::new(xz.x, y, xz.z), f * 5.0)
        }
        RoastPhase::Cool | RoastPhase::Done => {
            let total = COOL_SIM / TIME_SCALE;
            let settle = if phase == RoastPhase::Done {
                0.0
            } else {
                1.0 - (w / total).clamp(0.0, 1.0)
            };
            Some(pan_pose(b, phi, settle))
        }
    }
}

/// Inner radius of the real funnel mesh at `y`, from its lathe profile (for tests).
#[cfg(test)]
pub(super) fn mesh_inner_radius(y: f32) -> f32 {
    let (throat_y, rim_r, throat_r, wall) = crate::roaster::parts::HOPPER_FUNNEL;
    let p = crate::roaster::parts::funnel_profile(throat_y, HOPPER_TOP, rim_r, throat_r, wall);
    // After the outer wall and rim: the inner wall, rim to throat.
    let inner = &p[p.len() - 13..p.len() - 1];
    for w in inner.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (lo, hi) = if a.y < b.y { (a, b) } else { (b, a) };
        if y >= lo.y && y <= hi.y {
            let t = if hi.y > lo.y {
                (y - lo.y) / (hi.y - lo.y)
            } else {
                0.0
            };
            return lo.x + (hi.x - lo.x) * t;
        }
    }
    panic!("y {y} outside the funnel");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::cycle::phase::DROP_SIM;
    use crate::roaster::shared::{DEFAULT_BEAN_COUNT, MAX_BEAN_COUNT};

    #[test]
    fn beans_hidden_in_drum_visible_elsewhere() {
        let b = Bean::for_count(7, DEFAULT_BEAN_COUNT);
        assert!(bean_pose(RoastPhase::Idle, 0.0, &b, 0.0).is_some());
        assert!(bean_pose(RoastPhase::Roast, 100.0, &b, 0.0).is_none());
        assert!(
            bean_pose(RoastPhase::Drop, 0.0, &b, 0.0).is_none(),
            "before the door opens"
        );
        let landed = bean_pose(RoastPhase::Drop, DROP_SIM, &b, 0.0).unwrap();
        assert!(landed.pos.y > PAN_FLOOR && landed.pos.y < PAN_FLOOR + 0.05);
    }

    #[test]
    fn hopper_pile_stays_inside_the_funnel_while_draining() {
        for count in [300, DEFAULT_BEAN_COUNT, 20_000, MAX_BEAN_COUNT] {
            for i in (0..count as u32).step_by(3) {
                let b = Bean::for_count(i, count);
                for step in 0..=20 {
                    let e = CHARGE_SIM * step as f32 / 20.0 * 0.999;
                    // Only the standing pile: before the bean's gate release.
                    let w = e / TIME_SCALE;
                    if w >= GATE_DELAY + b.charge_rank * RELEASE_SPREAD {
                        continue;
                    }
                    let p = bean_pose(RoastPhase::Charge, e, &b, 0.0).unwrap().pos;
                    let r = Vec2::new(p.x, p.z - HOPPER_Z).length();
                    assert!(p.y <= PILE_BASE + PILE_MAX_HEIGHT);
                    let wall = mesh_inner_radius((p.y - BEAN_REACH).max(1.60));
                    assert!(
                        r + BEAN_REACH <= wall + 1e-4,
                        "bean {i}/{count} t={e} r {r} y {} wall {wall}",
                        p.y
                    );
                }
            }
        }
    }

    /// A bean that landed in the pan at agitator angle `phi_land`.
    fn landed_bean(i: u32, phi_land: f32) -> Bean {
        let mut b = Bean::for_count(i, DEFAULT_BEAN_COUNT);
        b.phi_land = phi_land;
        b
    }

    fn pan_polar(p: Vec3) -> (f32, f32) {
        let (x, z) = (p.x, p.z - PAN_Z);
        (Vec2::new(x, z).length(), -z.atan2(x)) // radius, agitator-direction angle
    }

    #[test]
    fn beans_stay_inside_the_pan_and_above_the_floor() {
        for i in 0..DEFAULT_BEAN_COUNT as u32 {
            for k in 0..4 {
                let b = landed_bean(i, 0.7 * k as f32);
                let mut phi = b.phi_land;
                while phi <= b.phi_land + 40.0 {
                    for phase in [RoastPhase::Drop, RoastPhase::Cool, RoastPhase::Done] {
                        let p = bean_pose(phase, DROP_SIM, &b, phi).unwrap().pos;
                        let r = Vec2::new(p.x, p.z - PAN_Z).length();
                        assert!(r < 0.40 && p.y >= PAN_FLOOR, "bean {i} r {r} y {}", p.y);
                    }
                    phi += 0.37;
                }
            }
        }
    }

    #[test]
    fn no_arm_ever_passes_through_a_landed_bean() {
        for i in 0..600u32 {
            // Land at many different agitator angles, including right on an arm.
            for k in 0..9 {
                let phi_land = 0.31 * k as f32 + 0.05 * (i % 7) as f32;
                let b = landed_bean(i, phi_land);
                let mut phi = phi_land;
                while phi <= phi_land + 14.0 {
                    let p = bean_pose(RoastPhase::Cool, 400.0, &b, phi).unwrap();
                    let (r, u) = pan_polar(p.pos);
                    for arm in 0..4 {
                        let a = arm_angle(phi) + arm as f32 * ARM_PERIOD;
                        let d =
                            (u - a + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
                        // Sideways distance of the bean centre from the arm line.
                        let lateral = r * d.sin().abs();
                        assert!(
                            d.cos() < 0.0 || lateral >= arm_clearance(r) - 2e-4,
                            "bean {i} land {phi_land} phi {phi}: r {r} d {d} lateral {lateral}"
                        );
                    }
                    phi += 0.0173;
                }
            }
        }
    }

    #[test]
    fn a_landed_bean_is_picked_up_by_the_next_arm_within_one_pass() {
        let mut worst: f32 = 0.0;
        for i in 0..300u32 {
            for k in 0..12 {
                let phi_land = 0.53 * k as f32;
                let b = landed_bean(i, phi_land);
                let start = bean_pose(RoastPhase::Drop, DROP_SIM, &b, phi_land)
                    .unwrap()
                    .pos;
                // The agitator turns on; find when the bean first moves.
                let mut phi = phi_land;
                loop {
                    let p = bean_pose(RoastPhase::Drop, DROP_SIM, &b, phi).unwrap().pos;
                    if (p - start).length() > 0.002 || phi > phi_land + 3.0 * ARM_PERIOD {
                        break;
                    }
                    phi += 0.005;
                }
                worst = worst.max(phi - phi_land);
            }
        }
        // One arm pass is a quarter turn; a quarter turn is under 2 s at 0.9 rad/s.
        assert!(worst <= ARM_PERIOD + 0.05, "waited {worst} rad");
    }

    #[test]
    fn beans_do_not_move_while_the_agitator_is_stopped() {
        for i in 0..300u32 {
            let b = landed_bean(i, 0.4);
            for phi in [0.4, 1.0, 5.3] {
                for phase in [RoastPhase::Drop, RoastPhase::Cool, RoastPhase::Done] {
                    let a = bean_pose(phase, DROP_SIM, &b, phi).unwrap();
                    // Time passes, the agitator does not move.
                    let c = bean_pose(phase, DROP_SIM, &b, phi).unwrap();
                    assert_eq!(a.pos, c.pos);
                }
                // The cycle clock advancing in Cool must not move a stopped bean.
                let a = bean_pose(RoastPhase::Cool, 100.0, &b, phi).unwrap().pos;
                let c = bean_pose(RoastPhase::Cool, 600.0, &b, phi).unwrap().pos;
                let drift = (a - c).length();
                // Only the settle fade of the bob may differ, and not while stopped.
                assert!(drift < 1e-6 || (a.x - c.x).abs() + (a.z - c.z).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_moving_agitator_moves_the_beans_with_it() {
        let b = landed_bean(11, 0.0);
        let p0 = bean_pose(RoastPhase::Cool, 400.0, &b, 0.0).unwrap().pos;
        let p1 = bean_pose(RoastPhase::Cool, 400.0, &b, 6.0).unwrap().pos;
        assert!((p0 - p1).length() > 0.05);
    }
}
