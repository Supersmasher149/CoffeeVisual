//! The roastery's finishing props, as plain data (no ECS, unit-tested): a steel
//! packing bench with a scale, retail bags and a cupping tray, a wall shelf with
//! jars of beans, a clipboard roast log, a fire extinguisher with its sign, an
//! electrical panel with conduit and a power socket, a clock, a broom and dustpan,
//! a floor drain, hazard tape and a few oil stains.
//!
//! Every prop is a [`Group`] of [`Piece`]s in world space. `mod.rs` merges the
//! pieces by material (and shadow flag) into a handful of meshes, so the whole set
//! costs a few dozen draws; the retail bags reuse `bag.rs`'s pouch mesh.

use super::geom::{Quads, cuboid, merged, tube};
use super::room::*;
use crate::roaster::mesh::lathe;
use crate::roaster::textures::hash;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The materials the props use (built in `mod.rs`, indexed by `as usize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mat {
    Stainless,
    Frame,
    Galv,
    Chrome,
    Plank,
    Hardboard,
    Kraft,
    Cream,
    Glass,
    Bean0,
    Bean1,
    Bean2,
    Bean3,
    Bean4,
    TinRed,
    TinCream,
    Red,
    Rubber,
    Display,
    Coffee,
    Paper,
    Tape,
    Stain,
    Drain,
    Panel,
    Blue,
    Straw,
    Bag0,
    Bag1,
    Bag2,
}

impl Mat {
    pub const ALL: [Mat; 30] = [
        Mat::Stainless,
        Mat::Frame,
        Mat::Galv,
        Mat::Chrome,
        Mat::Plank,
        Mat::Hardboard,
        Mat::Kraft,
        Mat::Cream,
        Mat::Glass,
        Mat::Bean0,
        Mat::Bean1,
        Mat::Bean2,
        Mat::Bean3,
        Mat::Bean4,
        Mat::TinRed,
        Mat::TinCream,
        Mat::Red,
        Mat::Rubber,
        Mat::Display,
        Mat::Coffee,
        Mat::Paper,
        Mat::Tape,
        Mat::Stain,
        Mat::Drain,
        Mat::Panel,
        Mat::Blue,
        Mat::Straw,
        Mat::Bag0,
        Mat::Bag1,
        Mat::Bag2,
    ];
}

/// What a piece is drawn with: its own mesh (already in world space) or the shared
/// retail pouch mesh placed by the piece's transform.
pub enum Shape {
    Mesh(Mesh),
    Bag,
}

pub struct Piece {
    pub name: &'static str,
    pub shape: Shape,
    pub mat: Mat,
    /// World transform; only used by `Shape::Bag` (meshes are baked).
    pub at: Transform,
    /// Whether it casts into the key light's shadow map.
    pub shadow: bool,
}

pub struct Group {
    /// For the tests' messages and lookups.
    #[allow(dead_code)]
    pub name: &'static str,
    /// A decal lying on the floor (tape, stains, drain): not an obstacle.
    pub flat: bool,
    pub pieces: Vec<Piece>,
}

impl Group {
    fn new(name: &'static str) -> Self {
        Group {
            name,
            flat: false,
            pieces: Vec::new(),
        }
    }
    fn add(&mut self, name: &'static str, mat: Mat, mesh: Mesh) {
        self.push(name, mat, mesh, false);
    }
    fn cast(&mut self, name: &'static str, mat: Mat, mesh: Mesh) {
        self.push(name, mat, mesh, true);
    }
    fn push(&mut self, name: &'static str, mat: Mat, mesh: Mesh, shadow: bool) {
        self.pieces.push(Piece {
            name,
            shape: Shape::Mesh(mesh),
            mat,
            at: Transform::IDENTITY,
            shadow,
        });
    }
}

// ----------------------------------------------------------------- helpers

fn bx(c: [f32; 3], s: [f32; 3]) -> Mesh {
    cuboid(Vec3::from(c), Vec3::from(s))
}

/// A vertical cylinder centred at `c`.
fn cyl(c: [f32; 3], r: f32, h: f32) -> Mesh {
    Cylinder::new(r, h)
        .mesh()
        .resolution(24)
        .build()
        .translated_by(Vec3::from(c))
}

/// Turns `m` by `q` about the world point `about`.
fn turn(m: Mesh, about: Vec3, q: Quat) -> Mesh {
    m.transformed_by(Transform {
        translation: about - q * about,
        rotation: q,
        scale: Vec3::ONE,
    })
}

/// A flat quad facing +Z at depth `z` with a texture that reads upright.
fn paper_quad(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Mesh {
    let mut q = Quads::default();
    q.quad(
        [
            Vec3::new(x0, y0, z),
            Vec3::new(x1, y0, z),
            Vec3::new(x1, y1, z),
            Vec3::new(x0, y1, z),
        ],
        [
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
        ],
        Vec3::Z,
        Vec3::X,
    );
    q.into_mesh()
}

/// A cup / bowl: a closed thin-walled lathe from a (radius, height) outer profile
/// going up, rim, then the inner wall coming down.
fn vessel(outer: &[(f32, f32)], wall: f32) -> Mesh {
    let mut pts: Vec<Vec2> = outer.iter().map(|&(r, y)| Vec2::new(r, y)).collect();
    let n = outer.len();
    let top = outer[n - 1];
    pts.push(Vec2::new(top.0 - wall, top.1));
    for i in (1..n - 1).rev() {
        let (r, y) = outer[i];
        pts.push(Vec2::new((r - wall).max(0.0), y + wall * 0.6));
    }
    pts.push(Vec2::new(0.0, outer[0].1 + wall * 0.6));
    lathe(&pts, 24)
}

/// A scoop: a small bowl at the origin with a handle along +X, scaled and set down
/// at `at` turned by `yaw`.
fn spoon(at: Vec3, yaw: f32, scale: f32) -> Mesh {
    let bowl = vessel(
        &[
            (0.0, 0.0),
            (0.016, 0.001),
            (0.03, 0.012),
            (0.036, 0.03),
            (0.037, 0.034),
        ],
        0.002,
    );
    let handle = bx([0.115, 0.028, 0.0], [0.14, 0.006, 0.014]);
    merged([bowl, handle]).transformed_by(Transform {
        translation: at,
        rotation: Quat::from_rotation_y(yaw),
        scale: Vec3::splat(scale),
    })
}

// ------------------------------------------------------------------- bench

/// The packing bench stands against the back wall.
pub const BENCH_X: (f32, f32) = (1.25, 3.25);
pub const BENCH_Z: (f32, f32) = (BACK_Z + 0.02, BACK_Z + 0.72);
pub const BENCH_TOP: f32 = 0.90;

fn bench() -> Group {
    let mut g = Group::new("Bench");
    let cx = (BENCH_X.0 + BENCH_X.1) / 2.0;
    let w = BENCH_X.1 - BENCH_X.0;
    let zc = (BENCH_Z.0 + BENCH_Z.1) / 2.0;
    let (zb, zf) = (BENCH_Z.0 + 0.06, BENCH_Z.1 - 0.06);
    let dx = w / 2.0 - 0.06;
    // Stainless top with a rolled front edge and a back splash.
    g.cast(
        "BenchTop",
        Mat::Stainless,
        bx([cx, 0.88, zc], [w, 0.04, 0.7]),
    );
    g.cast(
        "BenchLip",
        Mat::Stainless,
        bx([cx, 0.855, BENCH_Z.1 - 0.01], [w, 0.05, 0.02]),
    );
    g.cast(
        "BenchSplash",
        Mat::Stainless,
        bx([cx, 0.97, BENCH_Z.0 + 0.01], [w, 0.14, 0.02]),
    );
    g.cast(
        "UnderShelf",
        Mat::Stainless,
        bx([cx, 0.25, zc], [w - 0.08, 0.02, 0.6]),
    );
    // Black frame: four legs, rails under the top and under the lower shelf.
    for (sx, z) in [(-1.0, zb), (1.0, zb), (-1.0, zf), (1.0, zf)] {
        g.cast(
            "Leg",
            Mat::Frame,
            bx([cx + sx * dx, 0.43, z], [0.05, 0.86, 0.05]),
        );
    }
    for (y, label) in [(0.82, "TopRail"), (0.22, "LowRail")] {
        for z in [zb, zf] {
            g.cast(label, Mat::Frame, bx([cx, y, z], [dx * 2.0, 0.04, 0.04]));
        }
        for sx in [-1.0, 1.0] {
            g.cast(
                label,
                Mat::Frame,
                bx([cx + sx * dx, y, zc], [0.04, 0.04, zf - zb]),
            );
        }
    }
    // Cartons of retail bags on the lower shelf.
    g.cast(
        "Carton",
        Mat::Kraft,
        turn(
            bx([cx - 0.6, 0.39, zc], [0.42, 0.26, 0.34]),
            Vec3::new(cx - 0.6, 0.0, zc),
            Quat::from_rotation_y(0.1),
        ),
    );
    g.cast(
        "Carton",
        Mat::Kraft,
        turn(
            bx([cx - 0.05, 0.37, zc + 0.02], [0.36, 0.22, 0.3]),
            Vec3::new(cx - 0.05, 0.0, zc),
            Quat::from_rotation_y(-0.08),
        ),
    );
    g.cast(
        "Carton",
        Mat::Kraft,
        bx([cx - 0.05, 0.54, zc + 0.02], [0.3, 0.12, 0.26]),
    );
    g.cast(
        "Carton",
        Mat::Kraft,
        bx([cx + 0.55, 0.37, zc - 0.01], [0.38, 0.22, 0.4]),
    );

    // On the top: a bench scale with a tray, a bowl of beans and a scoop.
    let top = BENCH_TOP;
    g.add(
        "ScaleBase",
        Mat::Cream,
        bx([1.75, top + 0.0175, -1.85], [0.26, 0.035, 0.2]),
    );
    g.add(
        "ScaleTray",
        Mat::Stainless,
        bx([1.75, top + 0.041, -1.86], [0.2, 0.012, 0.14]),
    );
    g.add(
        "ScaleDisplay",
        Mat::Display,
        bx([1.75, top + 0.0365, -1.762], [0.09, 0.003, 0.03]),
    );
    let tray_top = top + 0.047;
    g.add(
        "ScaleBowl",
        Mat::Stainless,
        vessel(
            &[
                (0.0, 0.0),
                (0.03, 0.0),
                (0.052, 0.014),
                (0.062, 0.038),
                (0.064, 0.042),
            ],
            0.0025,
        )
        .translated_by(Vec3::new(1.75, tray_top, -1.86)),
    );
    g.add(
        "ScaleBeans",
        Mat::Bean2,
        Sphere::new(0.056)
            .mesh()
            .uv(20, 10)
            .transformed_by(Transform {
                translation: Vec3::new(1.75, tray_top + 0.02, -1.86),
                scale: Vec3::new(1.0, 0.5, 1.0),
                ..default()
            }),
    );
    g.add(
        "Scoop",
        Mat::Stainless,
        spoon(Vec3::new(2.02, top, -1.78), 0.5, 1.3),
    );

    // Three retail bags, each in its own colour.
    for (x, z, yaw, mat) in [
        (2.30, -2.08, 0.35, Mat::Bag0),
        (2.47, -2.10, -0.12, Mat::Bag1),
        (2.64, -2.06, 0.5, Mat::Bag2),
    ] {
        g.pieces.push(Piece {
            name: "RetailBag",
            shape: Shape::Bag,
            mat,
            at: Transform::from_xyz(x, top + BAG_HALF_H * RETAIL_SCALE, z)
                .with_rotation(Quat::from_rotation_y(yaw))
                .with_scale(Vec3::splat(RETAIL_SCALE)),
            shadow: false,
        });
    }

    // The cupping tray: six small cups of coffee and two spoons.
    let (tx, tz) = (TRAY_X, TRAY_Z);
    g.add(
        "CuppingTray",
        Mat::Stainless,
        bx([tx, top + 0.0075, tz], [0.5, 0.015, 0.22]),
    );
    let tray_top = TRAY_TOP;
    let cup = [
        (0.0, 0.0),
        (0.02, 0.0),
        (0.024, 0.004),
        (0.034, 0.05),
        (0.036, 0.056),
    ];
    for i in 0..TRAY_CUPS {
        let x = cup_at(i).x;
        g.add(
            "Cup",
            Mat::Cream,
            vessel(&cup, 0.0025).translated_by(Vec3::new(x, tray_top, tz)),
        );
        g.add(
            "CupCoffee",
            Mat::Coffee,
            cyl([x, tray_top + 0.044, tz], 0.03, 0.002),
        );
    }
    g.add(
        "CupSpoon",
        Mat::Stainless,
        spoon(Vec3::new(2.86, top, -1.72), 0.2, 0.75),
    );
    g.add(
        "CupSpoon",
        Mat::Stainless,
        spoon(Vec3::new(3.02, top, -1.71), -0.15, 0.75),
    );
    g
}

/// The cupping tray: its centre, its top face and its cups in a row along X.
pub const TRAY_X: f32 = 3.0;
pub const TRAY_Z: f32 = -1.9;
pub const TRAY_TOP: f32 = BENCH_TOP + 0.015;
pub const TRAY_CUPS: usize = 6;

/// Where cup `i` (0 at the left) stands: the middle of its base.
pub fn cup_at(i: usize) -> Vec3 {
    let along = i as f32 - (TRAY_CUPS as f32 - 1.0) / 2.0;
    Vec3::new(TRAY_X + along * 0.078, TRAY_TOP, TRAY_Z)
}

/// Retail bag: the mesh is 2.6 tall, centred; scaled to about 0.2 m.
const RETAIL_SCALE: f32 = 0.075;
const BAG_HALF_H: f32 = 1.3;

// ------------------------------------------------------------------- shelf

pub const SHELF_Y: f32 = 1.5;
pub const SHELF_X: (f32, f32) = (1.65, 3.25);
const SHELF_DEPTH: f32 = 0.26;

fn shelf() -> Group {
    let mut g = Group::new("Shelf");
    let cx = (SHELF_X.0 + SHELF_X.1) / 2.0;
    let zc = BACK_Z + SHELF_DEPTH / 2.0;
    g.cast(
        "Plank",
        Mat::Plank,
        bx(
            [cx, SHELF_Y - 0.0175, zc],
            [SHELF_X.1 - SHELF_X.0, 0.035, SHELF_DEPTH],
        ),
    );
    // Two steel brackets: wall plate, arm under the plank and a diagonal brace.
    for x in [1.85, 3.05] {
        g.add(
            "BracketPlate",
            Mat::Frame,
            bx([x, SHELF_Y - 0.12, BACK_Z + 0.008], [0.03, 0.22, 0.015]),
        );
        g.add(
            "BracketArm",
            Mat::Frame,
            bx([x, SHELF_Y - 0.043, zc], [0.03, 0.015, SHELF_DEPTH - 0.02]),
        );
        let (dz, dy) = (0.2_f32, 0.15_f32);
        let len = (dz * dz + dy * dy).sqrt();
        let mid = Vec3::new(x, SHELF_Y - 0.05 - dy / 2.0, BACK_Z + 0.02 + dz / 2.0);
        g.add(
            "BracketBrace",
            Mat::Frame,
            turn(
                bx(mid.to_array(), [0.015, len, 0.012]),
                mid,
                Quat::from_rotation_x(dz.atan2(dy)),
            ),
        );
    }
    // Five jars of beans from green to dark roast.
    let beans = [Mat::Bean0, Mat::Bean1, Mat::Bean2, Mat::Bean3, Mat::Bean4];
    for (i, bean) in beans.into_iter().enumerate() {
        let x = 1.82 + 0.15 * i as f32;
        let z = BACK_Z + 0.14;
        g.add("JarBeans", bean, cyl([x, SHELF_Y + 0.07, z], 0.047, 0.14));
        g.add(
            "JarGlass",
            Mat::Glass,
            cyl([x, SHELF_Y + 0.08, z], 0.052, 0.16),
        );
        g.add(
            "JarLid",
            Mat::Chrome,
            cyl([x, SHELF_Y + 0.168, z], 0.054, 0.016),
        );
    }
    // Two tins and some boxes.
    for (x, mat) in [(2.62, Mat::TinRed), (2.76, Mat::TinCream)] {
        let z = BACK_Z + 0.14;
        g.add("Tin", mat, cyl([x, SHELF_Y + 0.055, z], 0.05, 0.11));
        g.add(
            "TinLid",
            Mat::Chrome,
            cyl([x, SHELF_Y + 0.116, z], 0.052, 0.012),
        );
    }
    g.add(
        "Box",
        Mat::Kraft,
        bx([2.98, SHELF_Y + 0.045, BACK_Z + 0.14], [0.16, 0.09, 0.11]),
    );
    g.add(
        "Box",
        Mat::Kraft,
        turn(
            bx([2.98, SHELF_Y + 0.12, BACK_Z + 0.14], [0.12, 0.06, 0.09]),
            Vec3::new(2.98, 0.0, BACK_Z + 0.14),
            Quat::from_rotation_y(0.2),
        ),
    );
    g.add(
        "Box",
        Mat::Kraft,
        bx([3.15, SHELF_Y + 0.05, BACK_Z + 0.13], [0.1, 0.1, 0.14]),
    );
    g
}

/// A clipboard with a roast log hung on the wall left of the shelf.
fn roast_log() -> Group {
    let mut g = Group::new("RoastLog");
    let (x, y) = (1.45, 1.52);
    g.add(
        "Clipboard",
        Mat::Hardboard,
        bx([x, y, BACK_Z + 0.006], [0.23, 0.32, 0.012]),
    );
    g.add(
        "LogSheet",
        Mat::Paper,
        paper_quad(x - 0.1, x + 0.1, y - 0.15, y + 0.14, BACK_Z + 0.0125),
    );
    g.add(
        "Clip",
        Mat::Chrome,
        bx([x, y + 0.165, BACK_Z + 0.014], [0.08, 0.026, 0.012]),
    );
    g
}

// ------------------------------------------------------------ extinguisher

/// X of the extinguisher on the back wall.
pub const EXT_X: f32 = 0.30;

fn extinguisher() -> Group {
    let mut g = Group::new("Extinguisher");
    let (x, zc, y0) = (EXT_X, BACK_Z + 0.087, 0.95);
    let body = [
        (0.0, 0.0),
        (0.05, 0.0),
        (0.066, 0.012),
        (0.07, 0.035),
        (0.07, 0.34),
        (0.066, 0.38),
        (0.045, 0.41),
        (0.03, 0.425),
        (0.0, 0.425),
    ];
    let pts: Vec<Vec2> = body.iter().map(|&(r, y)| Vec2::new(r, y)).collect();
    g.cast(
        "ExtBody",
        Mat::Red,
        lathe(&pts, 28).translated_by(Vec3::new(x, y0, zc)),
    );
    let top = y0 + 0.425;
    g.add(
        "ExtValve",
        Mat::Chrome,
        cyl([x, top + 0.022, zc], 0.028, 0.045),
    );
    g.add(
        "ExtLever",
        Mat::Rubber,
        bx([x + 0.01, top + 0.06, zc], [0.13, 0.014, 0.03]),
    );
    g.add(
        "ExtGrip",
        Mat::Rubber,
        bx([x - 0.005, top + 0.03, zc], [0.1, 0.012, 0.03]),
    );
    g.add(
        "ExtGauge",
        Mat::Chrome,
        turn(
            cyl([x - 0.02, top + 0.015, zc + 0.036], 0.017, 0.012),
            Vec3::new(x - 0.02, top + 0.015, zc + 0.036),
            Quat::from_rotation_x(FRAC_PI_2),
        ),
    );
    // The hose runs from the valve down the side to a nozzle.
    let hose = [
        Vec3::new(x + 0.02, top + 0.005, zc),
        Vec3::new(x + 0.06, top - 0.01, zc),
        Vec3::new(x + 0.09, top - 0.06, zc),
        Vec3::new(x + 0.09, top - 0.2, zc),
        Vec3::new(x + 0.085, top - 0.3, zc),
    ];
    g.add("ExtHose", Mat::Rubber, tube(&hose, 0.008, 10));
    g.add(
        "ExtNozzle",
        Mat::Rubber,
        cyl([x + 0.085, top - 0.32, zc], 0.014, 0.05),
    );
    // Wall bracket: back plate and two straps.
    g.add(
        "ExtPlate",
        Mat::Frame,
        bx([x, y0 + 0.25, BACK_Z + 0.006], [0.06, 0.4, 0.012]),
    );
    for y in [y0 + 0.12, y0 + 0.3] {
        g.add("ExtStrap", Mat::Frame, cyl([x, y, zc], 0.074, 0.025));
    }
    // The sign plate above: a red square with a white extinguisher pictogram.
    let (sy, sz) = (1.85, BACK_Z + 0.004);
    g.add("SignPlate", Mat::Red, bx([x, sy, sz], [0.26, 0.26, 0.008]));
    let pz = BACK_Z + 0.0085;
    g.add(
        "SignBottle",
        Mat::Cream,
        bx([x - 0.03, sy - 0.02, pz], [0.05, 0.11, 0.003]),
    );
    g.add(
        "SignHead",
        Mat::Cream,
        bx([x - 0.03, sy + 0.055, pz], [0.032, 0.028, 0.003]),
    );
    let flame = Vec3::new(x + 0.05, sy - 0.02, pz);
    g.add(
        "SignFlame",
        Mat::Cream,
        turn(
            bx(flame.to_array(), [0.05, 0.05, 0.003]),
            flame,
            Quat::from_rotation_z(PI / 4.0),
        ),
    );
    g
}

// --------------------------------------------------------------- electrics

fn electrical() -> Group {
    let mut g = Group::new("Electrical");
    let (px, py) = (0.82, 1.35);
    g.add(
        "Panel",
        Mat::Panel,
        bx([px, py, BACK_Z + 0.035], [0.4, 0.5, 0.07]),
    );
    g.add(
        "PanelDoor",
        Mat::Frame,
        bx([px, py, BACK_Z + 0.0705], [0.36, 0.46, 0.002]),
    );
    g.add(
        "PanelHandle",
        Mat::Chrome,
        bx([px + 0.12, py, BACK_Z + 0.078], [0.012, 0.07, 0.012]),
    );
    // Conduit up from the panel, along the wall under the beams, to a junction box.
    let cz = BACK_Z + 0.022;
    let path = super::geom::bent_path(
        &[
            Vec3::new(1.0, py + 0.25, cz),
            Vec3::new(1.0, 3.05, cz),
            Vec3::new(3.5, 3.05, cz),
        ],
        0.12,
        8,
    );
    // Three pieces (riser, elbow, run) so each has a tight bounding box.
    let n = path.points.len();
    g.add(
        "Conduit",
        Mat::Galv,
        tube(&[path.legs[0].0, path.legs[0].1], 0.014, 10),
    );
    g.add(
        "Conduit",
        Mat::Galv,
        tube(&path.points[1..n - 1], 0.014, 10),
    );
    g.add(
        "Conduit",
        Mat::Galv,
        tube(&[path.legs[1].0, path.legs[1].1], 0.014, 10),
    );
    g.add(
        "JunctionBox",
        Mat::Panel,
        bx([3.55, 3.05, BACK_Z + 0.035], [0.12, 0.12, 0.07]),
    );
    for y in [2.0, 2.6] {
        g.add(
            "ConduitClip",
            Mat::Chrome,
            bx([1.0, y, BACK_Z + 0.012], [0.034, 0.022, 0.014]),
        );
    }
    for x in [1.55, 2.15, 2.75, 3.3] {
        g.add(
            "ConduitClip",
            Mat::Chrome,
            bx([x, 3.05, BACK_Z + 0.012], [0.022, 0.034, 0.014]),
        );
    }
    // The roaster's power socket below the panel, fed by a short conduit.
    g.add("SocketConduit", Mat::Galv, cyl([px, 0.96, cz], 0.014, 0.28));
    g.add(
        "SocketBox",
        Mat::Panel,
        bx([px, 0.78, BACK_Z + 0.03], [0.13, 0.13, 0.06]),
    );
    g.add(
        "Socket",
        Mat::Blue,
        turn(
            cyl([px, 0.78, BACK_Z + 0.075], 0.042, 0.03),
            Vec3::new(px, 0.78, BACK_Z + 0.075),
            Quat::from_rotation_x(FRAC_PI_2),
        ),
    );
    g
}

// ------------------------------------------------------------------- clock

fn clock() -> Group {
    let mut g = Group::new("Clock");
    let c = Vec3::new(2.25, 2.55, 0.0);
    let facing = Quat::from_rotation_x(FRAC_PI_2);
    let at = |z: f32| Vec3::new(c.x, c.y, z);
    let disc = |z: f32, r: f32, h: f32| {
        let p = at(z);
        turn(cyl(p.to_array(), r, h), p, facing)
    };
    g.add("ClockRim", Mat::Frame, disc(BACK_Z + 0.012, 0.165, 0.024));
    g.add("ClockFace", Mat::Cream, disc(BACK_Z + 0.0235, 0.15, 0.012));
    let zf = BACK_Z + 0.031;
    for i in 0..12 {
        let a = i as f32 * TAU / 12.0;
        let long = i % 3 == 0;
        let (len, w) = if long { (0.028, 0.008) } else { (0.016, 0.005) };
        let r = 0.135 - len / 2.0;
        let p = Vec3::new(c.x + a.sin() * r, c.y + a.cos() * r, zf);
        g.add(
            "ClockTick",
            Mat::Frame,
            turn(
                bx(p.to_array(), [w, len, 0.002]),
                p,
                Quat::from_rotation_z(-a),
            ),
        );
    }
    // Ten past ten.
    for (len, w, a, dz) in [
        (0.075, 0.009, -PI / 3.0, 0.0),
        (0.115, 0.006, TAU / 6.0, 0.002),
    ] {
        let mid = Vec3::new(
            c.x + a.sin() * len / 2.0,
            c.y + a.cos() * len / 2.0,
            zf + 0.002 + dz,
        );
        g.add(
            "ClockHand",
            Mat::Frame,
            turn(
                bx(mid.to_array(), [w, len, 0.002]),
                mid,
                Quat::from_rotation_z(-a),
            ),
        );
    }
    g.add(
        "ClockHub",
        Mat::Red,
        cyl([c.x, c.y, zf + 0.007], 0.007, 0.002),
    );
    g
}

// ------------------------------------------------------------ broom + pan

fn broom() -> Group {
    let mut g = Group::new("Broom");
    // Local frame: origin on the floor, +Y along the handle; the top leans on the wall.
    let lean = 0.17;
    let place =
        Transform::from_xyz(3.45, 0.004, BACK_Z + 0.3).with_rotation(Quat::from_rotation_x(-lean));
    let put = |m: Mesh| m.transformed_by(place);
    g.add(
        "BroomBristles",
        Mat::Straw,
        put(bx([0.0, 0.06, 0.0], [0.26, 0.12, 0.045])),
    );
    g.add(
        "BroomHead",
        Mat::Plank,
        put(bx([0.0, 0.14, 0.0], [0.26, 0.035, 0.05])),
    );
    g.add(
        "BroomHandle",
        Mat::Plank,
        put(cyl([0.0, 0.88, 0.0], 0.012, 1.4)),
    );
    // The dustpan stands beside it, tilted back against the wall.
    let tilt = Quat::from_rotation_x(-(FRAC_PI_2 + 0.35));
    let pan = Transform::from_xyz(3.68, 0.115, BACK_Z + 0.062).with_rotation(tilt);
    g.add(
        "PanPlate",
        Mat::Frame,
        bx([0.0, 0.0, 0.0], [0.16, 0.006, 0.22]).transformed_by(pan),
    );
    for sx in [-1.0, 1.0] {
        g.add(
            "PanRim",
            Mat::Frame,
            bx([sx * 0.078, -0.016, 0.0], [0.006, 0.03, 0.22]).transformed_by(pan),
        );
    }
    g.add(
        "PanLip",
        Mat::Frame,
        bx([0.0, -0.016, -0.108], [0.16, 0.03, 0.006]).transformed_by(pan),
    );
    g
}

// ------------------------------------------------------------ floor details

/// Where the floor drain is.
pub const DRAIN_AT: Vec2 = Vec2::new(1.95, -0.75);
const DRAIN_R: f32 = 0.16;
/// Hazard tape thickness above the floor (a decal; the floor is a plane at y 0).
const DECAL_Y: f32 = 0.004;
pub const TAPE_W: f32 = 0.07;

fn floor_drain() -> Group {
    let mut g = Group::new("FloorDrain");
    g.flat = true;
    let c = Vec3::new(DRAIN_AT.x, 0.0, DRAIN_AT.y);
    let ring = lathe(
        &[
            Vec2::new(DRAIN_R - 0.03, 0.0),
            Vec2::new(DRAIN_R, 0.0),
            Vec2::new(DRAIN_R, 0.012),
            Vec2::new(DRAIN_R - 0.03, 0.012),
        ],
        32,
    );
    g.add("DrainRing", Mat::Galv, ring.translated_by(c));
    g.add(
        "DrainWell",
        Mat::Drain,
        cyl([c.x, 0.003, c.z], DRAIN_R - 0.028, 0.006),
    );
    let inner = DRAIN_R - 0.03;
    for i in -4..=4 {
        let d = i as f32 * 0.027;
        let half = (inner * inner - d * d).sqrt();
        g.add(
            "DrainBar",
            Mat::Galv,
            bx([c.x, 0.007, c.z + d], [half * 2.0, 0.008, 0.012]),
        );
    }
    g
}

/// The hazard tape lines around the roaster's working area: (x0, z0, x1, z1) of each
/// strip's centreline, axis-aligned. The left side stays open at the bean and bag.
pub fn tape_lines() -> Vec<(f32, f32, f32, f32)> {
    let (x0, x1, z0, z1) = (-0.78, 1.55, -1.05, 1.95);
    vec![
        (x0, z0, x1, z0),
        (x1, z0, x1, z1),
        (x0, z1, x1, z1),
        (x0, z0, x0, 0.45),
        (x0, 1.65, x0, z1),
    ]
}

fn tape() -> Group {
    let mut g = Group::new("HazardTape");
    g.flat = true;
    let h = TAPE_W / 2.0;
    for (xa, za, xb, zb) in tape_lines() {
        let (xa, xb) = (xa.min(xb) - h, xa.max(xb) + h);
        let (za, zb) = (za.min(zb) - h, za.max(zb) + h);
        let uv = |x: f32, z: f32| Vec2::new(x, z) / TAPE_W;
        let mut q = Quads::default();
        q.quad(
            [
                Vec3::new(xa, DECAL_Y, zb),
                Vec3::new(xb, DECAL_Y, zb),
                Vec3::new(xb, DECAL_Y, za),
                Vec3::new(xa, DECAL_Y, za),
            ],
            [uv(xa, zb), uv(xb, zb), uv(xb, za), uv(xa, za)],
            Vec3::Y,
            Vec3::X,
        );
        g.add("TapeStrip", Mat::Tape, q.into_mesh());
    }
    g
}

/// Oil stains: (x, z, radius).
pub const STAINS: [(f32, f32, f32); 3] =
    [(0.55, -1.0, 0.22), (1.62, -0.4, 0.12), (2.7, -1.25, 0.16)];

/// An irregular blob on the floor, opaque in the middle and fading at the edge
/// (vertex alpha).
fn blob(x: f32, z: f32, r: f32, seed: i32) -> Mesh {
    let n = 28;
    let mut pos = vec![[x, DECAL_Y - 0.001, z]];
    let mut col = vec![[1.0, 1.0, 1.0, 1.0]];
    for k in 0..n {
        let a = TAU * k as f32 / n as f32;
        let rr = r * (0.7 + 0.55 * hash(k, seed, 321) * hash(k / 3, seed, 322).max(0.3));
        pos.push([x + rr * a.cos(), DECAL_Y - 0.001, z - rr * a.sin()]);
        col.push([1.0, 1.0, 1.0, 0.0]);
    }
    let mut idx = Vec::new();
    for k in 0..n as u32 {
        idx.extend([0, 1 + k, 1 + (k + 1) % n as u32]);
    }
    let len = pos.len();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; len])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; len])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
    .with_inserted_indices(Indices::U32(idx))
}

fn stains() -> Group {
    let mut g = Group::new("Stains");
    g.flat = true;
    for (i, &(x, z, r)) in STAINS.iter().enumerate() {
        g.add("Stain", Mat::Stain, blob(x, z, r, i as i32));
    }
    g
}

/// Every prop, in world space.
pub fn layout() -> Vec<Group> {
    vec![
        bench(),
        shelf(),
        roast_log(),
        extinguisher(),
        electrical(),
        clock(),
        broom(),
        floor_drain(),
        tape(),
        stains(),
    ]
}

/// Merges all mesh pieces by (material, shadow) into one mesh each; the bags stay
/// separate (they share the pouch mesh and are placed by transform).
pub fn merge_by_material(groups: Vec<Group>) -> (Vec<(Mat, bool, Mesh)>, Vec<Piece>) {
    let mut sets: Vec<(Mat, bool, Vec<Mesh>)> = Vec::new();
    let mut bags = Vec::new();
    for g in groups {
        for p in g.pieces {
            match p.shape {
                Shape::Bag => bags.push(p),
                Shape::Mesh(m) => match sets.iter_mut().find(|s| s.0 == p.mat && s.1 == p.shadow) {
                    Some(s) => s.2.push(m),
                    None => sets.push((p.mat, p.shadow, vec![m])),
                },
            }
        }
    }
    (
        sets.into_iter()
            .map(|(mat, shadow, ms)| (mat, shadow, merged(ms)))
            .collect(),
        bags,
    )
}

#[cfg(test)]
mod tests {
    use super::super::props;
    use super::*;
    use crate::roaster::mesh::test_util::positions;

    type Aabb = (Vec3, Vec3);

    fn bag_bounds() -> Aabb {
        let m = crate::bag::coffee_bag_mesh(24, 12);
        positions(&m)
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)))
    }

    fn piece_bounds(p: &Piece) -> Aabb {
        match &p.shape {
            Shape::Mesh(m) => positions(m)
                .iter()
                .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p))),
            Shape::Bag => {
                let (lo, hi) = bag_bounds();
                let mut out = (Vec3::MAX, Vec3::MIN);
                for i in 0..8 {
                    let c = Vec3::new(
                        if i & 1 == 0 { lo.x } else { hi.x },
                        if i & 2 == 0 { lo.y } else { hi.y },
                        if i & 4 == 0 { lo.z } else { hi.z },
                    );
                    let w = p.at.transform_point(c);
                    out = (out.0.min(w), out.1.max(w));
                }
                out
            }
        }
    }

    fn overlap(a: Aabb, b: Aabb, eps: f32) -> bool {
        a.0.cmplt(b.1 - eps).all() && a.1.cmpgt(b.0 + eps).all()
    }

    fn all_pieces(groups: &[Group]) -> Vec<(&Group, &Piece, Aabb)> {
        groups
            .iter()
            .flat_map(|g| g.pieces.iter().map(move |p| (g, p, piece_bounds(p))))
            .collect()
    }

    #[test]
    fn every_piece_is_a_valid_mesh_and_merges() {
        let groups = layout();
        for g in &groups {
            assert!(!g.pieces.is_empty(), "{} is empty", g.name);
            for p in &g.pieces {
                if let Shape::Mesh(m) = &p.shape {
                    crate::roaster::mesh::test_util::assert_valid(m);
                }
            }
        }
        let (meshes, bags) = merge_by_material(layout());
        assert_eq!(bags.len(), 3);
        assert!(meshes.len() <= 40, "{} merged meshes", meshes.len());
        // Every material is used by something.
        for m in Mat::ALL {
            let used = meshes.iter().any(|x| x.0 == m) || bags.iter().any(|b| b.mat == m);
            assert!(used, "{m:?} unused");
        }
    }

    #[test]
    fn mat_all_is_every_variant_in_order() {
        for (i, m) in Mat::ALL.iter().enumerate() {
            assert_eq!(*m as usize, i);
        }
    }

    #[test]
    fn props_are_as_briefed() {
        let groups = layout();
        let g = |n: &str| groups.iter().find(|g| g.name == n).unwrap();
        let count = |g: &Group, name: &str| g.pieces.iter().filter(|p| p.name == name).count();
        let bench = g("Bench");
        assert_eq!(count(bench, "RetailBag"), 3);
        assert!(count(bench, "Cup") >= 4);
        assert!(count(bench, "ScaleTray") == 1 && count(bench, "Scoop") == 1);
        assert_eq!(count(bench, "Leg"), 4);
        assert!(count(bench, "UnderShelf") == 1);
        let shelf = g("Shelf");
        assert_eq!(count(shelf, "JarBeans"), 5);
        let jar_mats: std::collections::HashSet<_> = shelf
            .pieces
            .iter()
            .filter(|p| p.name == "JarBeans")
            .map(|p| p.mat)
            .collect();
        assert_eq!(jar_mats.len(), 5, "jars show different roast colours");
        assert!(count(shelf, "Tin") >= 2 && count(shelf, "Box") >= 2);
        assert_eq!(count(g("Extinguisher"), "SignPlate"), 1);
        assert!(g("FloorDrain").flat && g("HazardTape").flat);
        assert!(tape_lines().len() >= 4);
    }

    #[test]
    fn everything_is_inside_the_room_and_on_the_floor_or_a_wall() {
        for (g, p, (lo, hi)) in all_pieces(&layout()) {
            let tag = format!("{}/{}: {lo} {hi}", g.name, p.name);
            assert!(lo.x >= LEFT_X && hi.x <= RIGHT_X, "{tag}");
            // Wall props touch the back wall's face, but never go into it.
            assert!(lo.z >= BACK_Z - 1e-3 && hi.z <= FRONT_Z, "{tag}");
            assert!(lo.y >= -1e-3, "{tag} below the floor");
            assert!(
                hi.y <= BEAM_Y - BEAM_H / 2.0 - 0.05,
                "{tag} reaches the beams"
            );
        }
    }

    #[test]
    fn nothing_crowds_the_machine_or_the_operator() {
        let (mlo, mhi) = machine_bounds();
        // Bean and bag, and the operator's place in front of the console.
        let hero = (Vec3::new(-1.5, 0.0, 0.6), Vec3::new(-0.6, 0.5, 1.5));
        let operator = (Vec3::new(-1.0, 0.0, 1.2), Vec3::new(1.5, 2.0, 3.4));
        for (g, p, b) in all_pieces(&layout()) {
            let tag = format!("{}/{}", g.name, p.name);
            assert!(!overlap(b, (mlo, mhi), 0.0), "{tag} overlaps the machine");
            assert!(!overlap(b, hero, 0.0), "{tag} overlaps the bean or bag");
            if g.flat {
                continue;
            }
            let gap_x = (mlo.x - b.1.x).max(b.0.x - mhi.x);
            let gap_z = (mlo.z - b.1.z).max(b.0.z - mhi.z);
            assert!(gap_x.max(gap_z) >= 0.4, "{tag} crowds the machine");
            assert!(!overlap(b, operator, 0.0), "{tag} is in the operator's way");
        }
    }

    #[test]
    fn clear_of_pallets_sacks_window_duct_and_lamps() {
        let layout = layout();
        let bays = pallet_bays();
        let sacks = props::layout().sacks;
        let sills = (
            Vec3::new(LEFT_X, WINDOW_Y.0 - 0.1, WINDOW_Z.0 - 0.2),
            Vec3::new(LEFT_X + 0.5, WINDOW_Y.1 + 0.1, WINDOW_Z.1 + 0.2),
        );
        let duct: Vec<Aabb> = duct_corners()
            .windows(2)
            .map(|w| {
                (
                    w[0].min(w[1]) - Vec3::splat(DUCT_RADIUS + 0.05),
                    w[0].max(w[1]) + Vec3::splat(DUCT_RADIUS + 0.05),
                )
            })
            .collect();
        for (g, p, b) in all_pieces(&layout) {
            let tag = format!("{}/{}", g.name, p.name);
            for (i, (lo, hi)) in bays.iter().enumerate() {
                let bay = (Vec3::new(lo.x, -1.0, lo.y), Vec3::new(hi.x, 1.2, hi.y));
                assert!(!overlap(b, bay, 0.0), "{tag} is in pallet bay {i}");
            }
            for (i, s) in sacks.iter().enumerate() {
                assert!(
                    !overlap(b, props::world_bounds(&s.transform), 0.0),
                    "{tag} touches sack {i}"
                );
            }
            assert!(!overlap(b, sills, 0.0), "{tag} blocks the window");
            for d in &duct {
                assert!(!overlap(b, *d, 0.0), "{tag} touches the duct");
            }
            for l in lamps() {
                let lamp = (
                    l.bulb - Vec3::new(0.3, 0.4, 0.3),
                    l.bulb + Vec3::new(0.3, 0.6, 0.3),
                );
                assert!(!overlap(b, lamp, 0.0), "{tag} touches a lamp");
            }
        }
    }

    #[test]
    fn props_do_not_overlap_each_other() {
        let layout = layout();
        let all = all_pieces(&layout);
        for (i, (ga, pa, a)) in all.iter().enumerate() {
            for (gb, pb, b) in &all[i + 1..] {
                if ga.name != gb.name {
                    assert!(
                        !overlap(*a, *b, 0.002),
                        "{}/{} overlaps {}/{}: {a:?} {b:?}",
                        ga.name,
                        pa.name,
                        gb.name,
                        pb.name
                    );
                }
            }
        }
    }

    #[test]
    fn bench_items_rest_on_the_top_and_jars_on_the_plank() {
        let layout = layout();
        let bench = layout.iter().find(|g| g.name == "Bench").unwrap();
        let on_top = ["ScaleBase", "Scoop", "CupSpoon", "RetailBag", "CuppingTray"];
        for p in bench.pieces.iter().filter(|p| on_top.contains(&p.name)) {
            let (lo, _) = piece_bounds(p);
            assert!(
                (lo.y - BENCH_TOP).abs() < 0.006,
                "{} floats or sinks: {}",
                p.name,
                lo.y
            );
        }
        let (x0, x1) = BENCH_X;
        for p in &bench.pieces {
            let (lo, hi) = piece_bounds(p);
            assert!(
                lo.x >= x0 - 1e-3 && hi.x <= x1 + 1e-3,
                "{} off the bench",
                p.name
            );
        }
        let shelf = layout.iter().find(|g| g.name == "Shelf").unwrap();
        for p in shelf
            .pieces
            .iter()
            .filter(|p| ["JarGlass", "Tin", "Box"].contains(&p.name))
        {
            let (lo, hi) = piece_bounds(p);
            // Boxes may be stacked; everything else stands on the plank.
            assert!(lo.y >= SHELF_Y - 0.006, "{} sinks into the plank", p.name);
            assert!(
                p.name == "Box" || lo.y < SHELF_Y + 0.006,
                "{} floats above the plank",
                p.name
            );
            assert!(
                lo.x >= SHELF_X.0 && hi.x <= SHELF_X.1,
                "{} off the plank",
                p.name
            );
        }
    }

    #[test]
    fn extinguisher_hangs_at_working_height_with_the_sign_above() {
        let layout = layout();
        let g = layout.iter().find(|g| g.name == "Extinguisher").unwrap();
        let by = |n: &str| piece_bounds(g.pieces.iter().find(|p| p.name == n).unwrap());
        let body = by("ExtBody");
        assert!(body.0.y > 0.8 && body.1.y < 1.5);
        assert!(by("SignPlate").0.y > body.1.y + 0.1);
        // Red body radius about 7 cm, touching only the straps (not the wall).
        assert!(body.0.z > BACK_Z + 0.005);
    }
}
