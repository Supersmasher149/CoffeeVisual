//! What the Bench station adds to the packing bench while the game is played: an
//! indicator head on the scale with a seven-segment readout, the stack of filled
//! retail bags and an invisible pad over the scale to click on.
//!
//! All of it shows [`BenchDesk`] and [`GameState`]; there are no rules here and no
//! input (`ui/bench.rs` reads the pointer over [`ScalePad`]). Everything hangs under
//! the [`SceneryRoot`], so with the scenery off there is no bench and nothing of
//! this, and in the demo nothing is spawned at all.

use super::extras::BENCH_TOP;
use super::geom::{cuboid, merged};
use super::{RetailBag, SceneryRoot};
use crate::game::GameState;
use crate::game::bench::{BenchDesk, STACK_MAX};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

// ------------------------------------------------------------------ layout

/// Centre of the scale (`extras.rs`).
const SCALE_X: f32 = 1.75;
/// The indicator head behind the scale, tilted to face the Bench camera.
const HEAD_AT: Vec3 = Vec3::new(SCALE_X, 1.118, -1.975);
const HEAD_SIZE: Vec3 = Vec3::new(0.27, 0.1, 0.022);
const HEAD_YAW: f32 = 0.33;
const HEAD_PITCH: f32 = -0.42;

/// The invisible box over the scale that takes clicks: centre and size.
pub const PAD_AT: Vec3 = Vec3::new(SCALE_X, BENCH_TOP + 0.135, -1.875);
pub const PAD_SIZE: Vec3 = Vec3::new(0.3, 0.27, 0.27);

/// The indicator head's world transform.
pub fn head() -> Transform {
    Transform::from_translation(HEAD_AT).with_rotation(Quat::from_euler(
        EulerRot::YXZ,
        HEAD_YAW,
        HEAD_PITCH,
        0.0,
    ))
}

/// Filled bags: columns across and rows deep, in front of the display bags, between
/// the scoop and the cupping tray.
const STACK_X: [f32; 3] = [2.315, 2.465, 2.615];
const STACK_Z: [f32; 4] = [-1.935, -1.84, -1.745, -1.65];
/// Size of a filled bag relative to the shared pouch mesh (as the display bags).
const BAG_SCALE: f32 = 0.075;
/// Half height of the pouch mesh.
const BAG_HALF_H: f32 = 1.3;

/// Where filled bag `i` (0 first) stands: back row first, so the stack grows
/// towards the front.
pub fn stack_slot(i: u32) -> Transform {
    let (col, row) = ((i % 3) as usize, (i / 3).min(3) as usize);
    // A little turn each, never the same for neighbours.
    let yaw = [0.07, -0.05, 0.02, -0.08, 0.04][(i % 5) as usize];
    Transform::from_xyz(
        STACK_X[col],
        BENCH_TOP + BAG_HALF_H * BAG_SCALE,
        STACK_Z[row],
    )
    .with_rotation(Quat::from_rotation_y(yaw))
    .with_scale(Vec3::splat(BAG_SCALE))
}

// ---------------------------------------------------------- seven segments

/// Segments a..g (bits 0..6) of a digit: top, upper right, lower right, bottom,
/// lower left, upper left, middle.
pub fn segments(digit: u8) -> u8 {
    const MASKS: [u8; 10] = [
        0b011_1111, 0b000_0110, 0b101_1011, 0b100_1111, 0b110_0110, 0b110_1101, 0b111_1101,
        0b000_0111, 0b111_1111, 0b110_1111,
    ];
    MASKS[(digit % 10) as usize]
}

/// The four digits of `kg` as "tens ones . tenths hundredths"; a leading zero is
/// blank.
pub fn digits(kg: f32) -> [Option<u8>; 4] {
    let centi = if kg.is_finite() {
        (kg * 100.0).round().clamp(0.0, 9999.0) as u32
    } else {
        0
    };
    let d = |p: u32| (centi / p % 10) as u8;
    [
        (centi >= 1000).then(|| d(1000)),
        Some(d(100)),
        Some(d(10)),
        Some(d(1)),
    ]
}

/// Centres of the digits across the screen.
const DIGIT_X: [f32; 4] = [-0.103, -0.063, -0.017, 0.023];
const DIGIT_W: f32 = 0.028;
const DIGIT_H: f32 = 0.058;
const STROKE: f32 = 0.0062;
/// Depth of the lit parts in front of the head's centre.
const LIT_Z: f32 = HEAD_SIZE.z / 2.0 + 0.0022;

