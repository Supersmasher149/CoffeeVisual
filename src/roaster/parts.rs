//! The roaster as plain data: a flat list of named parts, each with a parent,
//! local transform, optional mesh and a shared material. Nothing here touches
//! the ECS, so the geometry can be unit-tested (bounding box, connectivity).
//!
//! Units are metres, +Y up, +Z toward the operator, +X to the operator's right,
//! root at the floor under the main cabinet.

use super::materials::Mat;
use super::mesh::{arch_profile, extrude, lathe, lathe_arc, rounded_rect, rounded_slab};
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// The roaster proper (counts toward the seller's envelope).
    Roaster,
    /// The separate cyclone and its duct.
    Cyclone,
}

pub struct Spec {
    pub name: String,
    pub parent: Option<usize>,
    pub transform: Transform,
    pub mesh: Option<Mesh>,
    pub mat: Mat,
    /// Used by the envelope tests to leave the cyclone out.
    #[cfg_attr(not(test), allow(dead_code))]
    pub group: Group,
}

// Main dimensions (metres). See module docs of `roaster` for the reasoning.
const CAB_HW: f32 = 0.40;
const CAB_Z0: f32 = -0.55;
const CAB_Z1: f32 = 0.40;
const FOOT_H: f32 = 0.08;
const CAB_TOP: f32 = 1.00;
const HOOD_HW: f32 = 0.35;
const ARCH_SPRING: f32 = 1.26;
const PLATE_T: f32 = 0.03;
const HOOD_Z0: f32 = -0.50;
const HOOD_Z1: f32 = 0.35;
const PAN_Z: f32 = 0.795;
const PAN_R: f32 = 0.425;
const PAN_FLOOR: f32 = 0.80;
const FRONT_Z: f32 = HOOD_Z1 + PLATE_T; // front face of the black arch plate
const REAR_Z: f32 = HOOD_Z0 - PLATE_T;
const HOPPER_Z: f32 = 0.50;
const HOPPER_TOP: f32 = 1.9558;
const CYCLONE_X: f32 = 0.80;
const CYCLONE_Z: f32 = -0.30;

pub struct Builder {
    pub specs: Vec<Spec>,
    group: Group,
}

impl Builder {
    fn node(&mut self, name: &str, parent: usize, transform: Transform) -> usize {
        self.push(name, Some(parent), transform, None, Mat::Black)
    }

    fn part(
        &mut self,
        name: &str,
        parent: usize,
        transform: Transform,
        mesh: impl Into<Mesh>,
        mat: Mat,
    ) -> usize {
        self.push(name, Some(parent), transform, Some(mesh.into()), mat)
    }

    fn push(
        &mut self,
        name: &str,
        parent: Option<usize>,
        transform: Transform,
        mesh: Option<Mesh>,
        mat: Mat,
    ) -> usize {
        self.specs.push(Spec {
            name: name.to_string(),
            parent,
            transform,
            mesh,
            mat,
            group: self.group,
        });
        self.specs.len() - 1
    }
}

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

/// Cylinder (built along Y) laid along the Z axis.
fn along_z(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_x(FRAC_PI_2))
}

/// Cylinder (built along Y) laid along the X axis.
fn along_x(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_z(FRAC_PI_2))
}

fn cuboid(x: f32, y: f32, z: f32) -> Mesh {
    Cuboid::new(x, y, z).into()
}

fn cyl(r: f32, h: f32) -> Mesh {
    Cylinder::new(r, h).mesh().resolution(24).build()
}

fn ball(r: f32) -> Mesh {
    Sphere::new(r).mesh().uv(24, 16)
}

/// Profile of a hollow funnel: a narrow throat flaring into a shallow bowl.
pub(super) fn funnel_profile(
    throat_y: f32,
    rim_y: f32,
    rim_r: f32,
    throat_r: f32,
    wall: f32,
) -> Vec<Vec2> {
    let steps = 10;
    let flare_y = throat_y + 0.14;
    let curve = |r: f32| {
        let t = ((r - throat_r) / (rim_r - throat_r)).clamp(0.0, 1.0);
        flare_y + (rim_y - flare_y) * (1.0 - (1.0 - t) * (1.0 - t))
    };
    let mut p = vec![
        Vec2::new(throat_r + wall, throat_y),
        Vec2::new(throat_r + wall, flare_y),
    ];
    for k in 1..=steps {
        let r = throat_r + wall + (rim_r - throat_r - wall) * k as f32 / steps as f32;
        p.push(Vec2::new(r, curve(r - wall)));
    }
    p.push(Vec2::new(rim_r, rim_y));
    p.push(Vec2::new(rim_r - wall, rim_y));
    for k in (0..=steps).rev() {
        let r = throat_r + (rim_r - wall - throat_r) * k as f32 / steps as f32;
        p.push(Vec2::new(r, curve(r) - wall * 0.5));
    }
    p.push(Vec2::new(throat_r, throat_y));
    p.push(Vec2::new(throat_r + wall, throat_y));
    p
}

