//! The roastery room around the machine: two exposed-brick walls in a corner (a
//! cutaway diorama, drawn from the inside only), steel ceiling beams, the cyclone's
//! galvanised exhaust duct, pendant lamps, a cool window light, and jute coffee sacks
//! stacked on wooden pallets (`props.rs`, `pallet.rs`, `sack.rs`, `textures.rs`). All
//! of it is procedural and static.
//!
//! `room.rs` holds the layout as plain data (unit-tested), `geom.rs` the mesh
//! helpers, this file turns them into entities. Everything hangs under one
//! [`SceneryRoot`], so switching the scenery off is a despawn. `COFFEEVISUAL_SCENERY=0`
//! starts without it, and the settings pop-up sends a [`SceneryRequest`].
//!
//! The brick textures are in `roaster/textures.rs` and are only built when the room
//! is first switched on.

pub(crate) mod bench_station;
pub(crate) mod extras;
mod geom;
mod pallet;
pub(crate) mod places;
pub(crate) mod props;
pub(crate) mod room;
mod sack;
mod textures;

use crate::roaster::textures::{
    BRICK_TILE_H, BRICK_TILE_W, brick_maps, brushed_metal_roughness, kraft_paper,
};
use bevy::light::{DirectionalLight, GeneratedEnvironmentMapLight, NotShadowCaster};
use bevy::math::Affine2;
use bevy::prelude::*;
use geom::{Quads, cuboid, merged};
use room::*;

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Scenery(parse_env(
            std::env::var("COFFEEVISUAL_SCENERY").ok().as_deref(),
        )))
        .add_message::<SceneryRequest>()
        .add_plugins((bench_station::BenchScenePlugin, places::PlacesPlugin))
        .add_systems(
            Update,
            (
                handle_requests,
                (sync_room, rebalance_lighting).run_if(resource_changed::<Scenery>),
            )
                .chain(),
        );
    }
}

/// Whether the room is shown.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenery(pub bool);

/// A request from the settings pop-up: show or hide the room.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneryRequest(pub bool);

/// `COFFEEVISUAL_SCENERY`: on unless it is `0`, `off` or `false`.
pub fn parse_env(raw: Option<&str>) -> bool {
    !matches!(
        raw.map(str::trim),
        Some("0") | Some("off") | Some("false") | Some("no")
    )
}

/// Applies a request; true if the state changed.
pub fn apply(scenery: &mut Scenery, req: SceneryRequest) -> bool {
    let changed = scenery.0 != req.0;
    scenery.0 = req.0;
    changed
}

fn handle_requests(mut requests: MessageReader<SceneryRequest>, mut scenery: ResMut<Scenery>) {
    for req in requests.read() {
        if scenery.0 != req.0 {
            apply(&mut scenery, *req);
        }
    }
}

/// How much of the studio rig stays when the room is on: the pendants and the
/// window now carry part of the light, and the brick bounces some back.
const ROOM_KEY: f32 = 0.6;
const ROOM_FILL: f32 = 0.6;
const ROOM_REAR: f32 = 0.7;
const ROOM_ENV: f32 = 0.7;

/// The studio's directional-light illuminances by name, and the environment intensity.
type StudioLevels = (Vec<(String, f32)>, f32);

/// Scales the studio lights and the environment map down while the room is on and
/// restores them when it is off. The first run records the studio values.
fn rebalance_lighting(
    scenery: Res<Scenery>,
    mut lights: Query<(&Name, &mut DirectionalLight)>,
    mut envs: Query<&mut GeneratedEnvironmentMapLight>,
    mut base: Local<Option<StudioLevels>>,
) {
    let (studio, env) = base.get_or_insert_with(|| {
        (
            lights
                .iter()
                .map(|(n, l)| (n.to_string(), l.illuminance))
                .collect(),
            envs.iter().next().map_or(0.0, |e| e.intensity),
        )
    });
    for (name, mut light) in &mut lights {
        let Some((_, base)) = studio.iter().find(|(n, _)| n == name.as_str()) else {
            continue;
        };
        let k = match (scenery.0, name.as_str()) {
            (false, _) => 1.0,
            (true, "KeyLight") => ROOM_KEY,
            (true, "FillLight") => ROOM_FILL,
            (true, _) => ROOM_REAR,
        };
        light.illuminance = base * k;
    }
    for mut e in &mut envs {
        e.intensity = *env * if scenery.0 { ROOM_ENV } else { 1.0 };
    }
}