/// Centre and size of segment `s` of a digit centred on the origin.
fn segment_box(s: u8) -> (Vec2, Vec2) {
    let (w, h, t) = (DIGIT_W, DIGIT_H, STROKE);
    let across = Vec2::new(w - t, t);
    let up = Vec2::new(t, h / 2.0 - t);
    let (x, y) = ((w - t) / 2.0, (h - t) / 2.0);
    match s {
        0 => (Vec2::new(0.0, y), across),
        1 => (Vec2::new(x, y / 2.0), up),
        2 => (Vec2::new(x, -y / 2.0), up),
        3 => (Vec2::new(0.0, -y), across),
        4 => (Vec2::new(-x, -y / 2.0), up),
        5 => (Vec2::new(-x, y / 2.0), up),
        _ => (Vec2::ZERO, across),
    }
}

fn flat(at: Vec2, size: Vec2, z: f32) -> Mesh {
    cuboid(at.extend(z), size.extend(0.001))
}

/// The decimal point and "kg", always lit, in head space.
fn unit_mesh() -> Mesh {
    const CELL: f32 = 0.0062;
    // 3 x 7 pixels, top row first; the last two rows hang below the line.
    const K: [u8; 7] = [0b100, 0b100, 0b101, 0b110, 0b101, 0b000, 0b000];
    const G: [u8; 7] = [0b000, 0b000, 0b111, 0b101, 0b111, 0b001, 0b111];
    let base = -DIGIT_H / 2.0;
    let mut parts = vec![flat(
        Vec2::new(-0.04, base + STROKE / 2.0),
        Vec2::splat(STROKE * 1.15),
        LIT_Z,
    )];
    for (x0, glyph) in [(0.056, K), (0.083, G)] {
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) != 0 {
                    let at = Vec2::new(x0 + col as f32 * CELL, base + (4.5 - row as f32) * CELL);
                    parts.push(flat(at, Vec2::splat(CELL * 0.95), LIT_Z));
                }
            }
        }
    }
    merged(parts)
}

// ------------------------------------------------------------------- scene

/// Root of the Bench station's props.
#[derive(Component)]
pub struct BenchProps;

/// One segment of one digit.
#[derive(Component)]
struct Segment {
    digit: usize,
    segment: u8,
}

/// Filled bag number `.0`.
#[derive(Component)]
pub struct StackBag(pub u32);

/// The invisible pad over the scale; `ui/bench.rs` clicks and lights it.
#[derive(Component)]
pub struct ScalePad;

/// The pad's material, so the pointer can tint it.
#[derive(Component)]
pub struct PadMaterial(pub Handle<StandardMaterial>);

pub(super) struct BenchScenePlugin;

impl Plugin for BenchScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (spawn, show).chain().after(super::sync_room));
    }
}