/// World transform of the named part at rest.
#[cfg(test)]
pub fn world_of(name: &str) -> bevy::math::Affine3A {
    let specs = build_parts();
    let mut world: Vec<bevy::math::Affine3A> = Vec::new();
    for s in &specs {
        let local = s.transform.compute_affine();
        world.push(s.parent.map_or(local, |p| world[p] * local));
    }
    let i = specs.iter().position(|s| s.name == name).expect("part");
    world[i]
}

/// Build every part of the roaster and the cyclone.
pub fn build_parts() -> Vec<Spec> {
    let mut b = Builder {
        specs: Vec::new(),
        group: Group::Roaster,
    };
    let root = b.push("Roaster", None, Transform::IDENTITY, None, Mat::Black);
    cabinet(&mut b, root);
    hood(&mut b, root);
    drum(&mut b, root);
    hopper(&mut b, root);
    front_fittings(&mut b, root);
    cooling_pan(&mut b, root);
    console(&mut b, root);
    rear_details(&mut b, root);
    b.group = Group::Cyclone;
    cyclone(&mut b, root);
    b.specs
}

fn cabinet(b: &mut Builder, root: usize) {
    let cab = b.node("Cabinet", root, Transform::IDENTITY);
    let depth = CAB_Z1 - CAB_Z0;
    let body_h = CAB_TOP - FOOT_H;
    b.part(
        "CabinetBody",
        cab,
        at(0.0, FOOT_H + body_h / 2.0, (CAB_Z0 + CAB_Z1) / 2.0),
        rounded_slab(CAB_HW, depth / 2.0, body_h, 0.08, 0.01),
        Mat::Black,
    );
    // Narrower block under the cooling pan.
    b.part(
        "PanBase",
        cab,
        at(0.0, (FOOT_H + 0.76) / 2.0, 0.625),
        rounded_slab(0.36, 0.325, 0.76 - FOOT_H, 0.12, 0.0),
        Mat::Black,
    );
    for (i, (x, z)) in [
        (-0.34, -0.48),
        (0.34, -0.48),
        (-0.34, 0.34),
        (0.34, 0.34),
        (-0.28, 0.88),
        (0.28, 0.88),
    ]
    .into_iter()
    .enumerate()
    {
        b.part(
            &format!("Foot{}", i + 1),
            cab,
            at(x, FOOT_H / 2.0, z),
            cyl(0.03, FOOT_H),
            Mat::Rubber,
        );
    }
    // Inset side panels.
    for (name, s) in [("PanelLeft", -1.0), ("PanelRight", 1.0)] {
        b.part(
            name,
            cab,
            at(s * (CAB_HW + 0.001), 0.52, -0.12),
            cuboid(0.004, 0.62, 0.58),
            Mat::BlackPanel,
        );
    }
    // Door handle on the right panel.
    b.part(
        "HandleRight",
        cab,
        at(CAB_HW + 0.012, 0.52, 0.12),
        cuboid(0.02, 0.14, 0.012),
        Mat::Steel,
    );
    // Main isolator on the left side: yellow plate with a red knob.
    b.part(
        "IsolatorPlate",
        cab,
        at(-CAB_HW - 0.007, 0.50, -0.35),
        cuboid(0.012, 0.09, 0.09),
        Mat::Yellow,
    );
    b.part(
        "IsolatorKnob",
        cab,
        along_x(-CAB_HW - 0.025, 0.50, -0.35),
        cyl(0.028, 0.025),
        Mat::Red,
    );
    // Front panel and outlet on the pan base.
    b.part(
        "PanBasePanel",
        cab,
        at(0.0, 0.42, 0.9525),
        cuboid(0.5, 0.46, 0.004),
        Mat::BlackPanel,
    );
    let outlet = b.node("PanOutlet", cab, at(0.0, 0.50, 0.9545));
    b.part(
        "OutletFrame",
        outlet,
        at(0.0, 0.0, 0.006),
        cuboid(0.19, 0.07, 0.012),
        Mat::Steel,
    );
    b.part(
        "OutletSlot",
        outlet,
        at(0.0, 0.0, 0.0125),
        cuboid(0.15, 0.04, 0.004),
        Mat::Dark,
    );
    for s in [-1.0, 1.0] {
        b.part(
            "OutletStub",
            outlet,
            along_z(s * 0.075, 0.0, 0.022),
            cyl(0.006, 0.022),
            Mat::Steel,
        );
    }
    b.part(
        "OutletBar",
        outlet,
        along_x(0.0, 0.0, 0.034),
        cyl(0.007, 0.17),
        Mat::Steel,
    );
}