/// A jute sack, by the origin stencilled on it (the Buy station picks by it).
#[derive(Component, Clone, Copy, Debug)]
pub struct SackPrint(pub &'static str);

/// Parent of every room entity.
#[derive(Component)]
pub struct SceneryRoot;

/// The display bags' shared mesh and kraft material, for the Bench station's filled
/// bags (so they batch with them).
#[derive(Resource)]
struct RetailBag {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

/// Materials, built the first time the room is shown.
#[derive(Resource, Clone)]
struct RoomAssets {
    brick: Handle<StandardMaterial>,
    concrete: Handle<StandardMaterial>,
    paint: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    galvanised: Handle<StandardMaterial>,
    clamp: Handle<StandardMaterial>,
    enamel: Handle<StandardMaterial>,
    bulb: Handle<StandardMaterial>,
    pane: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    /// One jute material per print variant.
    sacks: Vec<Handle<StandardMaterial>>,
    /// The finishing props' materials, indexed by `extras::Mat`.
    extra: Vec<Handle<StandardMaterial>>,
}

const WARM: Color = Color::srgb(1.0, 0.52, 0.2);
const COOL: Color = Color::srgb(0.72, 0.83, 1.0);
/// Luminous power of one pendant (lumens) and of the window light.
const PENDANT_LUMENS: f32 = 250_000.0;
const WINDOW_LUMENS: f32 = 90_000.0;

fn pbr(color: Color, rough: f32, metal: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        perceptual_roughness: rough,
        metallic: metal,
        ..default()
    }
}

fn build_assets(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RoomAssets {
    let maps = brick_maps(1024);
    let mut assets = RoomAssets {
        brick: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(images.add(maps.color)),
            normal_map_texture: Some(images.add(maps.normal)),
            metallic_roughness_texture: Some(images.add(maps.metal_rough)),
            perceptual_roughness: 1.0,
            metallic: 0.0,
            reflectance: 0.2,
            ..default()
        }),
        concrete: materials.add(pbr(Color::srgb(0.30, 0.29, 0.28), 0.95, 0.0)),
        paint: materials.add(pbr(Color::srgb(0.13, 0.14, 0.15), 0.75, 0.0)),
        steel: materials.add(pbr(Color::srgb(0.045, 0.047, 0.05), 0.55, 0.8)),
        galvanised: materials.add(pbr(Color::srgb(0.66, 0.68, 0.70), 0.38, 1.0)),
        clamp: materials.add(pbr(Color::srgb(0.78, 0.79, 0.80), 0.3, 1.0)),
        enamel: materials.add(pbr(Color::srgb(0.02, 0.02, 0.022), 0.5, 0.0)),
        bulb: materials.add(StandardMaterial {
            emissive: LinearRgba::new(14.0, 7.5, 2.8, 1.0),
            ..pbr(Color::BLACK, 0.5, 0.0)
        }),
        pane: materials.add(StandardMaterial {
            emissive: LinearRgba::new(0.8, 1.05, 1.5, 1.0),
            ..pbr(Color::BLACK, 0.5, 0.0)
        }),
        wood: materials.add(StandardMaterial {
            base_color_texture: Some(images.add(textures::pallet_wood(textures::WOOD_SIZE))),
            reflectance: 0.25,
            ..pbr(Color::WHITE, 0.82, 0.0)
        }),
        sacks: textures::PRINTS
            .iter()
            .enumerate()
            .map(|(i, print)| {
                let image = textures::burlap_sack(textures::SACK_SIZE, print, 100 + 17 * i as u32);
                materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(image)),
                    reflectance: 0.12,
                    ..pbr(Color::WHITE, 0.97, 0.0)
                })
            })
            .collect(),
        extra: Vec::new(),
    };
    assets.extra = extra_materials(&assets, materials, images);
    assets
}

