//! Animated roast cycle: Idle → Preheat → Charge → Roast → Drop → Cool → Done.
//!
//! The cycle never moves roaster parts itself. It *sends* [`RoasterCommand`]s
//! and reads [`RoasterControls`]; the controls plugin animates the gates,
//! drum and agitator. This module adds the beans (one shared mesh, a small
//! pool of materials, scripted kinematic paths, no physics). The readout and
//! buttons live in `crate::ui`. Temperatures are for looks only.
//!
//! `Enter` starts the cycle, skips to the next phase, or resets after `Done`;
//! `Esc` aborts with an emergency stop. Both are [`CycleAction`] messages.

use super::bean_material::{BeanExt, BeanMaterial, BeanPalette};
use super::controls::{AgitatorAngle, RoasterCommand, RoasterControls, drive_rotors};
use super::parts::AGITATOR_ARM_YAW;
use super::physics::PhysicsMode;
use super::settings::{Applied, BeanSettling, Settings, SettingsRequest, apply, sim_dt};
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

/// The reference demo speed: simulated seconds per wall-clock second at the default
/// setting. A 9-minute roast takes 45 s. Every scripted timing below (gate delays, the
/// pour, the trier samples) is written in seconds at this speed, so they scale with the
/// phase when the speed setting changes ([`Settings::speed`], applied in [`drive_cycle`]):
/// the whole choreography just plays faster or slower, and a speed change mid-phase
/// never makes anything jump.
pub const TIME_SCALE: f32 = 12.0;
/// Phase lengths in *simulated* seconds.
const PREHEAT_SIM: f32 = 72.0;
const CHARGE_SIM: f32 = 72.0;
const ROAST_SIM: f32 = 540.0;
const DROP_SIM: f32 = 72.0;
const COOL_SIM: f32 = 168.0;

const AMBIENT: f32 = 25.0;
const CHARGE_TEMP: f32 = 200.0;
const TURNING_POINT_TEMP: f32 = 90.0;
const TURNING_POINT_SIM: f32 = 70.0;
const DROP_TEMP: f32 = 205.0;
const FIRST_CRACK_TEMP: f32 = 196.0;

/// Default number of beans (a demo-scale batch; a real 12 kg one is ~80,000).
/// Beans in the hidden drum are simply hidden.
const DEFAULT_BEAN_COUNT: usize = 3_000;
/// Hard ceiling for `COFFEEVISUAL_BEANS`, so a typo cannot spawn millions.
const MAX_BEAN_COUNT: usize = 200_000;
/// Beans are drawn this much bigger than life (11 mm) so they read on screen.
const BEAN_DEMO_SCALE: f32 = 2.5;
const COLOR_STEPS: usize = 40;
/// Per-bean material variants for each colour step: (brightness factor, roughness offset).
const BEAN_VARIANTS: usize = 4;
const BEAN_VARIANT_TWEAKS: [(f32, f32); BEAN_VARIANTS] =
    [(1.0, 0.0), (0.88, 0.05), (1.1, -0.05), (0.95, 0.08)];

// Scene geometry (metres), see parts.rs.
const HOPPER_Z: f32 = 0.50;
const HOPPER_TOP: f32 = 1.9558;
const PILE_BASE: f32 = 1.62;
/// Pile height for [`PILE_REF_COUNT`] beans; it grows with the cube root of
/// the count (same packing, more layers) up to [`PILE_MAX_HEIGHT`], so the
/// pile climbs into the wider funnel instead of spilling over its neck.
const PILE_HEIGHT: f32 = 0.12;
const PILE_REF_COUNT: f32 = 300.0;
const PILE_MAX_HEIGHT: f32 = 0.30;
const THROAT_Y: f32 = 1.56;
pub(super) const DOOR_POS: Vec3 = Vec3::new(0.0, 1.07, 0.43);
const PAN_Z: f32 = 0.795;
const PAN_FLOOR: f32 = 0.80;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RoastPhase {
    #[default]
    Idle,
    Preheat,
    Charge,
    Roast,
    Drop,
    Cool,
    Done,
}

impl RoastPhase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Preheat => "PREHEAT",
            Self::Charge => "CHARGE",
            Self::Roast => "ROAST",
            Self::Drop => "DROP",
            Self::Cool => "COOL",
            Self::Done => "DONE",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Idle => Self::Preheat,
            Self::Preheat => Self::Charge,
            Self::Charge => Self::Roast,
            Self::Roast => Self::Drop,
            Self::Drop => Self::Cool,
            Self::Cool => Self::Done,
            Self::Done => Self::Idle,
        }
    }

    /// Simulated length; `None` waits for the operator.
    pub fn duration(self) -> Option<f32> {
        match self {
            Self::Idle | Self::Done => None,
            Self::Preheat => Some(PREHEAT_SIM),
            Self::Charge => Some(CHARGE_SIM),
            Self::Roast => Some(ROAST_SIM),
            Self::Drop => Some(DROP_SIM),
            Self::Cool => Some(COOL_SIM),
        }
    }
}

/// State of the roast cycle.
#[derive(Resource, Debug)]
pub struct RoastCycle {
    pub phase: RoastPhase,
    /// Simulated seconds since the phase began.
    pub elapsed: f32,
    last_desired: RoasterControls,
}

impl Default for RoastCycle {
    fn default() -> Self {
        Self {
            phase: RoastPhase::Idle,
            elapsed: 0.0,
            last_desired: desired_controls(RoastPhase::Idle, 0.0),
        }
    }
}

impl RoastCycle {
    fn enter(&mut self, phase: RoastPhase) {
        self.phase = phase;
        self.elapsed = 0.0;
    }

    /// Enter key: start from Idle, skip ahead mid-cycle, reset from Done.
    pub fn press_enter(&mut self) {
        self.enter(self.phase.next());
    }

    /// Esc: back to Idle at once (the caller sends the emergency stop).
    pub fn abort(&mut self) {
        self.enter(RoastPhase::Idle);
    }

    /// Advances by `dt` simulated seconds, rolling over phase boundaries.
    pub fn step(&mut self, dt: f32) {
        self.elapsed += dt;
        while let Some(d) = self.phase.duration() {
            if self.elapsed < d {
                break;
            }
            let carry = self.elapsed - d;
            self.enter(self.phase.next());
            self.elapsed = carry;
        }
    }