fn hood(b: &mut Builder, root: usize) {
    let hood = b.node("Hood", root, Transform::IDENTITY);
    let len = HOOD_Z1 - HOOD_Z0;
    b.part(
        "HoodBody",
        hood,
        at(0.0, 0.0, (HOOD_Z0 + HOOD_Z1) / 2.0),
        extrude(
            &arch_profile(HOOD_HW, CAB_TOP - 0.005, ARCH_SPRING, 20),
            len,
        ),
        Mat::Brushed,
    );
    let plate = arch_profile(HOOD_HW + 0.01, CAB_TOP, ARCH_SPRING, 20);
    b.part(
        "FrontPlate",
        hood,
        at(0.0, 0.0, HOOD_Z1 + PLATE_T / 2.0),
        extrude(&plate, PLATE_T),
        Mat::Black,
    );
    b.part(
        "RearPlate",
        hood,
        at(0.0, 0.0, HOOD_Z0 - PLATE_T / 2.0),
        extrude(&plate, PLATE_T),
        Mat::Black,
    );
    // Vent slots low on each side.
    for (name, s) in [("VentLeft", -1.0), ("VentRight", 1.0)] {
        b.part(
            name,
            hood,
            at(s * (HOOD_HW + 0.001), 1.05, -0.12),
            cuboid(0.004, 0.025, 0.5),
            Mat::Dark,
        );
    }
    // Fasteners around both plates.
    let mut n = 0;
    for (z, dir) in [(FRONT_Z, 1.0), (REAR_Z, -1.0)] {
        for (x, y) in [
            (-0.31, 1.06),
            (0.31, 1.06),
            (-0.30, 1.34),
            (0.30, 1.34),
            (-0.18, 1.52),
            (0.18, 1.52),
        ] {
            n += 1;
            b.part(
                &format!("Screw{n}"),
                hood,
                along_z(x, y, z + dir * 0.003),
                cyl(0.008, 0.006),
                Mat::Steel,
            );
        }
    }
    // Rear handles.
    for (i, x) in [-0.2, 0.2].into_iter().enumerate() {
        let z = REAR_Z - 0.035;
        b.part(
            &format!("RearHandle{}", i + 1),
            hood,
            at(x, 1.2, z),
            cyl(0.008, 0.14),
            Mat::Steel,
        );
        for dy in [-0.06, 0.06] {
            b.part(
                "RearHandleStub",
                hood,
                along_z(x, 1.2 + dy, REAR_Z - 0.0165),
                cyl(0.007, 0.035),
                Mat::Steel,
            );
        }
    }
    // Exhaust stack and cooling-fan motor on top of the hood.
    b.part(
        "FanCollar",
        hood,
        at(0.0, 1.62, -0.12),
        cyl(0.09, 0.03),
        Mat::Black,
    );
    b.part(
        "FanMotor",
        hood,
        at(0.0, 1.70, -0.12),
        cyl(0.055, 0.13),
        Mat::Black,
    );
    b.part(
        "FanCap",
        hood,
        at(0.0, 1.775, -0.12),
        cyl(0.04, 0.02),
        Mat::Steel,
    );
}

/// The roasting drum lives inside the hood; it is hidden but modelled so the
/// pivot exists and could be exposed (e.g. with a cut-away) later.
fn drum(b: &mut Builder, root: usize) {
    let drum = b.node("Drum", root, at(0.0, 1.25, -0.08));
    b.part(
        "DrumShell",
        drum,
        along_z(0.0, 0.0, 0.0),
        cyl(0.27, 0.56),
        Mat::Steel,
    );
    for k in 0..4 {
        let a = FRAC_PI_2 * k as f32;
        b.part(
            "DrumPaddle",
            drum,
            at(a.cos() * 0.25, a.sin() * 0.25, 0.0).with_rotation(Quat::from_rotation_z(a)),
            cuboid(0.06, 0.02, 0.54),
            Mat::Steel,
        );
    }
}

/// Hopper funnel dimensions: throat y, rim radius, throat radius, wall.
pub(super) const HOPPER_FUNNEL: (f32, f32, f32, f32) = (1.60, 0.325, 0.045, 0.008);

fn hopper(b: &mut Builder, root: usize) {
    let hop = b.node("Hopper", root, at(0.0, 0.0, HOPPER_Z));
    b.part(
        "HopperFunnel",
        hop,
        Transform::IDENTITY,
        lathe(
            &funnel_profile(
                HOPPER_FUNNEL.0,
                HOPPER_TOP,
                HOPPER_FUNNEL.1,
                HOPPER_FUNNEL.2,
                HOPPER_FUNNEL.3,
            ),
            48,
        ),
        Mat::Black,
    );
    // Housing that carries the throat onto the front plate.
    b.part(
        "ThroatHousing",
        hop,
        at(0.0, 1.57, -0.035),
        cuboid(0.12, 0.10, 0.17),
        Mat::Black,
    );
    // Perforated guard on the plate below the throat.
    b.part(
        "Guard",
        hop,
        at(0.0, 1.46, FRONT_Z - HOPPER_Z + 0.004),
        cuboid(0.17, 0.20, 0.008),
        Mat::Guard,
    );
    b.part(
        "GuardFrame",
        hop,
        at(0.0, 1.46, FRONT_Z - HOPPER_Z + 0.002),
        cuboid(0.19, 0.22, 0.004),
        Mat::Steel,
    );
    // Sliding gate: pivot at the lever base on the housing's right side.
    let gate = b.node("HopperGate", hop, at(0.06, 1.55, 0.0));
    b.part(
        "GatePlate",
        gate,
        at(-0.015, 0.0, 0.0),
        cuboid(0.07, 0.006, 0.09),
        Mat::Steel,
    );
    b.part(
        "GateLever",
        gate,
        along_x(0.05, 0.0, 0.0),
        cyl(0.006, 0.10),
        Mat::Steel,
    );
    b.part(
        "GateKnob",
        gate,
        at(0.105, 0.0, 0.0),
        ball(0.014),
        Mat::Chrome,
    );
}