/// Procedural stainless, kraft, tape and paper textures plus flat colours for the
/// props in `extras.rs`; the steel, galvanised and chrome ones reuse the room's.
fn extra_materials(
    a: &RoomAssets,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> Vec<Handle<StandardMaterial>> {
    use extras::Mat;
    let brushed = images.add(brushed_metal_roughness(256));
    let kraft = images.add(kraft_paper(256));
    let wood = materials
        .get(&a.wood)
        .and_then(|m| m.base_color_texture.clone());
    let tape = images.add(textures::hazard_tape(128));
    let log = images.add(textures::roast_log(256));
    let paper = |c: Color| StandardMaterial {
        base_color_texture: Some(kraft.clone()),
        uv_transform: Affine2::from_scale(Vec2::new(4.0, 3.0)),
        reflectance: 0.08,
        ..pbr(c, 0.95, 0.0)
    };
    let beans = |c: Color, rough: f32| StandardMaterial {
        reflectance: 0.3,
        ..pbr(c, rough, 0.0)
    };
    Mat::ALL
        .iter()
        .map(|m| {
            let mat = match m {
                Mat::Frame => return a.steel.clone(),
                Mat::Galv => return a.galvanised.clone(),
                Mat::Chrome => return a.clamp.clone(),
                Mat::Stainless => StandardMaterial {
                    metallic_roughness_texture: Some(brushed.clone()),
                    ..pbr(Color::srgb(0.72, 0.73, 0.75), 0.9, 0.3)
                },
                Mat::Plank => StandardMaterial {
                    base_color_texture: wood.clone(),
                    uv_transform: Affine2::from_scale(Vec2::new(1.4, 0.7)),
                    reflectance: 0.25,
                    ..pbr(Color::WHITE, 0.82, 0.0)
                },
                Mat::Hardboard => pbr(Color::srgb(0.33, 0.21, 0.12), 0.9, 0.0),
                Mat::Kraft => paper(Color::WHITE),
                Mat::Bag0 => paper(Color::WHITE),
                Mat::Bag1 => paper(Color::srgb(0.3, 0.28, 0.27)),
                Mat::Bag2 => paper(Color::srgb(0.98, 0.55, 0.42)),
                Mat::Cream => pbr(Color::srgb(0.9, 0.88, 0.82), 0.35, 0.0),
                Mat::Glass => StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    reflectance: 0.3,
                    specular_tint: Color::WHITE,
                    ..pbr(Color::srgba(0.5, 0.6, 0.62, 0.09), 0.05, 0.0)
                },
                // Green, light, medium, medium-dark and dark roast.
                Mat::Bean0 => beans(Color::srgb(0.42, 0.48, 0.3), 0.8),
                Mat::Bean1 => beans(Color::srgb(0.62, 0.37, 0.15), 0.7),
                Mat::Bean2 => beans(Color::srgb(0.36, 0.2, 0.1), 0.6),
                Mat::Bean3 => beans(Color::srgb(0.2, 0.11, 0.06), 0.5),
                Mat::Bean4 => beans(Color::srgb(0.09, 0.055, 0.04), 0.4),
                Mat::TinRed => pbr(Color::srgb(0.5, 0.09, 0.07), 0.35, 0.6),
                Mat::TinCream => pbr(Color::srgb(0.78, 0.72, 0.56), 0.4, 0.5),
                Mat::Red => StandardMaterial {
                    clearcoat: 0.5,
                    clearcoat_perceptual_roughness: 0.3,
                    ..pbr(Color::srgb(0.6, 0.03, 0.03), 0.3, 0.1)
                },
                Mat::Rubber => pbr(Color::srgb(0.02, 0.02, 0.022), 0.85, 0.0),
                Mat::Display => StandardMaterial {
                    emissive: LinearRgba::new(0.3, 2.0, 0.6, 1.0),
                    ..pbr(Color::BLACK, 0.4, 0.0)
                },
                Mat::Coffee => StandardMaterial {
                    reflectance: 0.5,
                    ..pbr(Color::srgb(0.04, 0.025, 0.015), 0.08, 0.0)
                },
                Mat::Paper => StandardMaterial {
                    base_color_texture: Some(log.clone()),
                    ..pbr(Color::WHITE, 0.85, 0.0)
                },
                Mat::Tape => StandardMaterial {
                    base_color_texture: Some(tape.clone()),
                    ..pbr(Color::WHITE, 0.6, 0.0)
                },
                Mat::Stain => StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    reflectance: 0.5,
                    ..pbr(Color::srgba(0.01, 0.008, 0.005, 0.55), 0.2, 0.0)
                },
                Mat::Drain => pbr(Color::srgb(0.01, 0.01, 0.012), 0.9, 0.0),
                Mat::Panel => pbr(Color::srgb(0.5, 0.52, 0.5), 0.55, 0.15),
                Mat::Blue => pbr(Color::srgb(0.04, 0.14, 0.6), 0.45, 0.0),
                Mat::Straw => pbr(Color::srgb(0.62, 0.48, 0.22), 0.95, 0.0),
            };
            materials.add(mat)
        })
        .collect()
}

