//! `COFFEEVISUAL_PHYSICS=engine`: the same pour and the same pan, simulated
//! by avian3d (built only with `--features physics-engine`).
//!
//! Beans become dynamic sphere bodies the moment they leave the door. The pan
//! floor, wall (a ring of boxes), hub and dome are static colliders, and the
//! agitator is one kinematic body whose rotation follows `AgitatorAngle`.
//! The visible bean entities copy the bodies' transforms.

use super::geometry::*;
use super::sim::Report;
use super::{POUR_RATE, PhysicsMode, add_physics_time, door_state, format_report, pour_clock};
use crate::roaster::controls::AgitatorAngle;
use crate::roaster::cycle::{Bean, RoastCycle, RoastPhase, animate_beans, hash01};
use avian3d::prelude::*;
use bevy::prelude::*;

const POUR_START: f32 = 0.7;

pub fn build(app: &mut App) {
    app.add_plugins(PhysicsPlugins::default())
        .insert_resource(Gravity(Vec3::NEG_Y * 9.81))
        .init_resource::<EngineState>()
        .add_systems(Startup, spawn_pan_colliders)
        .add_systems(FixedUpdate, (drive_pour, drive_agitator).chain())
        .add_systems(
            FixedPostUpdate,
            (
                start_timer.in_set(PhysicsSystems::First),
                stop_timer.in_set(PhysicsSystems::Last),
            ),
        )
        .add_systems(Update, apply_engine.after(animate_beans));
}

#[derive(Component)]
struct BeanBody;
#[derive(Component)]
struct PanAgitator;

#[derive(Resource, Default)]
struct EngineState {
    order: Vec<u32>,
    yaw: Vec<f32>,
    radius: Vec<f32>,
    bodies: Vec<Option<Entity>>,
    cursor: usize,
    live: bool,
    last_elapsed: f32,
    last_phi: f32,
    started: Option<std::time::Instant>,
    last_log: f64,
}

fn world(p: Vec3) -> Vec3 {
    p + Vec3::new(0.0, 0.0, PAN_CENTRE_Z)
}

fn spawn_pan_colliders(mut commands: Commands) {
    let mut parts: Vec<(Vec3, Quat, Collider)> = Vec::new();
    // Floor.
    parts.push((
        Vec3::new(0.0, FLOOR_Y - 0.05, 0.0),
        Quat::IDENTITY,
        Collider::cuboid(1.0, 0.1, 1.0),
    ));
    // Wall: a ring of boxes whose inner faces touch the wall radius.
    let n = 48;
    let seg = 2.0 * (WALL_R + 0.02) * (std::f32::consts::PI / n as f32).tan() * 1.05;
    for k in 0..n {
        let a = std::f32::consts::TAU * k as f32 / n as f32;
        let centre = Vec3::new(a.cos(), 0.0, a.sin()) * (WALL_R + 0.02);
        parts.push((
            centre + Vec3::Y * (FLOOR_Y + 0.3),
            Quat::from_rotation_y(-a),
            Collider::cuboid(0.04, 0.6, seg),
        ));
    }
    parts.push((
        Vec3::new(0.0, (FLOOR_Y + HUB_TOP) * 0.5, 0.0),
        Quat::IDENTITY,
        Collider::cylinder(HUB_R, HUB_TOP - FLOOR_Y),
    ));
    parts.push((DOME_CENTRE, Quat::IDENTITY, Collider::sphere(DOME_R)));
    commands.spawn((
        Name::new("PanStatic"),
        RigidBody::Static,
        Collider::compound(parts),
        Friction::new(0.6),
        Restitution::new(0.3),
        Transform::from_xyz(0.0, 0.0, PAN_CENTRE_Z),
    ));
    let steel: Vec<(Vec3, Quat, Collider)> = agitator_boxes(0.0)
        .iter()
        .map(|b| {
            (
                b.centre,
                Quat::from_mat3(&b.rot),
                Collider::cuboid(b.half.x * 2.0, b.half.y * 2.0, b.half.z * 2.0),
            )
        })
        .collect();
    commands.spawn((
        Name::new("PanAgitator"),
        PanAgitator,
        RigidBody::Kinematic,
        Collider::compound(steel),
        Friction::new(0.6),
        Restitution::new(0.3),
        Transform::from_xyz(0.0, 0.0, PAN_CENTRE_Z),
    ));
}

fn drive_agitator(
    time: Res<Time<Fixed>>,
    agitator: Res<AgitatorAngle>,
    mut st: ResMut<EngineState>,
    mut q: Query<(&mut Rotation, &mut AngularVelocity), With<PanAgitator>>,
) {
    let dt = time.timestep().as_secs_f32();
    let omega = (agitator.0 - st.last_phi) / dt;
    st.last_phi = agitator.0;
    for (mut rot, mut w) in &mut q {
        *rot = Rotation(Quat::from_rotation_y(agitator.0));
        w.0 = Vec3::Y * omega;
    }
}

fn start_timer(mut st: ResMut<EngineState>) {
    st.started = Some(std::time::Instant::now());
}

fn stop_timer(st: Res<EngineState>) {
    if let Some(t0) = st.started {
        add_physics_time(t0.elapsed());
    }
}