fn front_fittings(b: &mut Builder, root: usize) {
    let front = b.node("FrontFittings", root, at(0.0, 0.0, FRONT_Z));
    // Sight glass in a steel ring, with a lamp ring beside it.
    b.part(
        "SightRing",
        front,
        along_z(0.0, 1.28, 0.012),
        cyl(0.045, 0.024),
        Mat::Steel,
    );
    b.part(
        "SightGlass",
        front,
        along_z(0.0, 1.28, 0.0255),
        cyl(0.034, 0.003),
        Mat::Glass,
    );
    b.part(
        "LampRing",
        front,
        along_z(0.14, 1.28, 0.006),
        cyl(0.026, 0.012),
        Mat::Steel,
    );
    b.part(
        "LampLens",
        front,
        along_z(0.14, 1.28, 0.0125),
        cyl(0.016, 0.003),
        Mat::Dark,
    );
    b.part(
        "Thermowell",
        front,
        along_z(-0.11, 1.29, 0.012),
        cyl(0.011, 0.024),
        Mat::Dark,
    );
    // Warning triangle.
    let tri = [
        Vec2::new(-0.035, -0.03),
        Vec2::new(0.035, -0.03),
        Vec2::new(0.0, 0.032),
    ];
    b.part(
        "WarningTriangle",
        front,
        at(-0.27, 1.07, 0.002),
        extrude(&tri, 0.004),
        Mat::Yellow,
    );

    // Trier: hinged at the front plate, sphere handle at the tip.
    let trier = b.node("Trier", front, at(0.0, 1.16, 0.0));
    b.part(
        "TrierSocket",
        trier,
        along_z(0.0, 0.0, 0.01),
        cyl(0.026, 0.02),
        Mat::Steel,
    );
    b.part(
        "TrierTube",
        trier,
        along_z(0.0, 0.0, 0.085),
        cyl(0.012, 0.15),
        Mat::Chrome,
    );
    b.part(
        "TrierKnob",
        trier,
        at(0.0, 0.0, 0.17),
        ball(0.03),
        Mat::Chrome,
    );
    b.part(
        "TrierBar",
        trier,
        along_x(0.0, 0.035, 0.05),
        cyl(0.007, 0.26),
        Mat::Steel,
    );
    b.part(
        "TrierPost",
        trier,
        at(0.0, 0.02, 0.05),
        cuboid(0.012, 0.04, 0.012),
        Mat::Steel,
    );

    // Curved silver discharge gate, hinged at its top edge.
    let gate = b.node("DischargeGate", front, at(0.0, 1.13, 0.0));
    let shell = [
        Vec2::new(0.096, -0.004),
        Vec2::new(0.166, -0.114),
        Vec2::new(0.17, -0.11),
        Vec2::new(0.10, 0.0),
    ];
    b.part(
        "GateShell",
        gate,
        Transform::IDENTITY,
        lathe_arc(&shell, 16, -1.15, 1.15),
        Mat::Steel,
    );
    b.part(
        "GateHinge",
        gate,
        along_x(0.0, 0.0, 0.0),
        cyl(0.008, 0.22),
        Mat::Steel,
    );
}

fn cooling_pan(b: &mut Builder, root: usize) {
    let pan = b.node("CoolingPan", root, at(0.0, 0.0, PAN_Z));
    let profile = [
        Vec2::new(0.0, 0.72),
        Vec2::new(0.395, 0.72),
        Vec2::new(PAN_R, 0.75),
        Vec2::new(PAN_R, 0.955),
        Vec2::new(0.412, 0.955),
        Vec2::new(0.412, PAN_FLOOR),
        Vec2::new(0.0, PAN_FLOOR),
    ];
    b.part(
        "PanTub",
        pan,
        Transform::IDENTITY,
        lathe(&profile, 64),
        Mat::Black,
    );
    b.part(
        "PanLip",
        pan,
        at(0.0, 0.958, 0.0),
        Torus::new(PAN_R - 0.0205, PAN_R + 0.0075)
            .mesh()
            .minor_resolution(8)
            .major_resolution(64)
            .build(),
        Mat::Steel,
    );
    b.part(
        "PanFloor",
        pan,
        at(0.0, PAN_FLOOR + 0.004, 0.0).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
        Circle::new(0.408).mesh().resolution(64).build(),
        Mat::PanFloor,
    );
    // Agitator: brass dome, hub and radial stirring arms; spins about Y.
    let ag = b.node("Agitator", pan, at(0.0, PAN_FLOOR + 0.004, 0.0));
    b.part(
        "AgitatorHub",
        ag,
        at(0.0, 0.03, 0.0),
        cyl(0.032, 0.06),
        Mat::Brass,
    );
    b.part(
        "AgitatorDome",
        ag,
        at(0.0, 0.058, 0.0),
        ball(0.05).scaled_by(Vec3::new(1.0, 0.85, 1.0)),
        Mat::Brass,
    );
    for k in 0..2 {
        let yaw = Quat::from_rotation_y(FRAC_PI_2 * k as f32 + AGITATOR_ARM_YAW);
        b.part(
            "AgitatorArm",
            ag,
            Transform::from_translation(Vec3::new(0.0, 0.035, 0.0)).with_rotation(yaw),
            cuboid(2.0 * AGITATOR_ARM_HALF, 0.014, 0.022),
            Mat::Steel,
        );
        for s in [-1.0f32, 1.0] {
            // Outer paddle: sweeps the wall and turns beans back inward.
            b.part(
                "AgitatorPaddle",
                ag,
                Transform::from_translation(yaw * Vec3::new(s * PADDLE_R, PADDLE_HALF.y, 0.0))
                    .with_rotation(yaw * Quat::from_rotation_y(PADDLE_YAW)),
                cuboid(
                    2.0 * PADDLE_HALF.x,
                    2.0 * PADDLE_HALF.y,
                    2.0 * PADDLE_HALF.z,
                ),
                Mat::Steel,
            );
            b.part(
                "AgitatorBlade",
                ag,
                Transform::from_translation(yaw * Vec3::new(s * 0.30, 0.0165, 0.0))
                    .with_rotation(yaw * Quat::from_rotation_y(BLADE_YAW)),
                cuboid(0.03, 0.033, 0.09),
                Mat::Steel,
            );
        }
    }
}