fn sync_room(
    mut commands: Commands,
    scenery: Res<Scenery>,
    root: Query<Entity, With<SceneryRoot>>,
    assets: Option<Res<RoomAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    if !scenery.0 {
        for e in &root {
            commands.entity(e).despawn();
        }
        return;
    }
    if !root.is_empty() {
        return;
    }
    let assets = match assets {
        Some(a) => a.clone(),
        None => {
            let a = build_assets(&mut materials, &mut images);
            commands.insert_resource(a.clone());
            a
        }
    };
    spawn_room(&mut commands, &mut meshes, &assets);
}

/// Brick UVs in metres over the texture tile; `a` along the wall, `y` up from the
/// floor (V runs down the texture, courses count from the top of the wall).
fn brick_uv(a: f32, y: f32, flip: bool) -> Vec2 {
    let u = if flip { -a } else { a } / BRICK_TILE_W;
    Vec2::new(u, (WALL_H - y) / BRICK_TILE_H)
}

fn wall_mesh(back: bool) -> Mesh {
    let mut q = Quads::default();
    let pieces = if back { back_wall() } else { left_wall() };
    for p in pieces {
        let at = |a: f32, y: f32| {
            if back {
                Vec3::new(a, y, BACK_Z)
            } else {
                Vec3::new(LEFT_X, y, a)
            }
        };
        let uv = |a: f32, y: f32| brick_uv(a, y, !back);
        if back {
            q.quad(
                [
                    at(p.a0, p.y0),
                    at(p.a1, p.y0),
                    at(p.a1, p.y1),
                    at(p.a0, p.y1),
                ],
                [
                    uv(p.a0, p.y0),
                    uv(p.a1, p.y0),
                    uv(p.a1, p.y1),
                    uv(p.a0, p.y1),
                ],
                Vec3::Z,
                Vec3::X,
            );
        } else {
            // Seen from inside the room, the viewer's right is -Z.
            q.quad(
                [
                    at(p.a1, p.y0),
                    at(p.a0, p.y0),
                    at(p.a0, p.y1),
                    at(p.a1, p.y1),
                ],
                [
                    uv(p.a1, p.y0),
                    uv(p.a0, p.y0),
                    uv(p.a0, p.y1),
                    uv(p.a1, p.y1),
                ],
                Vec3::X,
                Vec3::NEG_Z,
            );
        }
    }
    q.into_mesh()
}

/// The raw edges of the walls: tops, free ends and the corner, in bare concrete.
fn wall_caps_mesh() -> Mesh {
    let mut q = Quads::default();
    let uv = [Vec2::ZERO; 4];
    let (x0, x1) = (LEFT_X - WALL_T, RIGHT_X);
    let (z0, z1) = (BACK_Z - WALL_T, FRONT_Z);
    let top = |q: &mut Quads, xa: f32, xb: f32, za: f32, zb: f32| {
        q.quad(
            [
                Vec3::new(xa, WALL_H, zb),
                Vec3::new(xb, WALL_H, zb),
                Vec3::new(xb, WALL_H, za),
                Vec3::new(xa, WALL_H, za),
            ],
            uv,
            Vec3::Y,
            Vec3::X,
        );
    };
    // Back wall top, then left wall top (without the corner block twice).
    top(&mut q, x0, x1, z0, BACK_Z);
    top(&mut q, x0, LEFT_X, BACK_Z, z1);
    // Free end of the back wall (faces +X) and of the left wall (faces +Z).
    q.quad(
        [
            Vec3::new(x1, 0.0, BACK_Z),
            Vec3::new(x1, 0.0, z0),
            Vec3::new(x1, WALL_H, z0),
            Vec3::new(x1, WALL_H, BACK_Z),
        ],
        uv,
        Vec3::X,
        Vec3::NEG_Z,
    );
    q.quad(
        [
            Vec3::new(LEFT_X, 0.0, z1),
            Vec3::new(x0, 0.0, z1),
            Vec3::new(x0, WALL_H, z1),
            Vec3::new(LEFT_X, WALL_H, z1),
        ],
        uv,
        Vec3::Z,
        Vec3::X,
    );
    q.into_mesh()
}

