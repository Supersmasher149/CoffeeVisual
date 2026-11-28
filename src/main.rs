use bevy::prelude::*;

mod bag;
mod bean;
mod roaster;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "CoffeeVisual".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(roaster::RoasterPlugin)
        .add_plugins(bag::BagPlugin)
        .add_systems(Startup, setup)
        .add_systems(Update, rotate)
        .run();
}

#[derive(Component)]
struct Spin;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        // The bean is ~2 units long; shrink it to ~0.3 m and park it beside the roaster.
        Transform::from_xyz(-1.4, 0.07, 1.0).with_scale(Vec3::splat(0.15)),
        Mesh3d(meshes.add(bean::coffee_bean_mesh(96, 64))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.36, 0.2, 0.1),
            perceptual_roughness: 0.45,
            reflectance: 0.35,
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