/// Rest yaw of the first agitator bar; the two bars cross at 90 degrees, so
/// the four arms are at this yaw plus multiples of a quarter turn.
pub const AGITATOR_ARM_YAW: f32 = 0.3;
/// Half length of an agitator bar. The pan wall is at 0.412, so the tips come
/// within a few millimetres of it and nothing can bank up behind them.
/// Yaw of the mid-arm blades. Negative slants them so they turn beans towards
/// the centre rather than the wall.
pub const BLADE_YAW: f32 = -0.5;
pub const AGITATOR_ARM_HALF: f32 = 0.405;
/// The outer paddle on each bar end: centre radius, half extents (box frame)
/// and yaw. Its slant turns the beans it meets towards the centre.
pub const PADDLE_R: f32 = 0.369;
pub const PADDLE_HALF: Vec3 = Vec3::new(0.012, 0.025, 0.034);
pub const PADDLE_YAW: f32 = -1.0;

/// The console knobs' sweep (radians): 0% points down-left, 100% down-right,
/// 270 degrees clockwise between them, 50% straight up.
pub const KNOB_SWEEP: f32 = 1.5 * std::f32::consts::PI;
/// Scale marks per knob: one every 10%, from 0 to 100.
pub const KNOB_TICKS: usize = 11;
/// The knob centres on the console face (face-local x and y).
const KNOB_X: f32 = 0.047;
const KNOB_Y: f32 = 0.022;
/// Radius of a dial's backing plate.
const DIAL_R: f32 = 0.037;

/// The pointer's rotation about the face normal (counter-clockwise, 0 = up) for a
/// value in percent. Out-of-range values stop at the ends.
pub fn knob_angle(percent: f32) -> f32 {
    (0.5 - percent.clamp(0.0, 100.0) / 100.0) * KNOB_SWEEP
}

/// The value in percent a pointer angle shows: the inverse of [`knob_angle`].
#[cfg(test)]
pub fn knob_value(angle: f32) -> f32 {
    ((0.5 - angle / KNOB_SWEEP) * 100.0).clamp(0.0, 100.0)
}

/// 3 x 5 pixel glyphs for the dial lettering, top row first, 3 bits per row.
fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        'A' => [2, 5, 7, 5, 5],
        'G' => [7, 4, 5, 5, 7],
        'I' => [7, 2, 2, 2, 7],
        'R' => [6, 5, 6, 5, 5],
        'S' => [7, 4, 7, 1, 7],
        _ => [0; 5],
    }
}

/// Raised lettering centred on the origin, in the XY plane facing +Z: one small
/// block per lit pixel, merged into one mesh.
fn lettering(text: &str, pixel: f32) -> Mesh {
    let width = text.chars().count() as f32 * 4.0 - 1.0;
    let mut out: Option<Mesh> = None;
    for (n, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).into_iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                let x = (n as f32 * 4.0 + col as f32 + 0.5 - width / 2.0) * pixel;
                let y = (2.0 - row as f32) * pixel;
                let block = cuboid(pixel, pixel, 0.0015).translated_by(Vec3::new(x, y, 0.0));
                match &mut out {
                    Some(m) => m.merge(&block).expect("cuboids share attributes"),
                    None => out = Some(block),
                }
            }
        }
    }
    out.unwrap_or_else(|| cuboid(pixel, pixel, 0.0015))
}

