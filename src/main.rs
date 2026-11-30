use bevy::prelude::*;

mod bag;
mod bean;
mod fps;
mod roaster;
mod ui;
mod util;

fn main() {
    let mut app = App::new();
    if roaster::headless() {
        // No OS window and no winit: nothing can appear or take focus. The app loops
        // flat out; the camera renders into an image (see `roaster::demo`).
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    close_when_requested: false,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
            std::time::Duration::ZERO,
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "CoffeeVisual".into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.add_plugins(roaster::RoasterPlugin)
        .add_plugins(bag::BagPlugin)
        .add_plugins(ui::UiPlugin)
        .add_systems(Startup, setup)
        .add_systems(Update, rotate)
        .run();
}

#[derive(Component)]
struct Spin;

/// Uniform scale taking the ~2-unit bean mesh to a real arabica bean, about 11 mm long
/// (real size: 10-12 mm long, ~8 mm wide, 5-6 mm thick; the scene is in metres).
pub(crate) const BEAN_SCALE: f32 = 0.0055;
/// Where the bean rests, in metres, on the floor in front of the roaster beside the bag.
pub(crate) const BEAN_POSITION: Vec3 = Vec3::new(-1.2, BEAN_MESH_HALF_THICKNESS * BEAN_SCALE, 1.08);
/// Half-thickness of the bean mesh (Y half-extent, in mesh units).
const BEAN_MESH_HALF_THICKNESS: f32 = 0.46;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        // Rest the bean on the floor beside the bag: Y is its scaled half-thickness.
        Transform::from_translation(BEAN_POSITION).with_scale(Vec3::splat(BEAN_SCALE)),
        Mesh3d(meshes.add(bean::coffee_bean_mesh(96, 64))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.36, 0.2, 0.1),
            perceptual_roughness: 0.4,
            reflectance: 0.35,
            clearcoat: 0.25,
            clearcoat_perceptual_roughness: 0.3,
            ..default()
        })),
        Spin,
    ));
}

fn rotate(time: Res<Time>, mut q: Query<&mut Transform, With<Spin>>) {
    for mut t in &mut q {
        t.rotate_y(time.delta_secs());
    }
}