fn body_bundle(pos: Vec3, vel: Vec3, spin: Vec3, rot: Quat, r: f32) -> impl Bundle {
    (
        BeanBody,
        RigidBody::Dynamic,
        Collider::sphere(r),
        Friction::new(0.5),
        Restitution::new(0.25),
        LinearVelocity(vel),
        AngularVelocity(spin),
        LinearDamping(0.25),
        AngularDamping(1.0),
        Transform::from_translation(world(pos)).with_rotation(rot),
    )
}

#[allow(clippy::too_many_arguments)]
fn drive_pour(
    cycle: Res<RoastCycle>,
    mode: Res<PhysicsMode>,
    mut st: ResMut<EngineState>,
    beans: Query<&Bean>,
    mut commands: Commands,
) {
    let st = &mut *st;
    if !mode.governs(cycle.phase) {
        if st.live {
            for e in st.bodies.iter_mut().filter_map(Option::take) {
                commands.entity(e).despawn();
            }
            st.live = false;
        }
        return;
    }
    if st.order.is_empty() {
        let mut list: Vec<&Bean> = beans.iter().collect();
        list.sort_by_key(|b| b.idx());
        st.yaw = list.iter().map(|b| b.yaw()).collect();
        st.radius = (0..list.len())
            .map(|i| BEAN_R * (0.92 + 0.16 * hash01(i as u32, 30)))
            .collect();
        st.bodies = vec![None; list.len()];
        let mut order: Vec<u32> = (0..list.len() as u32).collect();
        order.sort_by(|&a, &b| {
            list[a as usize]
                .drop_rank()
                .total_cmp(&list[b as usize].drop_rank())
        });
        st.order = order;
    }
    let restart = cycle.phase == RoastPhase::Drop && cycle.elapsed < st.last_elapsed;
    st.last_elapsed = cycle.elapsed;
    if !st.live || restart {
        for e in st.bodies.iter_mut().filter_map(Option::take) {
            commands.entity(e).despawn();
        }
        st.cursor = 0;
        if !st.live && cycle.phase != RoastPhase::Drop {
            let spots = super::sim::pan_lattice(st.order.len(), |i| {
                (hash01(i as u32, 31), hash01(i as u32, 32), 0.0)
            });
            for (k, &id) in st.order.clone().iter().enumerate() {
                let id = id as usize;
                let e = commands
                    .spawn(body_bundle(
                        spots[k],
                        Vec3::ZERO,
                        Vec3::ZERO,
                        Quat::from_rotation_y(st.yaw[id]),
                        st.radius[id],
                    ))
                    .id();
                st.bodies[id] = Some(e);
            }
            st.cursor = st.order.len();
        }
        st.live = true;
    }
    let clock = pour_clock(&cycle);
    while st.cursor < st.order.len() {
        let k = st.cursor;
        let at = POUR_START + k as f32 / POUR_RATE;
        if at > clock {
            break;
        }
        let id = st.order[k] as usize;
        let (pos, vel) = door_state(k, clock - at);
        let spin = Vec3::new(
            hash01(id as u32, 33) - 0.5,
            hash01(id as u32, 34) - 0.5,
            hash01(id as u32, 35) - 0.5,
        ) * 12.0;
        let e = commands
            .spawn(body_bundle(
                pos,
                vel,
                spin,
                Quat::from_rotation_y(st.yaw[id]),
                st.radius[id],
            ))
            .id();
        st.bodies[id] = Some(e);
        st.cursor += 1;
    }
}

fn apply_engine(
    cycle: Res<RoastCycle>,
    mode: Res<PhysicsMode>,
    time: Res<Time<Real>>,
    agitator: Res<AgitatorAngle>,
    mut st: ResMut<EngineState>,
    bodies: Query<(&Transform, &LinearVelocity, Has<Sleeping>), (With<BeanBody>, Without<Bean>)>,
    mut q: Query<(&Bean, &mut Transform, &mut Visibility), Without<BeanBody>>,
) {
    if !mode.governs(cycle.phase) || !st.live {
        return;
    }
    for (bean, mut t, mut vis) in &mut q {
        let Some(Some(e)) = st.bodies.get(bean.idx() as usize) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        let Ok((bt, _, _)) = bodies.get(*e) else {
            continue; // spawned this frame; not in the world yet
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        t.translation = bt.translation - Vec3::Y * 0.0025;
        t.rotation = bt.rotation;
    }
    if std::env::var_os("COFFEEVISUAL_BENCH").is_some() {
        let now = time.elapsed_secs_f64();
        if now - st.last_log >= 1.0 {
            st.last_log = now;
            let boxes = agitator_boxes(agitator.0);
            let mut r = Report::default();
            for (bt, v, asleep) in &bodies {
                let p = bt.translation - Vec3::new(0.0, 0.0, PAN_CENTRE_Z);
                r.active += 1;
                r.asleep += asleep as usize;
                let d = p.x.hypot(p.z);
                r.below_floor += (d < WALL_R && p.y < FLOOR_Y - 0.5 * BEAN_R) as usize;
                r.outside_wall += (d > WALL_R + 0.001) as usize;
                r.in_box += boxes.iter().any(|b| b.contains(p)) as usize;
                let s = v.0.length();
                r.max_speed = r.max_speed.max(s);
                r.kinetic += 0.5 * s * s;
            }
            println!("{}", format_report(now, &r));
        }
    }
}
