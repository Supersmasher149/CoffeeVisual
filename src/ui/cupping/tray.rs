//! The cups on the tray in the 3D scene. While a batch is poured the room's static
//! coffee is hidden and each cup gets: the brew (the batch's colour, the target's, or
//! nothing), a ring that lights when the cup is hovered or picked, and an invisible
//! sleeve that takes the pointer. All are children of the room, so switching the
//! scenery off takes them with it (the panel still works). Outside the cups the room
//! is exactly as it was.

use super::panel::CupButton;
use crate::game::cupping::{CUPS, CupKind, brew_colour, cup_kind, poured};
use crate::game::{CupAction, GameState, Tasting};
use crate::roaster::CameraRig;
use crate::scenery::SceneryRoot;
use crate::scenery::extras::cup_at;
use crate::ui::UiPointer;
use crate::ui::style::ACCENT;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// The room's merged entity of the six static cups of coffee.
const STATIC_COFFEE: &str = "ExtrasCoffee";
/// Height of the brew above the tray, and its radius (the cup is 56 mm tall).
const BREW_HEIGHT: f32 = 0.051;
const BREW_RADIUS: f32 = 0.032;
const SLEEVE_RADIUS: f32 = 0.038;
const SLEEVE_HEIGHT: f32 = 0.062;

/// One of the pointer sleeves.
#[derive(Component)]
struct CupSleeve;
#[derive(Component)]
struct CupRing(usize);
/// Everything this module added to the room.
#[derive(Component)]
struct CupProp;

/// The cup the 3D pointer is over.
#[derive(Resource, Default, PartialEq)]
struct Hovered(Option<usize>);

/// Whether the left button went down during a fly-over (that click only skips it).
#[derive(Resource, Default)]
struct PressedInFlight(bool);

#[derive(Resource)]
struct RingLooks {
    picked: Handle<StandardMaterial>,
    hovered: Handle<StandardMaterial>,
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<Hovered>()
        .init_resource::<PressedInFlight>()
        .add_systems(PreUpdate, note_press)
        .add_systems(Update, (pour, light).chain().after(super::act));
}

fn note_press(
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    rig: Res<CameraRig>,
    mut flag: ResMut<PressedInFlight>,
) {
    if buttons.is_some_and(|b| b.just_pressed(MouseButton::Left)) {
        flag.0 = rig.flying();
    }
}

/// Puts the cups in while a batch is poured and the room is shown, and takes them out.
#[allow(clippy::too_many_arguments)]
fn pour(
    mut commands: Commands,
    game: Res<GameState>,
    rooms: Query<Entity, With<SceneryRoot>>,
    props: Query<Entity, With<CupProp>>,
    mut statics: Query<(&Name, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut hovered: ResMut<Hovered>,
    mut was: Local<bool>,
) {
    let brew = game
        .batch()
        .and_then(|b| b.roast.as_ref())
        .filter(|_| poured(&game))
        .map(|r| (r.quality.progress, r.quality.brief_colour));
    let room = rooms.iter().next();
    let want = brew.is_some() && room.is_some();
    // The static coffee follows: only written on a change, or while cups are in (the
    // room may have just been rebuilt).
    if want || *was {
        let to = if want {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for (name, mut v) in &mut statics {
            if name.as_str() == STATIC_COFFEE && *v != to {
                *v = to;
            }
        }
    }
    *was = want;
    if !want {
        for e in &props {
            // The room may be despawning them in this very frame.
            commands.entity(e).try_despawn();
        }
        hovered.set_if_neq(Hovered(None));
        return;
    }
    if !props.is_empty() {
        return;
    }
    let (Some((yours, target)), Some(room)) = (brew, room) else {
        return;
    };
    let liquid = meshes.add(Cylinder::new(BREW_RADIUS, 0.0015));
    let sleeve = meshes.add(Cylinder::new(SLEEVE_RADIUS, SLEEVE_HEIGHT));
    let ring = meshes.add(Torus {
        minor_radius: 0.0028,
        major_radius: 0.0385,
    });
    let flat = |colour: Color| StandardMaterial {
        base_color: colour,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    };
    let invisible = materials.add(flat(Color::NONE));
    let looks = RingLooks {
        picked: materials.add(flat(ACCENT)),
        hovered: materials.add(flat(ACCENT.with_alpha(0.45))),
    };
    for cup in 0..CUPS {
        let at = cup_at(cup);
        let progress = match cup_kind(cup) {
            CupKind::Batch => Some(yours),
            CupKind::Target => Some(target),
            CupKind::Empty => None,
        };
        if let Some(progress) = progress {
            let c = brew_colour(progress);
            commands.spawn((
                CupProp,
                Name::new(format!("CupBrew{cup}")),
                Mesh3d(liquid.clone()),
                MeshMaterial3d(materials.add(StandardMaterial {
                    // A little under the swatch: the room's light lifts it again.
                    base_color: Color::srgb(c[0] * 0.8, c[1] * 0.8, c[2] * 0.8),
                    perceptual_roughness: 0.35,
                    reflectance: 0.12,
                    ..default()
                })),
                Transform::from_translation(at + Vec3::Y * BREW_HEIGHT),
                Pickable::IGNORE,
                NotShadowCaster,
                ChildOf(room),
            ));
        }
        commands.spawn((
            CupProp,
            CupRing(cup),
            Name::new(format!("CupRing{cup}")),
            Mesh3d(ring.clone()),
            MeshMaterial3d(looks.picked.clone()),
            Transform::from_translation(at + Vec3::Y * 0.003),
            Visibility::Hidden,
            Pickable::IGNORE,
            NotShadowCaster,
            ChildOf(room),
        ));
        commands
            .spawn((
                CupProp,
                CupSleeve,
                Name::new(format!("CupSleeve{cup}")),
                Mesh3d(sleeve.clone()),
                MeshMaterial3d(invisible.clone()),
                Transform::from_translation(at + Vec3::Y * (SLEEVE_HEIGHT / 2.0)),
                NotShadowCaster,
                ChildOf(room),
            ))
            .observe(move |_: On<Pointer<Over>>, mut h: ResMut<Hovered>| h.0 = Some(cup))
            .observe(move |_: On<Pointer<Out>>, mut h: ResMut<Hovered>| {
                if h.0 == Some(cup) {
                    h.0 = None;
                }
            })
            .observe(
                move |click: On<Pointer<Click>>,
                      ui: Res<UiPointer>,
                      flight: Res<PressedInFlight>,
                      mut out: MessageWriter<CupAction>| {
                    if click.button == PointerButton::Primary && !ui.press_on_ui && !flight.0 {
                        out.write(CupAction::Pick(cup));
                    }
                },
            );
    }
    commands.insert_resource(looks);
}

/// The ring under the picked cup is solid; under the hovered one (cup or panel chip)
/// it is faint.
fn light(
    tasting: Res<Tasting>,
    hovered: Res<Hovered>,
    looks: Option<Res<RingLooks>>,
    chips: Query<(&CupButton, &Interaction)>,
    mut rings: Query<(
        &CupRing,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(looks) = looks else { return };
    let chip = chips.iter().find_map(|(b, i)| match b.0 {
        CupAction::Pick(cup) if *i != Interaction::None => Some(cup),
        _ => None,
    });
    for (ring, mut visibility, mut material) in &mut rings {
        let picked = tasting.picked() == Some(ring.0);
        let lit = hovered.0 == Some(ring.0) || chip == Some(ring.0);
        let want = if picked || lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(want);
        let look = if picked {
            &looks.picked
        } else {
            &looks.hovered
        };
        if material.0 != *look {
            material.0 = look.clone();
        }
    }
}