/// One rotary dial on the console face: a static plate with scale marks and
/// lettering (`{name}Dial`), and the knob that turns (`{name}Knob`, pointer up).
/// The scale marks (`{name}Tick0` .. `{name}Tick10`) double as the lit indicator.
fn dial(b: &mut Builder, face: usize, name: &str, label: &str, x: f32, pointer: Mat) {
    let dial = b.node(&format!("{name}Dial"), face, at(x, KNOB_Y, 0.0));
    b.part(
        "DialPlate",
        dial,
        along_z(0.0, 0.0, 0.002),
        cyl(DIAL_R, 0.004),
        Mat::Dark,
    );
    for i in 0..KNOB_TICKS {
        let turn = Quat::from_rotation_z(knob_angle(i as f32 * 10.0));
        let long = i % 5 == 0;
        let (len, wide) = if long {
            (0.012, 0.0034)
        } else {
            (0.009, 0.0024)
        };
        b.part(
            &format!("{name}Tick{i}"),
            dial,
            Transform::from_translation(turn * Vec3::new(0.0, 0.0245 + len / 2.0, 0.0050))
                .with_rotation(turn),
            cuboid(wide, len, 0.003),
            Mat::Ink,
        );
    }
    for (part, text, dx, dy) in [
        ("DialZero", "0", -0.033, -0.045),
        ("DialHundred", "100", 0.029, -0.045),
        ("DialName", label, -0.006, -0.045),
    ] {
        b.part(
            part,
            dial,
            at(dx, dy, 0.001),
            lettering(text, 0.0019),
            Mat::Ink,
        );
    }
    let knob = b.node(&format!("{name}Knob"), dial, Transform::IDENTITY);
    b.part(
        "KnobSkirt",
        knob,
        along_z(0.0, 0.0, 0.009),
        cyl(0.022, 0.010),
        Mat::Steel,
    );
    b.part(
        "KnobCap",
        knob,
        along_z(0.0, 0.0, 0.020),
        cyl(0.017, 0.014),
        Mat::Black,
    );
    b.part(
        "KnobPointer",
        knob,
        at(0.0, 0.010, 0.028),
        cuboid(0.0048, 0.020, 0.004),
        pointer,
    );
}

fn console(b: &mut Builder, root: usize) {
    let x = -0.433;
    let con = b.node("Console", root, at(x, 0.0, 0.0));
    // Side profile in (z, y); extruded across X.
    let side = [
        Vec2::new(0.38, 0.80),
        Vec2::new(0.60, 0.80),
        Vec2::new(0.60, 0.95),
        Vec2::new(0.40, 1.15),
        Vec2::new(0.38, 1.15),
    ];
    b.part(
        "ConsoleBody",
        con,
        Transform::from_rotation(Quat::from_rotation_y(-FRAC_PI_2)),
        extrude(&side, 0.20),
        Mat::Black,
    );
    // Local frame on the sloped face: +Y up the slope, +Z out of the face.
    let up = Vec2::new(-0.20, 0.20).normalize();
    let face = b.node(
        "ConsoleFace",
        con,
        at(0.0, 1.05, 0.50).with_rotation(Quat::from_rotation_x(up.x.atan2(up.y))),
    );
    b.part(
        "ScreenFrame",
        face,
        at(0.0, 0.098, 0.002),
        cuboid(0.16, 0.060, 0.004),
        Mat::Label,
    );
    b.part(
        "Screen",
        face,
        at(0.0, 0.098, 0.004),
        cuboid(0.135, 0.044, 0.004),
        Mat::Screen,
    );
    dial(b, face, "Gas", "GAS", -KNOB_X, Mat::Yellow);
    dial(b, face, "Air", "AIR", KNOB_X, Mat::Ink);
    for (i, bx) in [-0.07, -0.025, 0.02].into_iter().enumerate() {
        let button = b.node(&format!("Button{}", i + 1), face, at(bx, -0.064, 0.0));
        b.part(
            "ButtonBezel",
            button,
            at(0.0, 0.0, 0.005),
            extrude(&rounded_rect(0.018, 0.032, [0.017; 4], 6), 0.01),
            Mat::Steel,
        );
        let cap = |half_h| extrude(&rounded_rect(0.0135, half_h, [0.0135; 4], 6), 0.006);
        b.part(
            "ButtonGreen",
            button,
            at(0.0, 0.0165, 0.0105),
            cap(0.0145),
            Mat::Green,
        );
        b.part(
            "ButtonRed",
            button,
            at(0.0, -0.0165, 0.0105),
            cap(0.0145),
            Mat::Red,
        );
    }
    let sel = b.node("Selector", face, at(0.075, -0.064, 0.0));
    b.part(
        "SelectorRing",
        sel,
        along_z(0.0, 0.0, 0.002),
        cyl(0.027, 0.004),
        Mat::Steel,
    );
    b.part(
        "SelectorKnob",
        sel,
        along_z(0.0, 0.0, 0.012),
        cyl(0.02, 0.016),
        Mat::Black,
    );
    b.part(
        "SelectorPointer",
        sel,
        at(0.0, 0.006, 0.0215),
        cuboid(0.005, 0.02, 0.005),
        Mat::Chrome,
    );
    for (sx, sy) in [
        (-0.09, -0.125),
        (0.09, -0.125),
        (-0.09, 0.132),
        (0.09, 0.132),
    ] {
        b.part(
            "ConsoleScrew",
            face,
            along_z(sx, sy, 0.002),
            cyl(0.005, 0.004),
            Mat::Steel,
        );
    }
    // Emergency stop on the front lip: yellow collar and red mushroom.
    b.part(
        "EStopCollar",
        con,
        along_z(0.0, 0.865, 0.62),
        cyl(0.045, 0.04),
        Mat::Yellow,
    );
    b.part(
        "EStopButton",
        con,
        along_z(0.0, 0.865, 0.652),
        cyl(0.03, 0.026),
        Mat::Red,
    );
}