    /// Simulated seconds on the roast timer (starts at charge, stops at drop).
    pub fn roast_clock(&self) -> f32 {
        match self.phase {
            RoastPhase::Charge => self.elapsed,
            RoastPhase::Roast => CHARGE_SIM + self.elapsed,
            RoastPhase::Drop | RoastPhase::Cool | RoastPhase::Done => CHARGE_SIM + ROAST_SIM,
            _ => 0.0,
        }
    }

    pub fn temperature(&self) -> f32 {
        bean_temp(self.phase, self.elapsed)
    }

    /// Commands that bring the machine to what the current phase wants.
    /// Only fields whose wanted value *changed* since the last call are
    /// touched, so a manual toggle is not fought every frame.
    pub fn sync(&mut self, current: &RoasterControls) -> Vec<RoasterCommand> {
        use RoasterCommand::*;
        let want = desired_controls(self.phase, self.elapsed);
        let fields: [Field; 5] = [
            (|c| c.hopper_gate_open, ToggleHopperGate),
            (|c| c.discharge_gate_open, ToggleDischarge),
            (|c| c.trier_out, ToggleTrier),
            (|c| c.drum_running, ToggleDrum),
            (|c| c.agitator_running, ToggleAgitator),
        ];
        let mut out = Vec::new();
        for (get, cmd) in fields {
            if get(&want) != get(&self.last_desired) && get(current) != get(&want) {
                out.push(cmd);
            }
        }
        self.last_desired = want;
        out
    }
}

type Field = (fn(&RoasterControls) -> bool, RoasterCommand);

/// What the machine should be doing `elapsed` simulated seconds into `phase`.
pub fn desired_controls(phase: RoastPhase, elapsed: f32) -> RoasterControls {
    let w = elapsed / TIME_SCALE;
    let mut c = RoasterControls {
        hopper_gate_open: false,
        discharge_gate_open: false,
        trier_out: false,
        drum_running: false,
        agitator_running: false,
    };
    match phase {
        RoastPhase::Idle | RoastPhase::Done => {}
        RoastPhase::Preheat => c.drum_running = true,
        RoastPhase::Charge => {
            c.drum_running = true;
            c.hopper_gate_open = w < CHARGE_SIM / TIME_SCALE - 0.8;
        }
        RoastPhase::Roast => {
            c.drum_running = true;
            // Two trier samples, each pulled out for two seconds.
            let total = ROAST_SIM / TIME_SCALE;
            c.trier_out = [0.45, 0.8]
                .iter()
                .any(|f| (total * f..total * f + 2.0).contains(&w));
        }
        RoastPhase::Drop => {
            c.drum_running = true;
            c.discharge_gate_open = w < DROP_SIM / TIME_SCALE - 0.6;
        }
        RoastPhase::Cool => c.agitator_running = true,
    }
    c
}

/// Simulated bean temperature in °C: charge ≈200, turning point ≈90, drop ≈205.
pub fn roast_curve(t: f32) -> f32 {
    let t = t.clamp(0.0, ROAST_SIM);
    if t < TURNING_POINT_SIM {
        let x = 1.0 - t / TURNING_POINT_SIM;
        TURNING_POINT_TEMP + (CHARGE_TEMP - TURNING_POINT_TEMP) * x * x
    } else {
        let x = (t - TURNING_POINT_SIM) / (ROAST_SIM - TURNING_POINT_SIM);
        TURNING_POINT_TEMP + (DROP_TEMP - TURNING_POINT_TEMP) * (1.0 - (1.0 - x).powf(1.5))
    }
}

pub fn bean_temp(phase: RoastPhase, elapsed: f32) -> f32 {
    match phase {
        RoastPhase::Idle => AMBIENT,
        RoastPhase::Preheat => {
            let x = (elapsed / PREHEAT_SIM).clamp(0.0, 1.0);
            AMBIENT + (CHARGE_TEMP - AMBIENT) * x * x * (3.0 - 2.0 * x)
        }
        RoastPhase::Charge => CHARGE_TEMP,
        RoastPhase::Roast => roast_curve(elapsed),
        RoastPhase::Drop => DROP_TEMP,
        RoastPhase::Cool | RoastPhase::Done => {
            let x = (elapsed / COOL_SIM).clamp(0.0, 1.0);
            let x = if phase == RoastPhase::Done { 1.0 } else { x };
            AMBIENT + 10.0 + (DROP_TEMP - AMBIENT - 10.0) * (-3.2 * x).exp()
        }
    }
}

pub fn first_crack(phase: RoastPhase, elapsed: f32) -> bool {
    phase == RoastPhase::Roast
        && elapsed > TURNING_POINT_SIM
        && roast_curve(elapsed) >= FIRST_CRACK_TEMP
}

/// Colour ramp over `s` in 0..=1: green, yellow, cinnamon, medium brown,
/// a touch darker. sRGB.
pub fn roast_color(s: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.0, [0.478, 0.541, 0.290]), // #7a8a4a green
        (0.3, [0.80, 0.72, 0.31]),    // yellow
        (0.6, [0.66, 0.42, 0.20]),    // cinnamon
        (0.85, [0.40, 0.24, 0.12]),   // medium brown
        (1.0, [0.30, 0.17, 0.08]),    // slightly darker after cooling
    ];
    let s = s.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if s <= b {
            let k = (s - a) / (b - a);
            return [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * k);
        }
    }
    STOPS[4].1
}

/// Colour parameter shown on the console swatch for the current state.
fn swatch_s(phase: RoastPhase, elapsed: f32) -> f32 {
    match phase {
        RoastPhase::Roast => FINAL_S * (elapsed / ROAST_SIM).clamp(0.0, 1.0),
        RoastPhase::Drop => FINAL_S,
        RoastPhase::Cool => FINAL_S + COOL_DARKEN * (elapsed / COOL_SIM).clamp(0.0, 1.0),
        RoastPhase::Done => FINAL_S + COOL_DARKEN,
        _ => 0.0,
    }
}

