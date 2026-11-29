//! Demo scene support: floor, lighting and a hand-written orbit camera.
//!
//! Left-drag orbits, scroll zooms, `F`/`B`/`L`/`R` snap to the front, rear,
//! left and right views and `T` to a three-quarter view; `G` flies in to the coffee bean. Setting the
//! environment variable `COFFEEVISUAL_SHOTS=<dir>` makes the app save a
//! screenshot of each standard view into `<dir>` and exit.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::{CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.85, 0.9, 1.0),
            brightness: 350.0,
            ..default()
        })
        .insert_resource(ClearColor(Color::srgb(0.62, 0.68, 0.74)))
        .add_systems(Startup, (spawn_stage, setup_shots))
        .add_systems(Update, (orbit_input, orbit_apply, run_shots).chain());
    }
}

/// Orbit camera state. `yaw` 0 looks at the roaster's front from +Z.
#[derive(Component)]
pub(super) struct OrbitCamera {
    focus: Vec3,
    yaw: f32,
    pitch: f32,
    radius: f32,
    target_yaw: f32,
    target_pitch: f32,
    target_radius: f32,
    target_focus: Vec3,
}

/// Closest zoom distance, small enough to inspect a real-size coffee bean.
const MIN_RADIUS: f32 = 0.04;

/// Orbit distance used by the `G` key to frame the bean.
const BEAN_VIEW_RADIUS: f32 = 0.12;

const FOCUS: Vec3 = Vec3::new(0.25, 0.95, 0.1);

fn spawn_stage(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Floor"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(120.0, 120.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.42, 0.42, 0.4),
            perceptual_roughness: 0.92,
            ..default()
        })),
    ));
    commands.spawn((
        Name::new("KeyLight"),
        DirectionalLight {
            illuminance: 11_000.0,
            shadows_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 18.0,
            first_cascade_far_bound: 4.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(3.5, 6.0, 5.0).looking_at(FOCUS, Vec3::Y),
    ));
    commands.spawn((
        Name::new("FillLight"),
        DirectionalLight {
            illuminance: 3_500.0,
            ..default()
        },
        Transform::from_xyz(-5.0, 3.0, -2.0).looking_at(FOCUS, Vec3::Y),
    ));
    commands.spawn((
        Name::new("RearLight"),
        DirectionalLight {
            illuminance: 3_000.0,
            ..default()
        },
        Transform::from_xyz(2.0, 4.0, -6.0).looking_at(FOCUS, Vec3::Y),
    ));
    let (yaw, pitch, radius) = (0.55, 0.2, 5.8);
    commands.spawn((
        Name::new("OrbitCamera"),
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 40f32.to_radians(),
            near: 0.005,
            ..default()
        }),
        Transform::default(),
        OrbitCamera {
            focus: FOCUS,
            yaw,
            pitch,
            radius,
            target_yaw: yaw,
            target_pitch: pitch,
            target_radius: radius,
            target_focus: FOCUS,
        },
    ));
}

impl OrbitCamera {
    /// Jumps straight to a view (used by the cycle's recording mode).
    pub(super) fn set_view(&mut self, yaw: f32, pitch: f32, radius: f32, focus: Vec3) {
        (self.yaw, self.target_yaw) = (yaw, yaw);
        (self.pitch, self.target_pitch) = (pitch, pitch);
        (self.radius, self.target_radius) = (radius, radius);
        (self.focus, self.target_focus) = (focus, focus);
    }
}

fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