fn rear_details(b: &mut Builder, root: usize) {
    let rear = b.node("RearDetails", root, Transform::IDENTITY);
    let z = CAB_Z0 - 0.002;
    // Access panels and labels on the back of the cabinet.
    for (i, x) in [-0.19, 0.19].into_iter().enumerate() {
        b.part(
            &format!("RearPanel{}", i + 1),
            rear,
            at(x, 0.52, z),
            cuboid(0.34, 0.5, 0.004),
            Mat::BlackPanel,
        );
    }
    b.part(
        "IdPlate",
        rear,
        at(0.1, 0.86, z - 0.0005),
        cuboid(0.2, 0.1, 0.004),
        Mat::Label,
    );
    b.part(
        "WarningLabel",
        rear,
        at(-0.12, 0.50, z - 0.004),
        cuboid(0.13, 0.17, 0.003),
        Mat::Label,
    );
    for (i, (x, y)) in [(0.01, 0.89), (0.19, 0.89), (0.01, 0.83), (0.19, 0.83)]
        .into_iter()
        .enumerate()
    {
        b.part(
            &format!("PlateScrew{}", i + 1),
            rear,
            along_z(x, y, z - 0.002),
            cyl(0.007, 0.004),
            Mat::Steel,
        );
    }
    for (i, x) in [-0.33, 0.33].into_iter().enumerate() {
        b.part(
            &format!("PanelLatch{}", i + 1),
            rear,
            along_z(x, 0.52, z - 0.003),
            cyl(0.012, 0.006),
            Mat::Steel,
        );
    }
    // Stainless exhaust outlet low on the operator's left.
    b.part(
        "ExhaustPipe",
        rear,
        along_z(-0.30, 0.30, -0.6275),
        cyl(0.06, 0.155),
        Mat::Brushed,
    );
    b.part(
        "ExhaustFlange",
        rear,
        along_z(-0.30, 0.30, -0.700),
        cyl(0.075, 0.01),
        Mat::Steel,
    );
    b.part(
        "ExhaustBand",
        rear,
        along_z(-0.30, 0.30, -0.60),
        cyl(0.065, 0.012),
        Mat::Steel,
    );
    // Gas supply pipe down the operator's right side.
    let gas_x = CAB_HW + 0.117;
    b.part(
        "GasRiser",
        rear,
        at(gas_x, 0.45, -0.40),
        cyl(0.016, 0.70),
        Mat::Steel,
    );
    b.part(
        "GasBranch",
        rear,
        along_x(CAB_HW + 0.06, 0.80, -0.40),
        cyl(0.012, 0.12),
        Mat::Steel,
    );
    b.part(
        "GasElbow",
        rear,
        at(gas_x, 0.80, -0.40),
        ball(0.02),
        Mat::Steel,
    );
    b.part(
        "GasValve",
        rear,
        at(gas_x, 0.62, -0.40),
        cyl(0.02, 0.05),
        Mat::Yellow,
    );
    b.part(
        "GasFoot",
        rear,
        at(gas_x, 0.10, -0.40),
        cyl(0.02, 0.02),
        Mat::Rubber,
    );
}

