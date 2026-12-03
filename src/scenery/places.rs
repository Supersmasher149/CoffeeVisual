//! The Room view's clickable places: invisible boxes over the pallets, the machine, the
//! packing bench and the cupping tray that take the pointer, and what lights the one it
//! is on (an amber outline and a spotlight; a grey outline when its station is closed).
//!
//! No rules and no input here: `ui/room/` says when the places are up and which is lit
//! ([`Places`]), and reads the pointer over [`RoomPlace`]. With the scenery off only the
//! machine is in the room, so only its boxes are.

use super::Scenery;
use super::extras::{BENCH_TOP, BENCH_X, BENCH_Z, TRAY_TOP, TRAY_X, TRAY_Z};
use super::geom::{cuboid, merged};
use super::props;
use crate::game::room::PLACES;
use crate::roaster::Station;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// An axis-aligned box: its low and high corners.
pub type Box3 = (Vec3, Vec3);

/// The roaster with its cooling pan, and the cyclone with the duct to it (a test checks
/// them against the parts).
pub const ROASTER: Box3 = (Vec3::new(-0.54, 0.0, -0.72), Vec3::new(0.54, 1.98, 1.24));
pub const CYCLONE: Box3 = (Vec3::new(0.50, 0.0, -0.55), Vec3::new(1.05, 2.28, -0.05));
/// The roaster again, closer: body, console and cooling pan, hopper. The pointer uses
/// these, so the sacks seen past its empty corners are still clickable.
const ROASTER_PARTS: [Box3; 3] = [
    (Vec3::new(-0.54, 0.0, -0.72), Vec3::new(0.54, 1.75, 0.40)),
    (Vec3::new(-0.54, 0.0, 0.40), Vec3::new(0.54, 1.22, 1.24)),
    (Vec3::new(-0.36, 1.22, 0.16), Vec3::new(0.36, 1.98, 0.84)),
];
/// Over the tray and its cups; the rest of the bench is the Bench station's.
const TRAY: Box3 = (
    Vec3::new(TRAY_X - 0.3, BENCH_TOP - 0.02, TRAY_Z - 0.22),
    Vec3::new(TRAY_X + 0.26, TRAY_TOP + 0.14, TRAY_Z + 0.26),
);

/// The boxes of a station's objects. The machine is always there; the rest is the room.
pub fn boxes(place: Station, scenery: bool) -> Vec<Box3> {
    match place {
        Station::Roast => ROASTER_PARTS.into_iter().chain([CYCLONE]).collect(),
        _ if !scenery => Vec::new(),
        Station::Buy => pallets(),
        Station::Bench => vec![(
            Vec3::new(BENCH_X.0, 0.0, BENCH_Z.0),
            Vec3::new(TRAY.0.x - 0.02, BENCH_TOP + 0.28, BENCH_Z.1),
        )],
        Station::Cupping => vec![TRAY],
        Station::Room => Vec::new(),
    }
}

/// The boxes drawn and lit for a station: its objects, the roaster as one.
fn frames(place: Station, scenery: bool) -> Vec<Box3> {
    match place {
        Station::Roast => vec![ROASTER, CYCLONE],
        _ => boxes(place, scenery),
    }
}

/// Each pallet with its sacks.
fn pallets() -> Vec<Box3> {
    let props = props::layout();
    props
        .pallets
        .iter()
        .enumerate()
        .map(|(i, pallet)| {
            let t = pallet.transform();
            let corners = [(-0.6, -0.4), (0.6, -0.4), (-0.6, 0.4), (0.6, 0.4)]
                .map(|(x, z)| t.transform_point(Vec3::new(x, 0.0, z)));
            let sacks = props.sacks.iter().filter(|s| s.pallet == Some(i));
            let (lo, hi) = sacks
                .map(|s| props::world_bounds(&s.transform))
                .chain(corners.map(|c| (c, c)))
                .fold((Vec3::MAX, Vec3::MIN), |(l, h), (a, b)| {
                    (l.min(a), h.max(b))
                });
            (lo.with_y(0.0), hi)
        })
        .collect()
}

/// Where a station's sign hangs in the Room view.
pub fn sign_at(place: Station) -> Vec3 {
    match place {
        Station::Buy => Vec3::new(-2.0, 0.7, -0.38),
        Station::Roast => Vec3::new(0.0, 1.45, 0.0),
        Station::Bench => Vec3::new(1.7, 1.2, -1.9),
        Station::Cupping => Vec3::new(TRAY_X, 1.18, TRAY_Z),
        Station::Room => Vec3::ZERO,
    }
}