/// Roast colour parameter at drop, and the extra darkening while cooling.
const FINAL_S: f32 = 0.85;
const COOL_DARKEN: f32 = 0.1;

// ---------------------------------------------------------------- beans

pub(super) fn hash01(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Radius of the funnel's inner surface at height `y`, matching the lathe
/// profile in `parts.rs`: a straight neck up to the flare, then a curved bowl.
fn hopper_radius(y: f32) -> f32 {
    let (throat_y, rim_r, throat_r, wall) = super::parts::HOPPER_FUNNEL;
    let flare_y = throat_y + 0.14;
    let s = ((y + wall * 0.5 - flare_y) / (HOPPER_TOP - flare_y)).clamp(0.0, 1.0);
    throat_r + (1.0 - (1.0 - s).sqrt()) * (rim_r - throat_r)
}

/// Half the demo bean's length: how far a bean reaches from its centre.
const BEAN_REACH: f32 = 0.5 * 0.011 * BEAN_DEMO_SCALE;

/// Largest centre radius a bean at height `y` may have and still lie inside
/// the funnel. The cone narrows downwards, so the bean's lowest point counts.
fn pile_limit(y: f32) -> f32 {
    (hopper_radius(y - BEAN_REACH) - BEAN_REACH).max(0.0)
}

/// Per-bean constants chosen once at spawn.
#[derive(Component, Clone, Copy, Debug)]
pub struct Bean {
    /// Position in the batch (0..count).
    idx: u32,
    /// Resting place in the hopper.
    pile: Vec3,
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
    phi_land: f32,
    phase: f32,
    roast_var: f32,
    yaw: f32,
    /// Index into the material pool this bean currently wears.
    mat: usize,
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

    pub(super) fn idx(&self) -> u32 {
        self.idx
    }

    pub(super) fn yaw(&self) -> f32 {
        self.yaw
    }

    pub(super) fn drop_rank(&self) -> f32 {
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
    pub fn color_s(&self, phase: RoastPhase, elapsed: f32) -> f32 {
        let base = FINAL_S + self.roast_var * 0.1;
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

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

/// The batch's shared mesh and material pool. Replaced as a whole when the beans are
/// respawned, so the old assets are freed with the old beans.
#[derive(Resource)]
pub(super) struct BeanMaterials {
    material: Handle<BeanMaterial>,
    mesh: Handle<Mesh>,
}

/// Bean count from the `COFFEEVISUAL_BEANS` value: the default when unset,
/// invalid or 0, otherwise clamped to [`MAX_BEAN_COUNT`].
pub fn parse_bean_count(raw: Option<&str>) -> usize {
    match raw.and_then(|v| v.trim().parse::<usize>().ok()) {
        None | Some(0) => DEFAULT_BEAN_COUNT,
        Some(n) => n.min(MAX_BEAN_COUNT),
    }
}

fn bean_count() -> usize {
    parse_bean_count(std::env::var("COFFEEVISUAL_BEANS").ok().as_deref())
}

/// Builds the mesh and the one shared bean material. A bean's palette index (its
/// `MeshTag`) = colour step * BEAN_VARIANTS + variant. A variant nudges brightness
/// and roughness, so a batch is not uniform without one material per bean. Green
/// beans are matte; roasting adds a sheen.
fn build_bean_assets(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<BeanMaterial>,
) -> BeanMaterials {
    let palette = BeanPalette::from_entries((0..COLOR_STEPS * BEAN_VARIANTS).map(|k| {
        let (step, variant) = (k / BEAN_VARIANTS, k % BEAN_VARIANTS);
        let s = step as f32 / (COLOR_STEPS - 1) as f32;
        let [r, g, b] = roast_color(s);
        let (bright, rough) = BEAN_VARIANT_TWEAKS[variant];
        let sheen = smoothstep(0.35, 0.8, s);
        (
            Color::srgb(
                (r * bright).min(1.0),
                (g * bright).min(1.0),
                (b * bright).min(1.0),
            ),
            (0.66 - 0.3 * sheen + rough).clamp(0.2, 0.9),
            0.3 + 0.1 * sheen,
        )
    }));
    BeanMaterials {
        material: materials.add(BeanMaterial {
            base: StandardMaterial::default(),
            extension: BeanExt { palette },
        }),
        mesh: meshes.add(crate::bean::coffee_bean_mesh(20, 14)),
    }
}

/// Spawns `count` beans on the scripted hopper pile. With `hidden` they start
/// invisible: the physics shows them once it has a settled pile for them.
fn spawn_batch(commands: &mut Commands, assets: &BeanMaterials, count: usize, hidden: bool) {
    for i in 0..count {
        let bean = Bean::for_count(i as u32, count);
        commands.spawn((
            Name::new("RoastBean"),
            bean,
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(assets.material.clone()),
            MeshTag((i % BEAN_VARIANTS) as u32),
            NotShadowCaster,
            Transform::from_translation(bean.pile)
                .with_scale(Vec3::splat(crate::BEAN_SCALE * BEAN_DEMO_SCALE)),
            if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
    }
}

pub(super) fn spawn_beans(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeanMaterial>>,
    settings: Res<Settings>,
    mode: Res<PhysicsMode>,
) {
    let assets = build_bean_assets(&mut meshes, &mut materials);
    spawn_batch(
        &mut commands,
        &assets,
        settings.bean_count,
        *mode == PhysicsMode::Custom,
    );
    commands.insert_resource(assets);
}

/// Tells the physics that the beans were respawned (it rebuilds and re-settles the pile).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RespawnBeans {
    pub count: usize,
}

/// Applies the pop-up's requests. A new bean count or physics mode despawns the old
/// beans, builds a fresh mesh and material pool, spawns the new batch, puts the cycle
/// back to Idle and tells the physics ([`RespawnBeans`]); a new speed just changes how
/// fast [`drive_cycle`] advances the clock.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_settings(
    mut requests: MessageReader<SettingsRequest>,
    mut settings: ResMut<Settings>,
    mut mode: ResMut<PhysicsMode>,
    mut cycle: ResMut<RoastCycle>,
    mut settling: ResMut<BeanSettling>,
    old: Query<Entity, With<Bean>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeanMaterial>>,
    mut out: MessageWriter<RespawnBeans>,
) {
    let mut rebuild = false;
    for req in requests.read() {
        // A rebuild earlier in this frame is still settling as far as later requests go.
        let busy = settling.0 || rebuild;
        if apply(&mut settings, &mut mode, *req, cycle.phase, busy) == Applied::Rebuild {
            rebuild = true;
        }
    }
    if !rebuild {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    let assets = build_bean_assets(&mut meshes, &mut materials);
    spawn_batch(
        &mut commands,
        &assets,
        settings.bean_count,
        *mode == PhysicsMode::Custom,
    );
    commands.insert_resource(assets);
    cycle.abort();
    // The new pile settles from here on; the physics clears this when it is ready.
    settling.0 = *mode == PhysicsMode::Custom;
    out.write(RespawnBeans {
        count: settings.bean_count,
    });
}

/// Pool slot for a bean at colour parameter `s`: its step plus its fixed variant.
fn pool_index(bean: &Bean, s: f32) -> usize {
    let step = (s.clamp(0.0, 1.0) * (COLOR_STEPS - 1) as f32).round() as usize;
    step * BEAN_VARIANTS + bean.idx as usize % BEAN_VARIANTS
}

pub(super) fn animate_beans(
    cycle: Res<RoastCycle>,
    agitator: Res<AgitatorAngle>,
    physics: Res<super::physics::PhysicsMode>,
    mut q: Query<(&mut Bean, &mut Transform, &mut Visibility, &mut MeshTag)>,
    bench: Option<ResMut<BenchPlan>>,
) {
    let started = bench.as_ref().map(|_| std::time::Instant::now());
    // With physics on, the simulation poses (and shows) the beans in the pan;
    // only their colour is still ours.
    let simulated = physics.governs(cycle.phase);
    for (mut bean, mut t, mut vis, mut tag) in &mut q {
        let phi = agitator.0;
        if simulated {
            let idx = pool_index(&bean, bean.color_s(cycle.phase, cycle.elapsed));
            if idx != bean.mat {
                bean.mat = idx;
                tag.0 = idx as u32;
            }
            bean.phi_land = f32::NAN;
            continue;
        }
        let pose = bean_pose(cycle.phase, cycle.elapsed, &bean, phi);
        // Remember where the agitator was when the bean landed (a NaN
        // `phi_land` already poses it as landing now).
        let landed = pose.is_some_and(|p| p.landed);
        if landed == bean.phi_land.is_nan() {
            bean.phi_land = if landed { phi } else { f32::NAN };
        }
        let Some(p) = pose else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        let rot = Quat::from_rotation_y(p.yaw) * Quat::from_rotation_z(p.tumble);
        if t.translation != p.pos {
            t.translation = p.pos;
        }
        if t.rotation != rot {
            t.rotation = rot;
        }
        let s = bean.color_s(cycle.phase, cycle.elapsed);
        let idx = pool_index(&bean, s);
        if idx != bean.mat {
            bean.mat = idx;
            tag.0 = idx as u32;
        }
    }
    if let (Some(mut b), Some(t0)) = (bench, started) {
        b.animate_ms += t0.elapsed().as_secs_f64() * 1000.0;
    }
}

// ------------------------------------------------------------ driving

/// A request to the roast cycle. The keyboard (`Enter`, `Esc`) and the on-screen
/// buttons both send these; nothing else drives the cycle by hand.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleAction {
    /// Enter: start from Idle, skip to the next phase, or reset after Done.
    Next,
    /// Esc: back to Idle with an emergency stop.
    Abort,
}

fn cycle_keys(keys: Res<ButtonInput<KeyCode>>, mut out: MessageWriter<CycleAction>) {
    if keys.just_pressed(KeyCode::Escape) {
        out.write(CycleAction::Abort);
    } else if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        out.write(CycleAction::Next);
    }
}

/// Esc while Idle does nothing: there is nothing to abort, and it must not
/// send an emergency stop to a machine the person set up by hand.
fn want_action(want: Option<CycleAction>, phase: RoastPhase) -> Option<CycleAction> {
    match (want, phase) {
        (Some(CycleAction::Abort), RoastPhase::Idle) => None,
        _ => want,
    }
}

fn drive_cycle(
    time: Res<Time>,
    settings: Res<Settings>,
    settling: Res<BeanSettling>,
    mut actions: MessageReader<CycleAction>,
    controls: Res<RoasterControls>,
    mut cycle: ResMut<RoastCycle>,
    mut out: MessageWriter<RoasterCommand>,
) {
    if settling.0 {
        // A fresh pile is still settling: nothing starts until it is ready.
        actions.clear();
        return;
    }
    let mut cur = *controls;
    let mut sent: Vec<RoasterCommand> = Vec::new();
    // Abort wins over Next, as Esc did over Enter.
    let want = actions.read().fold(None, |acc, a| match (acc, a) {
        (Some(CycleAction::Abort), _) => acc,
        _ => Some(*a),
    });
    match want_action(want, cycle.phase) {
        Some(CycleAction::Abort) => {
            cycle.abort();
            sent.push(RoasterCommand::EmergencyStop);
            cur.apply(RoasterCommand::EmergencyStop);
        }
        Some(CycleAction::Next) => cycle.press_enter(),
        None => cycle.step(sim_dt(time.delta_secs(), settings.speed)),
    }
    sent.extend(cycle.sync(&cur));
    for cmd in sent {
        out.write(cmd);
    }
}

// ------------------------------------------------------------ UI helpers

/// `mm:ss` of a simulated number of seconds.
pub fn format_clock(sim_secs: f32) -> String {
    let s = sim_secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Colour of the roasting beans for the current state (the control screen's swatch).
pub fn bean_swatch(phase: RoastPhase, elapsed: f32) -> [f32; 3] {
    roast_color(swatch_s(phase, elapsed))
}

/// `COFFEEVISUAL_RECORD=<dir>`: runs one full cycle at a fixed 15 frames per
/// second of virtual time, saving every frame as a PNG, then exits.
#[derive(Resource)]
struct RecordPlan {
    dir: String,
    frame: u32,
    done_at: Option<u32>,
    /// Clip mode (`COFFEEVISUAL_RECORD_PHASE=drop`): start in this phase with
    /// a close-up of the cooling pan and stop after `clip_frames` frames.
    clip_phase: Option<RoastPhase>,
    clip_frames: u32,
}

const RECORD_FPS: f64 = 15.0;

/// Frames per second of virtual time (`COFFEEVISUAL_RECORD_FPS`, default 15).
fn record_fps() -> f64 {
    std::env::var("COFFEEVISUAL_RECORD_FPS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|f| *f > 0.0)
        .unwrap_or(RECORD_FPS)
}

fn record(
    mut commands: Commands,
    plan: Option<ResMut<RecordPlan>>,
    mut cycle: ResMut<RoastCycle>,
    mut cams: Query<&mut super::demo::OrbitCamera>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    target: Option<Res<super::demo::HeadlessTarget>>,
) {
    let Some(mut plan) = plan else { return };
    plan.frame += 1;
    let f = plan.frame;
    if f == 1 && plan.clip_phase.is_some() {
        // Clips use a small window so the frames stay small on disk.
        for mut w in &mut windows {
            w.resolution.set(640.0, 360.0);
        }
    }
    if f == 2 {
        for mut c in &mut cams {
            if plan.clip_phase == Some(RoastPhase::Charge) {
                // The hopper funnel, seen from the front and a little above.
                c.set_view(0.25, 0.55, 1.25, Vec3::new(0.0, 1.76, 0.5));
            } else if plan.clip_phase.is_some() {
                c.set_view(0.35, 0.8, 1.35, Vec3::new(0.0, 0.88, 0.72));
            } else {
                c.set_view(0.45, 0.4, 3.3, Vec3::new(0.0, 1.2, 0.45));
            }
        }
    }
    if f == 40 && cycle.phase == RoastPhase::Idle {
        match plan.clip_phase {
            Some(p) => cycle.enter(p),
            None => cycle.press_enter(),
        }
    }
    if plan.clip_phase.is_some() && f >= 30 + plan.clip_frames {
        exit.write(AppExit::Success);
    }
    if f >= 30 {
        let path = format!("{}/f{:05}.png", plan.dir, f - 30);
        super::demo::capture(&mut commands, target.as_deref(), path);
    }
    if cycle.phase == RoastPhase::Done && plan.done_at.is_none() {
        plan.done_at = Some(f);
    }
    if plan.done_at.is_some_and(|d| f > d + 45) {
        exit.write(AppExit::Success);
    }
}

/// `COFFEEVISUAL_BENCH=<seconds>`: starts the cycle at once, holds one busy
/// phase (`COFFEEVISUAL_BENCH_PHASE` = cool (default) | charge | drop), logs
/// frame-time stats every second, prints one summary line and exits.
/// Vsync is off so the numbers are not capped at the display rate.
#[derive(Resource)]
pub(super) struct BenchPlan {
    secs: f64,
    phase: RoastPhase,
    beans: usize,
    frame: u32,
    started: Option<std::time::Instant>,
    last_log: f64,
    /// Frame times in ms since the run began.
    frames: Vec<f32>,
    window_frames: u32,
    window_max_ms: f32,
    /// Wall ms spent inside `animate_beans` (whole run and current window).
    animate_ms: f64,
    animate_window_ms: f64,
}

/// Frames to let the scene and pipelines warm up before measuring.
const BENCH_WARMUP_FRAMES: u32 = 60;

fn bench_setup(mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    for mut w in &mut windows {
        w.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
}

fn bench(
    plan: Option<ResMut<BenchPlan>>,
    time: Res<Time<Real>>,
    mut cycle: ResMut<RoastCycle>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut plan) = plan else { return };
    plan.frame += 1;
    if cycle.phase != plan.phase {
        // Jump to (and loop in) the phase under test.
        cycle.enter(plan.phase);
    }
    if plan.frame < BENCH_WARMUP_FRAMES {
        return;
    }
    if plan.frame == BENCH_WARMUP_FRAMES {
        super::physics::reset_physics_stats();
    }
    let t0 = *plan.started.get_or_insert_with(std::time::Instant::now);
    let ms = time.delta_secs() * 1000.0;
    plan.frames.push(ms);
    plan.window_frames += 1;
    plan.window_max_ms = plan.window_max_ms.max(ms);
    let now = t0.elapsed().as_secs_f64();
    if now - plan.last_log >= 1.0 {
        let dt = now - plan.last_log;
        println!(
            "BENCH_TICK t={now:.0} fps={:.1} max_ms={:.1} animate_ms={:.3}",
            plan.window_frames as f64 / dt,
            plan.window_max_ms,
            plan.animate_window_ms_per_frame(),
        );
        plan.last_log = now;
        plan.window_frames = 0;
        plan.window_max_ms = 0.0;
        plan.animate_window_ms = plan.animate_ms;
    }
    if now >= plan.secs {
        println!("{}", plan.summary());
        exit.write(AppExit::Success);
    }
}

impl BenchPlan {
    fn animate_window_ms_per_frame(&self) -> f64 {
        (self.animate_ms - self.animate_window_ms) / self.window_frames.max(1) as f64
    }

    /// One line: beans, avg fps, 1%-low fps, avg and max frame ms, animate ms.
    fn summary(&self) -> String {
        let n = self.frames.len().max(1);
        let total: f32 = self.frames.iter().sum();
        let avg_ms = total / n as f32;
        let mut sorted = self.frames.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let worst = &sorted[..(n / 100).max(1).min(sorted.len())];
        let low_ms = worst.iter().sum::<f32>() / worst.len().max(1) as f32;
        format!(
            "BENCH_SUMMARY beans={} phase={} frames={} avg_fps={:.1} low1_fps={:.1} avg_ms={:.2} max_ms={:.2} animate_ms={:.3} physics_ms={:.3}",
            self.beans,
            self.phase.name(),
            n,
            1000.0 / avg_ms.max(1e-6),
            1000.0 / low_ms.max(1e-6),
            avg_ms,
            sorted.first().copied().unwrap_or(0.0),
            self.animate_ms / (self.frame.saturating_sub(BENCH_WARMUP_FRAMES) as f64).max(1.0),
            super::physics::physics_ms()
                / (self.frame.saturating_sub(BENCH_WARMUP_FRAMES) as f64).max(1.0),
        )
    }
}

fn bench_phase(raw: Option<&str>) -> RoastPhase {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("charge") => RoastPhase::Charge,
        Some("drop") => RoastPhase::Drop,
        _ => RoastPhase::Cool,
    }
}

pub struct CyclePlugin;

impl Plugin for CyclePlugin {
    fn build(&self, app: &mut App) {
        if let Ok(dir) = std::env::var("COFFEEVISUAL_RECORD") {
            app.insert_resource(RecordPlan {
                dir,
                frame: 0,
                done_at: None,
                clip_phase: std::env::var("COFFEEVISUAL_RECORD_PHASE")
                    .ok()
                    .map(|v| bench_phase(Some(&v))),
                clip_frames: (record_fps()
                    * std::env::var("COFFEEVISUAL_RECORD_SECS")
                        .ok()
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .unwrap_or(15.0)) as u32,
            })
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(1.0 / record_fps()),
            ))
            .add_systems(Update, record.before(drive_cycle));
        }
        if let Some(secs) = std::env::var("COFFEEVISUAL_BENCH")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| *s > 0.0)
        {
            let phase = bench_phase(std::env::var("COFFEEVISUAL_BENCH_PHASE").ok().as_deref());
            app.insert_resource(BenchPlan {
                secs,
                phase,
                beans: bean_count(),
                frame: 0,
                started: None,
                last_log: 0.0,
                frames: Vec::new(),
                window_frames: 0,
                window_max_ms: 0.0,
                animate_ms: 0.0,
                animate_window_ms: 0.0,
            })
            .add_systems(Startup, bench_setup)
            .add_systems(Update, bench.after(drive_cycle).before(animate_beans));
        }
        // Bench and record runs ignore the settings pop-up.
        let locked = std::env::var_os("COFFEEVISUAL_BENCH").is_some()
            || std::env::var_os("COFFEEVISUAL_RECORD").is_some();
        app.init_resource::<RoastCycle>()
            .insert_resource(Settings::new(bean_count(), locked))
            .init_resource::<BeanSettling>()
            .add_message::<CycleAction>()
            .add_message::<SettingsRequest>()
            .add_message::<RespawnBeans>()
            .add_systems(Startup, spawn_beans)
            .add_systems(
                Update,
                (
                    apply_settings,
                    cycle_keys,
                    drive_cycle,
                    animate_beans.after(drive_rotors),
                )
                    .chain(),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_to_end(c: &mut RoastCycle) -> Vec<RoastPhase> {
        let mut seen = vec![c.phase];
        for _ in 0..100_000 {
            c.step(0.5);
            if seen.last() != Some(&c.phase) {
                seen.push(c.phase);
            }
            if c.phase == RoastPhase::Done {
                break;
            }
        }
        seen
    }

    #[test]
    fn phases_run_in_order_then_wait_in_done() {
        let mut c = RoastCycle::default();
        c.step(1000.0);
        assert_eq!(c.phase, RoastPhase::Idle, "idle waits for Enter");
        c.press_enter();
        use RoastPhase::*;
        assert_eq!(
            run_to_end(&mut c),
            [Preheat, Charge, Roast, Drop, Cool, Done]
        );
        c.step(1000.0);
        assert_eq!(c.phase, Done, "done waits for Enter");
        c.press_enter();
        assert_eq!(c.phase, Idle);
    }

    #[test]
    fn enter_skips_ahead_and_abort_returns_to_idle() {
        let mut c = RoastCycle::default();
        c.press_enter();
        c.press_enter();
        assert_eq!(c.phase, RoastPhase::Charge);
        c.step(10.0);
        c.abort();
        assert_eq!(c.phase, RoastPhase::Idle);
        assert_eq!(c.elapsed, 0.0);
    }

    #[test]
    fn full_batch_takes_about_a_minute_or_so() {
        let total: f32 = [PREHEAT_SIM, CHARGE_SIM, ROAST_SIM, DROP_SIM, COOL_SIM]
            .iter()
            .sum::<f32>()
            / TIME_SCALE;
        assert!((60.0..=90.0).contains(&total), "{total} s");
    }

    #[test]
    fn temperature_curve_shape() {
        assert_eq!(roast_curve(0.0), CHARGE_TEMP);
        assert!((roast_curve(TURNING_POINT_SIM) - TURNING_POINT_TEMP).abs() < 0.01);
        assert!((roast_curve(ROAST_SIM) - DROP_TEMP).abs() < 0.01);
        let mut prev = f32::MAX;
        let mut t = 0.0;
        let mut fc_at = None;
        while t <= ROAST_SIM {
            let v = roast_curve(t);
            assert!(v >= TURNING_POINT_TEMP - 0.01);
            if t <= TURNING_POINT_SIM {
                assert!(v <= prev, "falls to the turning point");
            } else {
                assert!(v >= prev, "rises after the turning point");
            }
            if fc_at.is_none() && t > TURNING_POINT_SIM && v >= FIRST_CRACK_TEMP {
                fc_at = Some(t);
            }
            prev = v;
            t += 1.0;
        }
        let fc = fc_at.expect("first crack reached");
        assert!(
            fc > 0.6 * ROAST_SIM && fc < ROAST_SIM,
            "first crack at {fc}"
        );
        assert!(!first_crack(RoastPhase::Roast, TURNING_POINT_SIM));
        assert!(first_crack(RoastPhase::Roast, ROAST_SIM));
        assert!(!first_crack(RoastPhase::Cool, 0.0));
        assert_eq!(bean_temp(RoastPhase::Drop, 0.0), DROP_TEMP);
        assert!(bean_temp(RoastPhase::Done, 0.0) < 50.0);
    }

    #[test]
    fn colour_ramp_ends() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        // Green #7a8a4a at the start.
        assert!(close(
            roast_color(0.0),
            [
                0x7a as f32 / 255.0,
                0x8a as f32 / 255.0,
                0x4a as f32 / 255.0
            ]
        ));
        // Medium brown, dark in every channel, at the end.
        let end = roast_color(1.0);
        assert!(end.iter().all(|c| *c < 0.35));
        assert!(roast_color(FINAL_S)[0] < roast_color(0.3)[0]);
        assert_eq!(roast_color(-1.0), roast_color(0.0));
        assert_eq!(roast_color(9.0), end);
    }

    #[test]
    fn sync_drives_the_machine_through_commands_only() {
        use RoasterCommand::*;
        let mut c = RoastCycle::default();
        let mut ctl = RoasterControls::default();
        // Startup: nothing to do for idle.
        assert!(c.sync(&ctl).is_empty());
        c.press_enter();
        c.press_enter(); // charge
        let cmds = c.sync(&ctl);
        assert!(cmds.contains(&ToggleHopperGate), "{cmds:?}");
        cmds.iter().for_each(|k| ctl.apply(*k));
        assert!(ctl.hopper_gate_open && ctl.drum_running);
        assert!(c.sync(&ctl).is_empty(), "nothing changed, nothing sent");
        c.press_enter(); // roast: gate closes
        let cmds = c.sync(&ctl);
        assert_eq!(cmds, [ToggleHopperGate]);
        cmds.iter().for_each(|k| ctl.apply(*k));
        c.press_enter(); // drop
        let cmds = c.sync(&ctl);
        assert!(cmds.contains(&ToggleDischarge));
        cmds.iter().for_each(|k| ctl.apply(*k));
        c.press_enter(); // cool: agitator on, discharge shut
        let cmds = c.sync(&ctl);
        cmds.iter().for_each(|k| ctl.apply(*k));
        assert!(ctl.agitator_running && !ctl.discharge_gate_open && !ctl.drum_running);
    }

    #[test]
    fn abort_in_idle_is_a_no_op() {
        use CycleAction::*;
        assert_eq!(want_action(Some(Abort), RoastPhase::Idle), None);
        assert_eq!(want_action(Some(Next), RoastPhase::Idle), Some(Next));
        for p in [RoastPhase::Preheat, RoastPhase::Roast, RoastPhase::Done] {
            assert_eq!(want_action(Some(Abort), p), Some(Abort));
        }
    }

    #[test]
    fn abort_after_estop_leaves_machine_stopped() {
        let mut c = RoastCycle::default();
        let mut ctl = RoasterControls::default();
        c.press_enter();
        c.press_enter();
        c.sync(&ctl).iter().for_each(|k| ctl.apply(*k));
        c.abort();
        ctl.apply(RoasterCommand::EmergencyStop);
        assert!(c.sync(&ctl).is_empty(), "e-stop already did everything");
        assert!(!ctl.drum_running && !ctl.hopper_gate_open);
    }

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

    /// Inner radius of the real funnel mesh at `y`, from its lathe profile.
    fn mesh_inner_radius(y: f32) -> f32 {
        let (throat_y, rim_r, throat_r, wall) = super::super::parts::HOPPER_FUNNEL;
        let p = super::super::parts::funnel_profile(throat_y, HOPPER_TOP, rim_r, throat_r, wall);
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

    #[test]
    fn bean_count_parsing_and_clamping() {
        assert_eq!(parse_bean_count(None), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("abc")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("-5")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("0")), DEFAULT_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("3000")), 3000);
        assert_eq!(parse_bean_count(Some(" 1000 ")), 1000);
        assert_eq!(parse_bean_count(Some("200000")), MAX_BEAN_COUNT);
        assert_eq!(parse_bean_count(Some("99999999")), MAX_BEAN_COUNT);
        assert_eq!(
            parse_bean_count(Some("99999999999999999999999")),
            DEFAULT_BEAN_COUNT
        );
    }

    #[test]
    fn clock_format() {
        assert_eq!(format_clock(0.0), "00:00");
        assert_eq!(format_clock(545.0), "09:05");
    }

    // ------------------------------------------------ settings: speed

    /// Plays the cycle at `speed` in 60 fps frames; returns real seconds until `stop`.
    fn real_secs_until(speed: f32, stop: impl Fn(&RoastCycle) -> bool) -> f32 {
        let mut c = RoastCycle::default();
        c.press_enter();
        let mut real = 0.0;
        while !stop(&c) {
            c.step(sim_dt(1.0 / 60.0, speed));
            real += 1.0 / 60.0;
            assert!(real < 400.0, "never stopped at {speed}x");
        }
        real
    }

    #[test]
    fn every_speed_step_keeps_the_phase_durations_in_real_seconds() {
        for speed in crate::roaster::SPEED_STEPS {
            let total = real_secs_until(speed, |c| c.phase == RoastPhase::Done);
            let want = 924.0 / speed;
            assert!(
                (total - want).abs() < 0.1,
                "{speed}x: {total} s real, expected {want}"
            );
            // Each phase on its own.
            let upto = |p: RoastPhase| real_secs_until(speed, |c| c.phase == p);
            let roast = upto(RoastPhase::Drop) - upto(RoastPhase::Roast);
            assert!(
                (roast - ROAST_SIM / speed).abs() < 0.1,
                "{speed}x: roast {roast} s"
            );
        }
    }

    #[test]
    fn temperature_clock_and_first_crack_depend_on_simulated_time_not_speed() {
        // The same simulated moment in the roast reads the same at every speed.
        for speed in crate::roaster::SPEED_STEPS {
            let real = (PREHEAT_SIM + CHARGE_SIM + 500.0) / speed;
            let mut c = RoastCycle::default();
            c.press_enter();
            let mut t = 0.0;
            while t < real {
                c.step(sim_dt(1.0 / 120.0, speed));
                t += 1.0 / 120.0;
            }
            assert_eq!(c.phase, RoastPhase::Roast, "{speed}x");
            assert!((c.elapsed - 500.0).abs() < 1.0, "{speed}x: {}", c.elapsed);
            assert!((c.temperature() - roast_curve(500.0)).abs() < 0.5);
            assert!((c.roast_clock() - (CHARGE_SIM + 500.0)).abs() < 1.0);
            assert!(first_crack(c.phase, c.elapsed));
        }
    }

    #[test]
    fn changing_speed_mid_phase_continues_from_the_same_simulated_moment() {
        let mut c = RoastCycle::default();
        c.press_enter();
        c.press_enter();
        c.press_enter(); // roast
        for _ in 0..600 {
            c.step(sim_dt(1.0 / 60.0, 12.0)); // 10 s real at 12x = 120 simulated
        }
        let before = (c.phase, c.elapsed, c.temperature());
        assert_eq!(before.0, RoastPhase::Roast);
        assert!((before.1 - 120.0).abs() < 0.1);
        c.step(0.0);
        assert_eq!((c.phase, c.elapsed), (before.0, before.1), "no jump");
        // The remaining 420 simulated seconds take 420 / 48 real seconds at 48x.
        let mut real = 0.0f32;
        while c.phase == RoastPhase::Roast {
            c.step(sim_dt(1.0 / 60.0, 48.0));
            real += 1.0 / 60.0;
        }
        assert!((real - 420.0 / 48.0).abs() < 0.05, "{real}");
    }

    // ---------------------------------------- settings: respawning beans

    use super::super::settings::{BeanSettling, Settings, SettingsRequest};

    fn respawn_app(count: usize, mode: PhysicsMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<BeanMaterial>()
            .init_resource::<RoastCycle>()
            .init_resource::<BeanSettling>()
            .insert_resource(Settings::new(count, false))
            .insert_resource(mode)
            .add_message::<SettingsRequest>()
            .add_message::<RespawnBeans>()
            .add_systems(Startup, spawn_beans)
            .add_systems(Update, apply_settings);
        app.update();
        app
    }

    fn beans(app: &mut App) -> Vec<(Entity, Bean)> {
        let mut q = app.world_mut().query::<(Entity, &Bean)>();
        q.iter(app.world()).map(|(e, b)| (e, *b)).collect()
    }

    fn entities(app: &App) -> usize {
        app.world().entities().count_spawned() as usize
    }

    fn live_assets(app: &App) -> (usize, usize) {
        (
            app.world().resource::<Assets<Mesh>>().len(),
            app.world().resource::<Assets<BeanMaterial>>().len(),
        )
    }

    fn request(app: &mut App, r: SettingsRequest) {
        app.world_mut().write_message(r);
        app.update();
        app.update(); // asset drops are processed a frame later
    }

    #[test]
    fn respawning_gives_exactly_that_many_beans_inside_the_funnel_and_leaks_nothing() {
        let mut app = respawn_app(3_000, PhysicsMode::Off);
        assert_eq!(beans(&mut app).len(), 3_000);
        // One extra batch of each size first, so lazily created resources exist.
        let base_entities = entities(&app) - 3_000;
        let base_assets = live_assets(&app);
        for n in crate::roaster::BEAN_STEPS
            .into_iter()
            .chain([300, 3_000, 5_000, 3_000])
        {
            let old: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
            request(&mut app, SettingsRequest::Beans(n));
            let now = beans(&mut app);
            if old.len() == n {
                continue; // an unchanged count is a no-op
            }
            assert_eq!(now.len(), n, "exactly {n} beans");
            assert!(
                now.iter().all(|(e, _)| !old.contains(e)),
                "the old beans are gone"
            );
            assert_eq!(entities(&app), base_entities + n, "no entity leak at {n}");
            assert_eq!(live_assets(&app), base_assets, "no asset leak at {n}");
            assert_eq!(app.world().resource::<Settings>().bean_count, n);
            // Every bean is on the pile, inside the funnel.
            let mut idx: Vec<u32> = now.iter().map(|(_, b)| b.idx()).collect();
            idx.sort_unstable();
            assert!(idx.iter().copied().eq(0..n as u32), "bean ids 0..{n}");
            for (_, b) in &now {
                let p = bean_pose(RoastPhase::Idle, 0.0, b, 0.0).unwrap().pos;
                let r = Vec2::new(p.x, p.z - HOPPER_Z).length();
                let wall = mesh_inner_radius((p.y - BEAN_REACH).max(1.60));
                assert!(
                    r + BEAN_REACH <= wall + 1e-4,
                    "bean outside the funnel at {n}"
                );
            }
        }
    }

    #[test]
    fn spawn_respawn_respawn_keeps_the_entity_count() {
        let mut app = respawn_app(1_000, PhysicsMode::Off);
        let first = entities(&app);
        request(&mut app, SettingsRequest::Beans(300));
        request(&mut app, SettingsRequest::Beans(1_000));
        assert_eq!(entities(&app), first);
        assert_eq!(beans(&mut app).len(), 1_000);
    }

    #[test]
    fn a_respawn_resets_the_cycle_to_idle_and_tells_the_physics() {
        let mut app = respawn_app(300, PhysicsMode::Custom);
        // With physics the beans start hidden until the settled pile is ready.
        let mut q = app.world_mut().query::<&Visibility>();
        assert!(q.iter(app.world()).all(|v| *v == Visibility::Hidden));
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Done;
        request(&mut app, SettingsRequest::Beans(1_000));
        assert_eq!(app.world().resource::<RoastCycle>().phase, RoastPhase::Idle);
        let msgs = app.world().resource::<Messages<RespawnBeans>>();
        let mut cursor = msgs.get_cursor();
        assert_eq!(
            cursor.read(msgs).map(|m| m.count).collect::<Vec<_>>(),
            [1_000]
        );
    }

    #[test]
    fn beans_cannot_be_respawned_mid_roast_or_while_settling() {
        let mut app = respawn_app(300, PhysicsMode::Off);
        let before: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Roast;
        request(&mut app, SettingsRequest::Beans(1_000));
        request(&mut app, SettingsRequest::Physics(true));
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Idle;
        app.world_mut().resource_mut::<BeanSettling>().0 = true;
        request(&mut app, SettingsRequest::Beans(1_000));
        let after: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
        assert_eq!(before.len(), after.len());
        assert!(before.iter().all(|e| after.contains(e)), "same beans");
        assert_eq!(
            *app.world().resource::<PhysicsMode>(),
            PhysicsMode::Off,
            "mode untouched"
        );
    }
}