/// Tall black cyclone with its fan motor, plus the duct back to the roaster.
fn cyclone(b: &mut Builder, root: usize) {
    let cy = b.node("Cyclone", root, at(CYCLONE_X, 0.0, CYCLONE_Z));
    let r = 0.19;
    let profile = [
        Vec2::new(0.0, 0.14),
        Vec2::new(0.07, 0.14),
        Vec2::new(r, 0.66),
        Vec2::new(r, 2.10),
        Vec2::new(0.0, 2.10),
    ];
    b.part(
        "CycloneBody",
        cy,
        Transform::IDENTITY,
        lathe(&profile, 40),
        Mat::Cyclone,
    );
    b.part(
        "CollectionCan",
        cy,
        at(0.0, 0.07, 0.0),
        cyl(0.10, 0.14),
        Mat::Cyclone,
    );
    b.part(
        "CycloneHatch",
        cy,
        at(0.0, 0.40, r * 0.55),
        cuboid(0.12, 0.16, 0.05).rotated_by(Quat::from_rotation_x(-0.25)),
        Mat::Dark,
    );
    b.part(
        "CycloneBandLow",
        cy,
        at(0.0, 1.00, 0.0),
        cyl(r + 0.004, 0.02),
        Mat::Steel,
    );
    b.part(
        "CycloneBandHigh",
        cy,
        at(0.0, 1.75, 0.0),
        cyl(r + 0.004, 0.02),
        Mat::Steel,
    );
    b.part(
        "CycloneFlange",
        cy,
        at(0.0, 2.12, 0.0),
        cyl(0.2286, 0.04),
        Mat::Cyclone,
    );
    b.part(
        "FanHousing",
        cy,
        at(0.0, 2.2, 0.0),
        cyl(0.10, 0.12),
        Mat::Cyclone,
    );
    b.part(
        "FanCap",
        cy,
        at(0.0, 2.2506, 0.0),
        cyl(0.07, 0.02),
        Mat::Steel,
    );
    // Duct: from the roaster's stack to the cyclone's upper side.
    let duct_y = 1.96;
    let duct = b.node("Duct", root, Transform::IDENTITY);
    b.part(
        "StackPipe",
        duct,
        at(0.0, 1.78, CYCLONE_Z),
        cyl(0.05, 0.36),
        Mat::Brushed,
    );
    b.part(
        "StackElbow",
        duct,
        at(0.0, duct_y, CYCLONE_Z),
        ball(0.058),
        Mat::Steel,
    );
    let len = CYCLONE_X - 0.0 - r + 0.02;
    b.part(
        "DuctRun",
        duct,
        along_x(len / 2.0, duct_y, CYCLONE_Z),
        cyl(0.05, len),
        Mat::Cyclone,
    );
    b.part(
        "DuctBand",
        duct,
        along_x(0.45, duct_y, CYCLONE_Z),
        cyl(0.056, 0.02),
        Mat::Steel,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::mesh::test_util::positions;

    #[test]
    fn knob_angles_map_both_ways() {
        assert_eq!(knob_angle(50.0), 0.0);
        assert!((knob_angle(0.0) - 0.75 * std::f32::consts::PI).abs() < 1e-6);
        assert_eq!(knob_angle(100.0), -knob_angle(0.0));
        for i in 0..=100 {
            let v = i as f32;
            assert!((knob_value(knob_angle(v)) - v).abs() < 1e-3, "{v}");
        }
        // Clockwise as the value rises.
        assert!(knob_angle(60.0) < knob_angle(40.0));
    }

    #[test]
    fn knob_values_and_angles_clamp() {
        assert_eq!(knob_angle(-20.0), knob_angle(0.0));
        assert_eq!(knob_angle(250.0), knob_angle(100.0));
        assert_eq!(knob_value(10.0), 0.0);
        assert_eq!(knob_value(-10.0), 100.0);
    }

    /// Face-local (min, max) in x and y of the meshes under (and at) `name`.
    fn on_face(specs: &[Spec], i: usize) -> (Vec2, Vec2) {
        let face = specs.iter().position(|s| s.name == "ConsoleFace").unwrap();
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for (j, s) in specs.iter().enumerate() {
            let Some(mesh) = &s.mesh else { continue };
            let mut m = Mat4::IDENTITY;
            let (mut k, mut inside) = (j, false);
            while k != face {
                inside |= k == i;
                m = specs[k].transform.to_matrix() * m;
                match specs[k].parent {
                    Some(p) => k = p,
                    None => break,
                }
            }
            if k == face && inside {
                for p in positions(mesh) {
                    let q = m.transform_point3(p).truncate();
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
            }
        }
        (lo, hi)
    }

    #[test]
    fn dials_fit_on_the_face_without_overlapping_anything() {
        let specs = build_parts();
        let face = specs.iter().position(|s| s.name == "ConsoleFace").unwrap();
        let on: Vec<usize> = (0..specs.len())
            .filter(|&i| specs[i].parent == Some(face))
            .collect();
        for &d in on.iter().filter(|&&i| specs[i].name.ends_with("Dial")) {
            let (lo, hi) = on_face(&specs, d);
            let name = &specs[d].name;
            assert!(lo.x > -0.10 && hi.x < 0.10, "{name} off the face {lo} {hi}");
            assert!(lo.y > -0.14 && hi.y < 0.14, "{name} off the face {lo} {hi}");
            for &o in on.iter().filter(|&&o| o != d) {
                // The screen's two layers overlap each other, not the dials.
                let (a, b) = on_face(&specs, o);
                assert!(
                    !(lo.cmplt(b).all() && a.cmplt(hi).all()),
                    "{name} overlaps {} ({a} .. {b} and {lo} .. {hi})",
                    specs[o].name
                );
            }
        }
        assert_eq!(
            on.iter()
                .filter(|&&i| specs[i].name.ends_with("Dial"))
                .count(),
            2
        );
    }

    #[test]
    fn each_dial_has_a_knob_and_eleven_marks() {
        let specs = build_parts();
        for name in ["Gas", "Air"] {
            for part in ["Dial", "Knob"] {
                assert!(specs.iter().any(|s| s.name == format!("{name}{part}")));
            }
            let ticks = specs
                .iter()
                .filter(|s| s.name.starts_with(&format!("{name}Tick")))
                .count();
            assert_eq!(ticks, KNOB_TICKS);
        }
    }
}