fn skirting_mesh() -> Mesh {
    let t = 0.03;
    let back = cuboid(
        Vec3::new((LEFT_X + RIGHT_X) / 2.0, SKIRT_H / 2.0, BACK_Z + t / 2.0),
        Vec3::new(RIGHT_X - LEFT_X, SKIRT_H, t),
    );
    let left = cuboid(
        Vec3::new(LEFT_X + t / 2.0, SKIRT_H / 2.0, (BACK_Z + FRONT_Z) / 2.0),
        Vec3::new(t, SKIRT_H, FRONT_Z - BACK_Z),
    );
    merged([back, left])
}

/// Window reveals: the four faces lining the opening, pointing into it. Everything
/// here faces the room or the opening, so it vanishes with the wall when the camera
/// is behind it.
fn window_reveals_mesh() -> Mesh {
    let (z0, z1) = WINDOW_Z;
    let (y0, y1) = WINDOW_Y;
    let uv = [Vec2::ZERO; 4];
    let xi = LEFT_X; // room face
    let xo = LEFT_X - WALL_T; // outer face
    let mut q = Quads::default();
    q.quad(
        [
            Vec3::new(xo, y0, z0),
            Vec3::new(xi, y0, z0),
            Vec3::new(xi, y0, z1),
            Vec3::new(xo, y0, z1),
        ],
        uv,
        Vec3::Y,
        Vec3::X,
    );
    q.quad(
        [
            Vec3::new(xo, y1, z1),
            Vec3::new(xi, y1, z1),
            Vec3::new(xi, y1, z0),
            Vec3::new(xo, y1, z0),
        ],
        uv,
        Vec3::NEG_Y,
        Vec3::X,
    );
    q.quad(
        [
            Vec3::new(xo, y0, z0),
            Vec3::new(xo, y1, z0),
            Vec3::new(xi, y1, z0),
            Vec3::new(xi, y0, z0),
        ],
        uv,
        Vec3::Z,
        Vec3::X,
    );
    q.quad(
        [
            Vec3::new(xi, y0, z1),
            Vec3::new(xi, y1, z1),
            Vec3::new(xo, y1, z1),
            Vec3::new(xo, y0, z1),
        ],
        uv,
        Vec3::NEG_Z,
        Vec3::X,
    );
    q.into_mesh()
}

/// The glass plane sits at the back of the opening.
fn glass_x() -> f32 {
    LEFT_X - WALL_T + 0.04
}

/// The steel window frame and glazing bars, flat just in front of the glass.
fn window_bars_mesh() -> Mesh {
    let (z0, z1) = WINDOW_Z;
    let (y0, y1) = WINDOW_Y;
    let (zc, yc) = ((z0 + z1) / 2.0, (y0 + y1) / 2.0);
    let h = y1 - y0;
    let x = glass_x() + 0.012;
    let t = 0.045;
    let uv = [Vec2::ZERO; 4];
    let mut q = Quads::default();
    // A bar covering z in [za, zb], y in [ya, yb], facing +X (right is -Z).
    let mut bar = |za: f32, zb: f32, ya: f32, yb: f32| {
        q.quad(
            [
                Vec3::new(x, ya, zb),
                Vec3::new(x, ya, za),
                Vec3::new(x, yb, za),
                Vec3::new(x, yb, zb),
            ],
            uv,
            Vec3::X,
            Vec3::NEG_Z,
        );
    };
    bar(z0, z1, y0, y0 + t);
    bar(z0, z1, y1 - t, y1);
    bar(z0, z0 + t, y0, y1);
    bar(z1 - t, z1, y0, y1);
    bar(zc - t / 2.0, zc + t / 2.0, y0, y1);
    bar(z0, z1, yc - t / 2.0, yc + t / 2.0);
    bar(z0, z1, y0 + h * 0.3 - t / 2.0, y0 + h * 0.3 + t / 2.0);
    q.into_mesh()
}