fn orbit_input(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut cams: Query<&mut OrbitCamera>,
) {
    for mut c in &mut cams {
        if buttons.pressed(MouseButton::Left) {
            c.target_yaw -= motion.delta.x * 0.006;
            c.target_pitch = (c.target_pitch + motion.delta.y * 0.006).clamp(-0.1, 1.45);
            // Dragging should feel immediate.
            c.yaw = c.target_yaw;
            c.pitch = c.target_pitch;
        }
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if lines != 0.0 {
            c.target_radius = (c.target_radius * (1.0 - lines * 0.08)).clamp(MIN_RADIUS, 16.0);
        }
        if keys.just_pressed(KeyCode::KeyG) {
            // Fly in close to the real-size bean.
            c.target_focus = crate::BEAN_POSITION;
            c.target_radius = BEAN_VIEW_RADIUS;
            c.target_pitch = 0.35;
        }
        let snap = [
            (KeyCode::KeyF, 0.0),
            (KeyCode::KeyB, PI),
            (KeyCode::KeyL, -FRAC_PI_2),
            (KeyCode::KeyR, FRAC_PI_2),
            (KeyCode::KeyT, 0.6),
        ];
        for (key, yaw) in snap {
            if keys.just_pressed(key) {
                // Take the short way round from wherever the camera is.
                c.target_yaw = c.yaw + wrap_angle(yaw - c.yaw);
                c.target_pitch = 0.2;
                c.target_focus = FOCUS;
                c.target_radius = c.target_radius.max(1.2);
            }
        }
    }
}

fn orbit_apply(time: Res<Time>, mut cams: Query<(&mut OrbitCamera, &mut Transform)>) {
    let k = 1.0 - (-12.0 * time.delta_secs()).exp();
    for (mut c, mut t) in &mut cams {
        c.yaw += (c.target_yaw - c.yaw) * k;
        c.pitch += (c.target_pitch - c.pitch) * k;
        c.radius += (c.target_radius - c.radius) * k;
        c.focus = c.focus.lerp(c.target_focus, k);
        let dir = Vec3::new(
            c.yaw.sin() * c.pitch.cos(),
            c.pitch.sin(),
            c.yaw.cos() * c.pitch.cos(),
        );
        *t = Transform::from_translation(c.focus + dir * c.radius).looking_at(c.focus, Vec3::Y);
    }
}

/// Screenshot tour driven by `COFFEEVISUAL_SHOTS`.
#[derive(Resource)]
struct ShotPlan {
    dir: String,
    views: Vec<(&'static str, f32, f32, f32, Vec3)>,
    frame: u32,
}

fn setup_shots(mut commands: Commands) {
    let Ok(dir) = std::env::var("COFFEEVISUAL_SHOTS") else {
        return;
    };
    let f = FOCUS;
    commands.insert_resource(ShotPlan {
        dir,
        views: vec![
            ("front", 0.0, 0.12, 5.2, f),
            ("left", -FRAC_PI_2, 0.12, 5.2, f),
            ("right", FRAC_PI_2, 0.12, 5.6, f),
            ("rear", PI, 0.12, 5.6, f),
            ("three_quarter", 0.6, 0.22, 5.6, f),
            ("console", -0.15, 0.35, 1.5, Vec3::new(-0.43, 0.98, 0.5)),
            ("default", 0.55, 0.2, 5.8, f),
            ("bean_close", 0.3, 0.3, 0.6, Vec3::new(-1.12, 0.1, 1.04)),
            ("bean_zoom", 0.0, 0.35, 0.12, crate::BEAN_POSITION),
            ("front_close", 0.0, 0.15, 2.4, Vec3::new(0.0, 1.2, 0.4)),
        ],
        frame: 0,
    });
}

fn run_shots(
    mut commands: Commands,
    plan: Option<ResMut<ShotPlan>>,
    mut cams: Query<&mut OrbitCamera>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut plan) = plan else { return };
    const WARMUP: u32 = 120;
    const PER_VIEW: u32 = 60;
    plan.frame += 1;
    if plan.frame < WARMUP {
        return;
    }
    let step = (plan.frame - WARMUP) / PER_VIEW;
    let phase = (plan.frame - WARMUP) % PER_VIEW;
    let Some(&(name, yaw, pitch, radius, focus)) = plan.views.get(step as usize) else {
        if phase == 0 || plan.frame > WARMUP + plan.views.len() as u32 * PER_VIEW + 30 {
            exit.write(AppExit::Success);
        }
        return;
    };
    for mut c in &mut cams {
        if phase == 0 {
            c.target_yaw = yaw;
            c.yaw = yaw;
            c.target_pitch = pitch;
            c.pitch = pitch;
            c.target_radius = radius;
            c.radius = radius;
            c.target_focus = focus;
            c.focus = focus;
        }
    }
    if phase == PER_VIEW - 10 {
        let path = format!("{}/{name}.png", plan.dir);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    }
}