/// What the Room view shows of its places.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Places {
    pub shown: bool,
    /// The place the pointer is on, and whether its station is open.
    pub lit: Option<(Station, bool)>,
}

/// A box that takes the pointer for this station.
#[derive(Component, Clone, Copy, Debug)]
pub struct RoomPlace(pub Station);

/// What lights up over a place.
#[derive(Component, Clone, Copy, Debug)]
pub struct PlaceGlow(pub Station);

/// Parent of everything here.
#[derive(Component)]
pub struct PlacesRoot;

#[derive(Resource)]
struct Looks {
    open: Handle<StandardMaterial>,
    closed: Handle<StandardMaterial>,
}

pub(super) struct PlacesPlugin;

impl Plugin for PlacesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Places>()
            .add_systems(Update, (sync, light).chain().after(super::sync_room));
    }
}

/// The twelve edges of a box, a little outside it.
fn outline((lo, hi): Box3) -> Mesh {
    const T: f32 = 0.018;
    let (c, s) = ((lo + hi) / 2.0, hi - lo);
    let mut bars = Vec::new();
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for (a, b) in [(-0.5, -0.5), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)] {
            let (mut at, mut size) = (c, Vec3::splat(T));
            at[u] += a * s[u];
            at[v] += b * s[v];
            size[axis] = s[axis] + T;
            bars.push(cuboid(at, size));
        }
    }
    merged(bars)
}