fn spawn(
    mut commands: Commands,
    game: Option<Res<GameState>>,
    bag: Option<Res<RetailBag>>,
    room: Query<Entity, With<SceneryRoot>>,
    mine: Query<Entity, With<BenchProps>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let playing = game.is_some_and(|g| g.playing());
    if !playing {
        for e in &mine {
            commands.entity(e).despawn();
        }
        return;
    }
    let (Ok(room), Some(bag), true) = (room.single(), bag, mine.is_empty()) else {
        return;
    };
    let casing = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.8, 0.74),
        perceptual_roughness: 0.4,
        ..default()
    });
    let screen = materials.add(StandardMaterial {
        base_color: Color::srgb(0.008, 0.016, 0.012),
        perceptual_roughness: 0.3,
        reflectance: 0.15,
        ..default()
    });
    let lit = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::new(0.35, 2.6, 0.8, 1.0),
        ..default()
    });
    let pad = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.7, 0.24, 0.0),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let root = commands
        .spawn((
            Name::new("BenchStation"),
            BenchProps,
            Transform::default(),
            Visibility::default(),
            ChildOf(room),
        ))
        .id();
    // The post stands on the bench behind the scale.
    let post_top = HEAD_AT.y - 0.03;
    commands.spawn((
        Name::new("ScalePost"),
        Mesh3d(meshes.add(cuboid(
            Vec3::new(HEAD_AT.x, (BENCH_TOP + post_top) / 2.0, HEAD_AT.z - 0.016),
            Vec3::new(0.026, post_top - BENCH_TOP, 0.016),
        ))),
        MeshMaterial3d(casing.clone()),
        NotShadowCaster,
        ChildOf(root),
    ));
    let head_id = commands
        .spawn((
            Name::new("ScaleHead"),
            Mesh3d(meshes.add(cuboid(Vec3::ZERO, HEAD_SIZE))),
            MeshMaterial3d(casing),
            head(),
            NotShadowCaster,
            ChildOf(root),
        ))
        .id();
    let face = meshes.add(cuboid(
        Vec3::new(0.0, 0.0, HEAD_SIZE.z / 2.0),
        Vec3::new(HEAD_SIZE.x - 0.02, HEAD_SIZE.y - 0.018, 0.002),
    ));
    for (name, mesh, material) in [
        ("ScaleScreen", face, screen),
        ("ScaleUnit", meshes.add(unit_mesh()), lit.clone()),
    ] {
        commands.spawn((
            Name::new(name),
            Mesh3d(mesh),
            MeshMaterial3d(material),
            NotShadowCaster,
            ChildOf(head_id),
        ));
    }
    // All digits share the seven segment meshes.
    let shapes: Vec<(Vec2, Handle<Mesh>)> = (0..7)
        .map(|s| {
            let (at, size) = segment_box(s);
            (at, meshes.add(flat(Vec2::ZERO, size, 0.0)))
        })
        .collect();
    for (digit, x) in DIGIT_X.into_iter().enumerate() {
        for (segment, (at, mesh)) in shapes.iter().enumerate() {
            commands.spawn((
                Segment {
                    digit,
                    segment: segment as u8,
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(lit.clone()),
                Transform::from_xyz(x + at.x, at.y, LIT_Z),
                Visibility::Hidden,
                NotShadowCaster,
                ChildOf(head_id),
            ));
        }
    }
    // The filled bags: the display bags' mesh and kraft material, so they batch.
    for i in 0..STACK_MAX {
        commands.spawn((
            Name::new("FilledBag"),
            StackBag(i),
            Mesh3d(bag.mesh.clone()),
            MeshMaterial3d(bag.material.clone()),
            stack_slot(i),
            Visibility::Hidden,
            NotShadowCaster,
            ChildOf(root),
        ));
    }
    commands.spawn((
        Name::new("ScalePad"),
        ScalePad,
        PadMaterial(pad.clone()),
        Mesh3d(meshes.add(Cuboid::from_size(PAD_SIZE))),
        MeshMaterial3d(pad),
        Transform::from_translation(PAD_AT),
        NotShadowCaster,
        ChildOf(root),
    ));
}

fn set_shown(v: &mut Mut<Visibility>, shown: bool) {
    let want = if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if **v != want {
        **v = want;
    }
}

/// Lights the digits and stands the filled bags up.
fn show(
    game: Option<Res<GameState>>,
    desk: Option<Res<BenchDesk>>,
    mut digits_q: Query<(&Segment, &mut Visibility), Without<StackBag>>,
    mut bags: Query<(&StackBag, &mut Visibility), Without<Segment>>,
) {
    let (Some(game), Some(desk)) = (game, desk) else {
        return;
    };
    let shown = digits(desk.reading(&game).unwrap_or(0.0));
    for (s, mut v) in &mut digits_q {
        let on = shown[s.digit].is_some_and(|d| segments(d) & (1 << s.segment) != 0);
        set_shown(&mut v, on);
    }
    let count = desk.stacked(&game);
    for (bag, mut v) in &mut bags {
        set_shown(&mut v, bag.0 < count);
    }
}

#[cfg(test)]
mod tests {
    use super::super::extras::{self, BENCH_X, BENCH_Z, Shape};
    use super::*;
    use crate::roaster::mesh::test_util::positions;

    type Aabb = (Vec3, Vec3);

    fn bounds(mesh: &Mesh, at: Transform) -> Aabb {
        positions(mesh)
            .iter()
            .map(|p| at.transform_point(*p))
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
    }

    fn overlap(a: Aabb, b: Aabb) -> bool {
        a.0.cmplt(b.1 - 0.001).all() && a.1.cmpgt(b.0 + 0.001).all()
    }