fn window_glass_mesh() -> Mesh {
    let (z0, z1) = WINDOW_Z;
    let (y0, y1) = WINDOW_Y;
    let x = glass_x();
    let mut q = Quads::default();
    q.quad(
        [
            Vec3::new(x, y0, z1),
            Vec3::new(x, y0, z0),
            Vec3::new(x, y1, z0),
            Vec3::new(x, y1, z1),
        ],
        [Vec2::ZERO; 4],
        Vec3::X,
        Vec3::NEG_Z,
    );
    q.into_mesh()
}

/// The sill sticking out into the room: its top and its front only, so it goes
/// with the wall from behind.
fn sill_mesh() -> Mesh {
    let (z0, z1) = (WINDOW_Z.0 - 0.06, WINDOW_Z.1 + 0.06);
    let (y, x0, x1) = (WINDOW_Y.0, LEFT_X, LEFT_X + 0.14);
    let uv = [Vec2::ZERO; 4];
    let mut q = Quads::default();
    q.quad(
        [
            Vec3::new(x0, y, z0),
            Vec3::new(x1, y, z0),
            Vec3::new(x1, y, z1),
            Vec3::new(x0, y, z1),
        ],
        uv,
        Vec3::Y,
        Vec3::X,
    );
    q.quad(
        [
            Vec3::new(x1, y - 0.04, z1),
            Vec3::new(x1, y - 0.04, z0),
            Vec3::new(x1, y, z0),
            Vec3::new(x1, y, z1),
        ],
        uv,
        Vec3::X,
        Vec3::NEG_Z,
    );
    q.quad(
        [
            Vec3::new(x0, y - 0.04, z0),
            Vec3::new(x1, y - 0.04, z0),
            Vec3::new(x1, y, z0),
            Vec3::new(x0, y, z0),
        ],
        uv,
        Vec3::NEG_Z,
        Vec3::X,
    );
    q.quad(
        [
            Vec3::new(x1, y - 0.04, z1),
            Vec3::new(x0, y - 0.04, z1),
            Vec3::new(x0, y, z1),
            Vec3::new(x1, y, z1),
        ],
        uv,
        Vec3::Z,
        Vec3::NEG_X,
    );
    q.into_mesh()
}

/// An I-beam along X, centred on the origin.
fn i_beam_mesh(len: f32) -> Mesh {
    let web_h = BEAM_H - 2.0 * BEAM_FLANGE;
    let fy = (BEAM_H - BEAM_FLANGE) / 2.0;
    merged([
        cuboid(Vec3::new(0.0, fy, 0.0), Vec3::new(len, BEAM_FLANGE, BEAM_W)),
        cuboid(
            Vec3::new(0.0, -fy, 0.0),
            Vec3::new(len, BEAM_FLANGE, BEAM_W),
        ),
        cuboid(Vec3::ZERO, Vec3::new(len, web_h, BEAM_WEB)),
    ])
}

/// A barn-style enamel shade, rim at y = 0, opening down.
fn shade_mesh() -> Mesh {
    let profile = [
        Vec2::new(0.25, 0.0),
        Vec2::new(0.246, 0.04),
        Vec2::new(0.20, 0.12),
        Vec2::new(0.12, 0.19),
        Vec2::new(0.05, 0.225),
        Vec2::new(0.034, 0.27),
        Vec2::new(0.028, 0.27),
        Vec2::new(0.04, 0.22),
        Vec2::new(0.115, 0.185),
        Vec2::new(0.194, 0.115),
        Vec2::new(0.24, 0.038),
        Vec2::new(0.243, 0.0),
    ];
    crate::roaster::mesh::lathe(&profile, 40)
}

const SHADE_DROP: f32 = 0.08;
const SHADE_H: f32 = 0.27;

/// Spawns one mesh under `root`; `shadows` says whether it casts into the key
/// light's shadow map.
fn part(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    root: Entity,
    name: &str,
    mesh: Mesh,
    mat: &Handle<StandardMaterial>,
    shadows: bool,
) {
    let mut e = commands.spawn((
        Name::new(name.to_string()),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mat.clone()),
        Transform::default(),
        ChildOf(root),
    ));
    if !shadows {
        e.insert(NotShadowCaster);
    }
}