fn sync(
    mut commands: Commands,
    places: Res<Places>,
    scenery: Res<Scenery>,
    roots: Query<Entity, With<PlacesRoot>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut up: Local<Option<bool>>,
) {
    let want = places.shown.then_some(scenery.0);
    if *up == want {
        return;
    }
    *up = want;
    for e in &roots {
        commands.entity(e).despawn();
    }
    let Some(scenery) = want else { return };
    let mut flat = |colour: Color| {
        materials.add(StandardMaterial {
            base_color: colour,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        })
    };
    let invisible = flat(Color::NONE);
    let looks = Looks {
        // Brighter than white, so tonemapping keeps it amber and it glows a little.
        open: flat(Color::linear_rgb(2.6, 1.0, 0.06)),
        closed: flat(Color::srgba(0.75, 0.77, 0.8, 0.55)),
    };
    let root = commands
        .spawn((
            Name::new("RoomPlaces"),
            PlacesRoot,
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    for place in PLACES {
        for (lo, hi) in boxes(place, scenery) {
            let (centre, size) = ((lo + hi) / 2.0, hi - lo);
            commands.spawn((
                Name::new(format!("{}Place", place.name())),
                RoomPlace(place),
                Mesh3d(meshes.add(Cuboid::from_size(size))),
                MeshMaterial3d(invisible.clone()),
                Transform::from_translation(centre),
                NotShadowCaster,
                ChildOf(root),
            ));
        }
        for (lo, hi) in frames(place, scenery) {
            let (centre, size) = ((lo + hi) / 2.0, hi - lo);
            commands.spawn((
                Name::new(format!("{}Outline", place.name())),
                PlaceGlow(place),
                Mesh3d(meshes.add(outline((lo, hi)))),
                MeshMaterial3d(looks.open.clone()),
                Visibility::Hidden,
                Pickable::IGNORE,
                NotShadowCaster,
                ChildOf(root),
            ));
            // From above and in front, so the sides the camera sees are lit.
            let reach = size.max_element();
            let eye = centre + Vec3::new(0.45, 1.0, 0.45) * (reach * 0.5 + 1.0);
            commands.spawn((
                Name::new(format!("{}Spot", place.name())),
                PlaceGlow(place),
                SpotLight {
                    color: Color::srgb(1.0, 0.86, 0.62),
                    intensity: 450_000.0 * (reach * 0.5 + 1.0).powi(2),
                    range: 12.0,
                    outer_angle: ((size.length() * 0.5) / (reach * 0.5 + 1.0))
                        .atan()
                        .min(1.0),
                    inner_angle: 0.2,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_translation(eye).looking_at(centre, Vec3::Y),
                Visibility::Hidden,
                ChildOf(root),
            ));
        }
    }
    commands.insert_resource(looks);
}

fn light(
    places: Res<Places>,
    looks: Option<Res<Looks>>,
    mut glows: Query<(
        &PlaceGlow,
        &mut Visibility,
        Option<&mut MeshMaterial3d<StandardMaterial>>,
    )>,
) {
    let Some(looks) = looks else { return };
    for (glow, mut visibility, material) in &mut glows {
        let lit = places.lit.filter(|(s, _)| *s == glow.0);
        // A closed place gets the outline only.
        let want = match lit {
            Some((_, open)) if open || material.is_some() => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
        visibility.set_if_neq(want);
        if let (Some((_, open)), Some(mut material)) = (lit, material) {
            let look = if open { &looks.open } else { &looks.closed };
            if material.0 != *look {
                material.0 = look.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::framing;
    use crate::roaster::parts::{Group, build_parts};

    fn part_bounds(group: Group) -> Box3 {
        let specs = build_parts();
        let mut world: Vec<Mat4> = Vec::new();
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for s in &specs {
            let local = s.transform.to_matrix();
            let m = s.parent.map_or(local, |p| world[p] * local);
            world.push(m);
            if let (Some(mesh), true) = (&s.mesh, s.group == group) {
                for p in crate::roaster::mesh::test_util::positions(mesh) {
                    let w = m.transform_point3(p);
                    (lo, hi) = (lo.min(w), hi.max(w));
                }
            }
        }
        (lo, hi)
    }

    #[test]
    fn the_machine_boxes_fit_the_machine() {
        for (group, (lo, hi)) in [(Group::Roaster, ROASTER), (Group::Cyclone, CYCLONE)] {
            let (a, b) = part_bounds(group);
            if group == Group::Roaster {
                assert!(
                    lo.cmple(a).all() && hi.cmpge(b).all(),
                    "{lo}..{hi} does not hold {a}..{b}"
                );
                let held = ROASTER_PARTS
                    .iter()
                    .fold((Vec3::MAX, Vec3::MIN), |(l, h), b| (l.min(b.0), h.max(b.1)));
                assert_eq!(held, (lo, hi), "the closer boxes fill the same room");
            }
            // The cyclone's duct reaches over to the roaster; its box is the column.
            let a = a.max(if group == Group::Cyclone {
                lo.with_y(a.y).with_z(a.z)
            } else {
                a
            });
            assert!(
                (a - lo).abs().max_element() < 0.2 && (hi - b).abs().max_element() < 0.2,
                "{group:?}: {lo}..{hi} but the parts are {a}..{b}"
            );
        }
    }

    /// Every sack on a pallet is inside its box.
    #[test]
    fn the_pallet_boxes_hold_their_sacks() {
        let boxes = pallets();
        for s in props::layout().sacks {
            let Some(p) = s.pallet else { continue };
            let (a, b) = props::world_bounds(&s.transform);
            let (lo, hi) = boxes[p];
            assert!(lo.cmple(a + 1e-3).all() && hi.cmpge(b - 1e-3).all());
        }
    }

    /// Where the ray enters the box.
    fn hit(eye: Vec3, dir: Vec3, (lo, hi): Box3) -> Option<f32> {
        let (a, b) = ((lo - eye) / dir, (hi - eye) / dir);
        let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
        (near <= far && far > 0.0).then_some(near)
    }

    /// What a ray from the Room camera through `p` meets first.
    fn first(p: Vec3) -> Option<Station> {
        let eye = framing(Station::Room).eye();
        PLACES
            .into_iter()
            .flat_map(|s| boxes(s, true).into_iter().map(move |b| (s, b)))
            .filter_map(|(s, b)| hit(eye, p - eye, b).map(|t| (s, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(s, _)| s)
    }

    /// The middle of each object is clicked as its own station, whatever else is near.
    #[test]
    fn the_room_camera_can_point_at_every_place() {
        for (p, want) in [
            (Vec3::new(-2.2, 0.4, 0.3), Station::Buy),
            (Vec3::new(-2.2, 0.4, 1.1), Station::Buy),
            (Vec3::new(-2.43, 0.43, -0.5), Station::Buy),
            (Vec3::new(-0.2, 0.3, -2.1), Station::Buy),
            (Vec3::new(0.0, 0.9, 0.0), Station::Roast),
            (Vec3::new(0.0, 0.8, 0.8), Station::Roast),
            (Vec3::new(0.8, 1.5, -0.3), Station::Roast),
            (Vec3::new(1.75, 0.95, -1.86), Station::Bench),
            (Vec3::new(2.3, 0.4, -1.8), Station::Bench),
            (Vec3::new(3.0, 0.93, -1.9), Station::Cupping),
            (Vec3::new(2.85, 0.93, -1.75), Station::Cupping),
        ] {
            assert_eq!(first(p), Some(want), "{p}");
        }
        // The middle of the floor is nobody's.
        assert_eq!(first(Vec3::new(1.6, 0.0, 0.9)), None);
    }

    #[test]
    fn with_the_scenery_off_only_the_machine_is_there() {
        for place in PLACES {
            assert_eq!(boxes(place, false).is_empty(), place != Station::Roast);
            assert!(!boxes(place, true).is_empty());
        }
    }
}