    fn stack() -> Vec<Aabb> {
        let mesh = crate::bag::coffee_bag_mesh(40, 28);
        (0..STACK_MAX)
            .map(|i| bounds(&mesh, stack_slot(i)))
            .collect()
    }

    /// Every static prop of the room as a box.
    fn props() -> Vec<(&'static str, Aabb)> {
        let mesh = crate::bag::coffee_bag_mesh(40, 28);
        extras::layout()
            .iter()
            .flat_map(|g| g.pieces.iter())
            .map(|p| {
                let b = match &p.shape {
                    Shape::Mesh(m) => bounds(m, Transform::IDENTITY),
                    Shape::Bag => bounds(&mesh, p.at),
                };
                (p.name, b)
            })
            .collect()
    }

    #[test]
    fn the_filled_bags_stand_on_the_bench_top_without_touching() {
        let stack = stack();
        assert_eq!(stack.len(), STACK_MAX as usize);
        for (i, b) in stack.iter().enumerate() {
            assert!(
                (b.0.y - BENCH_TOP).abs() < 0.004,
                "bag {i} floats: {}",
                b.0.y
            );
            assert!(b.0.x >= BENCH_X.0 && b.1.x <= BENCH_X.1, "bag {i}: {b:?}");
            assert!(b.0.z >= BENCH_Z.0 && b.1.z <= BENCH_Z.1, "bag {i}: {b:?}");
            for (j, o) in stack.iter().enumerate().skip(i + 1) {
                assert!(!overlap(*b, *o), "bags {i} and {j} overlap");
            }
            for (name, o) in props() {
                // The top itself is what they stand on.
                assert!(name == "BenchTop" || !overlap(*b, o), "bag {i} in {name}");
            }
        }
    }

    #[test]
    fn the_stack_clears_the_scale_and_the_cupping_tray() {
        let named = |n: &str| {
            props()
                .into_iter()
                .filter(|(name, _)| name.starts_with(n))
                .collect::<Vec<_>>()
        };
        let scale = named("Scale");
        let cupping: Vec<_> = named("Cup");
        assert!(scale.len() >= 4 && cupping.len() > 12);
        let right = stack().iter().map(|b| b.1.x).fold(f32::MIN, f32::max);
        let left = stack().iter().map(|b| b.0.x).fold(f32::MAX, f32::min);
        for (name, b) in scale {
            assert!(b.1.x + 0.1 < left, "{name} is close to the stack");
        }
        for (name, b) in cupping {
            assert!(right + 0.04 < b.0.x, "{name} is close to the stack");
        }
    }

    #[test]
    fn the_indicator_clears_the_scale_and_the_pad_covers_it() {
        let head_box = bounds(&cuboid(Vec3::ZERO, HEAD_SIZE), head());
        for (name, b) in props() {
            assert!(!overlap(head_box, b), "the head cuts into {name}");
        }
        let pad = (PAD_AT - PAD_SIZE / 2.0, PAD_AT + PAD_SIZE / 2.0);
        // The head is inside the pad but for its back edge, so it clicks too.
        assert!(head_box.1.cmple(pad.1).all() && head_box.0.x >= pad.0.x);
        for (name, b) in props() {
            if name.starts_with("Scale") {
                assert!(
                    pad.0.cmple(b.0 + 0.001).all() && pad.1.cmpge(b.1).all(),
                    "{name}"
                );
            } else if name != "BenchTop" && name != "BenchSplash" {
                assert!(!overlap(pad, b), "the pad covers {name}");
            }
        }
        for b in stack() {
            assert!(!overlap(pad, b));
        }
    }

    #[test]
    fn seven_segments_spell_the_weight() {
        assert_eq!(digits(0.0), [None, Some(0), Some(0), Some(0)]);
        assert_eq!(digits(10.19), [Some(1), Some(0), Some(1), Some(9)]);
        assert_eq!(digits(9.996), [Some(1), Some(0), Some(0), Some(0)]);
        assert_eq!(digits(f32::NAN), digits(0.0));
        assert_eq!(digits(1e9), [Some(9); 4]);
        assert_eq!(segments(8).count_ones(), 7);
        assert_eq!(segments(1).count_ones(), 2);
        let all: std::collections::HashSet<u8> = (0..10).map(segments).collect();
        assert_eq!(all.len(), 10);
        crate::roaster::mesh::test_util::assert_valid(&unit_mesh());
    }
}