/// Pallets and sacks: one shared pallet mesh, two sack meshes and one material per
/// print, so everything batches. They cast shadows.
fn spawn_props(commands: &mut Commands, meshes: &mut Assets<Mesh>, root: Entity, a: &RoomAssets) {
    let props = props::layout();
    let pallet = meshes.add(pallet::pallet_mesh());
    let sack_meshes = [
        meshes.add(sack::sack_mesh(&sack::PLUMP)),
        meshes.add(sack::sack_mesh(&sack::SLUMPED)),
    ];
    for (i, p) in props.pallets.iter().enumerate() {
        commands.spawn((
            Name::new(format!("Pallet{i}")),
            Mesh3d(pallet.clone()),
            MeshMaterial3d(a.wood.clone()),
            p.transform(),
            ChildOf(root),
        ));
    }
    for (i, s) in props.sacks.iter().enumerate() {
        commands.spawn((
            Name::new(format!("Sack{i}")),
            SackPrint(textures::PRINTS[s.print].origin),
            Mesh3d(sack_meshes[s.shape].clone()),
            MeshMaterial3d(a.sacks[s.print].clone()),
            s.transform,
            ChildOf(root),
        ));
    }
}

/// The finishing props: all their pieces are merged per material, so they are a
/// few dozen draws; the three retail bags share the pouch mesh. Only the big steel
/// and cardboard pieces cast shadows.
fn spawn_extras(commands: &mut Commands, meshes: &mut Assets<Mesh>, root: Entity, a: &RoomAssets) {
    let (parts, bags) = extras::merge_by_material(extras::layout());
    for (mat, shadow, mesh) in parts {
        let name = format!("Extras{mat:?}");
        part(
            commands,
            meshes,
            root,
            &name,
            mesh,
            &a.extra[mat as usize],
            shadow,
        );
    }
    let bag = meshes.add(crate::bag::coffee_bag_mesh(40, 28));
    commands.insert_resource(RetailBag {
        mesh: bag.clone(),
        material: a.extra[extras::Mat::Bag0 as usize].clone(),
    });
    for p in bags {
        commands.spawn((
            Name::new(p.name),
            Mesh3d(bag.clone()),
            MeshMaterial3d(a.extra[p.mat as usize].clone()),
            p.at,
            NotShadowCaster,
            ChildOf(root),
        ));
    }
}

fn spawn_room(commands: &mut Commands, meshes: &mut Assets<Mesh>, a: &RoomAssets) {
    let root = commands
        .spawn((
            Name::new("Scenery"),
            SceneryRoot,
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    part(
        commands,
        meshes,
        root,
        "BackWall",
        wall_mesh(true),
        &a.brick,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "LeftWall",
        wall_mesh(false),
        &a.brick,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "WallEdges",
        wall_caps_mesh(),
        &a.concrete,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "Skirting",
        skirting_mesh(),
        &a.paint,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "WindowReveals",
        window_reveals_mesh(),
        &a.concrete,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "WindowBars",
        window_bars_mesh(),
        &a.steel,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "WindowSill",
        sill_mesh(),
        &a.steel,
        false,
    );
    part(
        commands,
        meshes,
        root,
        "WindowGlass",
        window_glass_mesh(),
        &a.pane,
        false,
    );

    for (i, b) in beams().into_iter().enumerate() {
        let len = b.from.distance(b.to);
        let mid = b.from.lerp(b.to, 0.5);
        let rot = Quat::from_rotation_arc(Vec3::X, (b.to - b.from).normalize());
        let mesh = i_beam_mesh(len).transformed_by(Transform {
            translation: mid,
            rotation: rot,
            scale: Vec3::ONE,
        });
        part(
            commands,
            meshes,
            root,
            &format!("Beam{i}"),
            mesh,
            &a.steel,
            true,
        );
    }

    // Exhaust duct from the cyclone's fan outlet.
    let path = geom::bent_path(&duct_corners(), DUCT_BEND, 10);
    part(
        commands,
        meshes,
        root,
        "ExhaustDuct",
        geom::tube(&path.points, DUCT_RADIUS, 32),
        &a.galvanised,
        true,
    );
    let mut rings = vec![geom::ring(
        DUCT_START + Vec3::Y * 0.03,
        Vec3::Y,
        DUCT_RADIUS,
        0.06,
    )];
    for (from, to) in &path.legs {
        let (len, dir) = (from.distance(*to), (*to - *from).normalize());
        if len > 0.8 {
            for f in [0.25, 0.75] {
                rings.push(geom::ring(*from + dir * len * f, dir, DUCT_RADIUS, 0.04));
            }
        }
    }
    // The wall thimble where the duct goes through the brick.
    rings.push(geom::ring(
        Vec3::new(DUCT_START.x, 3.75, BACK_Z + 0.015),
        Vec3::Z,
        DUCT_RADIUS + 0.03,
        0.03,
    ));
    part(
        commands,
        meshes,
        root,
        "DuctClamps",
        merged(rings),
        &a.clamp,
        true,
    );

    for (i, l) in lamps().into_iter().enumerate() {
        let rim = l.bulb.y - SHADE_DROP;
        let top = rim + SHADE_H;
        let shade = shade_mesh().translated_by(Vec3::new(l.bulb.x, rim, l.bulb.z));
        part(
            commands,
            meshes,
            root,
            &format!("Shade{i}"),
            shade,
            &a.enamel,
            true,
        );
        let cord_len = l.hang_y - top;
        let cord = Cylinder::new(0.006, cord_len)
            .mesh()
            .build()
            .translated_by(Vec3::new(l.bulb.x, top + cord_len / 2.0, l.bulb.z));
        part(
            commands,
            meshes,
            root,
            &format!("Cord{i}"),
            cord,
            &a.steel,
            false,
        );
        let bulb = Sphere::new(0.045)
            .mesh()
            .ico(2)
            .expect("ico sphere")
            .translated_by(l.bulb);
        part(
            commands,
            meshes,
            root,
            &format!("Bulb{i}"),
            bulb,
            &a.bulb,
            false,
        );
        commands.spawn((
            Name::new(format!("Pendant{i}")),
            SpotLight {
                color: WARM,
                intensity: PENDANT_LUMENS,
                range: 9.0,
                radius: 0.05,
                inner_angle: 0.55,
                outer_angle: 1.15,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_translation(l.bulb - Vec3::Y * 0.03).looking_to(Vec3::NEG_Y, Vec3::X),
            ChildOf(root),
        ));
    }

    spawn_props(commands, meshes, root, a);
    spawn_extras(commands, meshes, root, a);

    // The window: a cool wash from the left wall into the room.
    commands.spawn((
        Name::new("WindowLight"),
        SpotLight {
            color: COOL,
            intensity: WINDOW_LUMENS,
            range: 10.0,
            radius: 0.4,
            inner_angle: 0.6,
            outer_angle: 1.2,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(LEFT_X + 0.1, 2.0, 0.9).looking_to(Vec3::new(1.0, -0.35, 0.0), Vec3::Y),
        ChildOf(root),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_switch_defaults_on() {
        assert!(parse_env(None));
        assert!(parse_env(Some("1")));
        assert!(parse_env(Some("")));
        assert!(!parse_env(Some("0")));
        assert!(!parse_env(Some("off")));
    }

    #[test]
    fn requests_apply() {
        let mut s = Scenery(true);
        assert!(!apply(&mut s, SceneryRequest(true)));
        assert!(apply(&mut s, SceneryRequest(false)));
        assert_eq!(s, Scenery(false));
    }

    #[test]
    fn walls_face_the_room_and_brick_uvs_are_in_metres() {
        use geom::test_util::positions;
        let back = wall_mesh(true);
        let p = positions(&back);
        assert_eq!(p.len(), 4);
        assert!(p.iter().all(|v| (v.z - BACK_Z).abs() < 1e-6));
        let left = wall_mesh(false);
        assert_eq!(positions(&left).len(), 16);
        assert!(positions(&left).iter().all(|v| (v.x - LEFT_X).abs() < 1e-6));
        // One tile of texture covers an exact number of bricks, so two metres of
        // wall are 2 / 1.8 repeats.
        let du = brick_uv(1.8, 0.0, false).x - brick_uv(0.0, 0.0, false).x;
        assert!((du - 1.0).abs() < 1e-5);
    }
}
