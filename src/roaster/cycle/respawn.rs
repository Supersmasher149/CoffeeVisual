//! Applying the settings pop-up's requests: a new bean count or physics mode respawns
//! the beans.

use super::beans::{build_bean_assets, spawn_batch};
use super::phase::RoastCycle;
use super::script::Bean;
use crate::roaster::bean_material::BeanMaterial;
use crate::roaster::settings::{Applied, BeanSettling, Settings, SettingsRequest, apply};
use crate::roaster::shared::PhysicsMode;
use bevy::prelude::*;

/// Tells the physics that the beans were respawned (it rebuilds and re-settles the pile).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RespawnBeans {
    pub count: usize,
}

/// Applies the pop-up's requests. A new bean count or physics mode despawns the old
/// beans, builds a fresh mesh and material pool, spawns the new batch, puts the cycle
/// back to Idle and tells the physics ([`RespawnBeans`]); a new speed just changes how
/// fast [`drive_cycle`] advances the clock.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_settings(
    mut requests: MessageReader<SettingsRequest>,
    mut settings: ResMut<Settings>,
    mut mode: ResMut<PhysicsMode>,
    mut cycle: ResMut<RoastCycle>,
    mut settling: ResMut<BeanSettling>,
    old: Query<Entity, With<Bean>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeanMaterial>>,
    mut out: MessageWriter<RespawnBeans>,
) {
    let mut rebuild = false;
    for req in requests.read() {
        // A rebuild earlier in this frame is still settling as far as later requests go.
        let busy = settling.0 || rebuild;
        if apply(&mut settings, &mut mode, *req, cycle.phase, busy) == Applied::Rebuild {
            rebuild = true;
        }
    }
    if !rebuild {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    let assets = build_bean_assets(&mut meshes, &mut materials);
    spawn_batch(
        &mut commands,
        &assets,
        settings.bean_count,
        *mode == PhysicsMode::Custom,
    );
    commands.insert_resource(assets);
    cycle.abort();
    // The new pile settles from here on; the physics clears this when it is ready.
    settling.0 = *mode == PhysicsMode::Custom;
    out.write(RespawnBeans {
        count: settings.bean_count,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roaster::cycle::beans::spawn_beans;
    use crate::roaster::cycle::phase::RoastCycle;
    use crate::roaster::cycle::script::{BEAN_REACH, Bean, HOPPER_Z, bean_pose, mesh_inner_radius};
    use crate::roaster::shared::RoastPhase;

    use crate::roaster::settings::{BeanSettling, Settings, SettingsRequest};

    fn respawn_app(count: usize, mode: PhysicsMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<BeanMaterial>()
            .init_resource::<RoastCycle>()
            .init_resource::<BeanSettling>()
            .insert_resource(Settings::new(count, false))
            .insert_resource(mode)
            .add_message::<SettingsRequest>()
            .add_message::<RespawnBeans>()
            .add_systems(Startup, spawn_beans)
            .add_systems(Update, apply_settings);
        app.update();
        app
    }

    fn beans(app: &mut App) -> Vec<(Entity, Bean)> {
        let mut q = app.world_mut().query::<(Entity, &Bean)>();
        q.iter(app.world()).map(|(e, b)| (e, *b)).collect()
    }

    fn entities(app: &App) -> usize {
        app.world().entities().count_spawned() as usize
    }

    fn live_assets(app: &App) -> (usize, usize) {
        (
            app.world().resource::<Assets<Mesh>>().len(),
            app.world().resource::<Assets<BeanMaterial>>().len(),
        )
    }

    fn request(app: &mut App, r: SettingsRequest) {
        app.world_mut().write_message(r);
        app.update();
        app.update(); // asset drops are processed a frame later
    }

    #[test]
    fn respawning_gives_exactly_that_many_beans_inside_the_funnel_and_leaks_nothing() {
        let mut app = respawn_app(3_000, PhysicsMode::Off);
        assert_eq!(beans(&mut app).len(), 3_000);
        // One extra batch of each size first, so lazily created resources exist.
        let base_entities = entities(&app) - 3_000;
        let base_assets = live_assets(&app);
        for n in crate::roaster::BEAN_STEPS
            .into_iter()
            .chain([300, 3_000, 5_000, 3_000])
        {
            let old: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
            request(&mut app, SettingsRequest::Beans(n));
            let now = beans(&mut app);
            if old.len() == n {
                continue; // an unchanged count is a no-op
            }
            assert_eq!(now.len(), n, "exactly {n} beans");
            assert!(
                now.iter().all(|(e, _)| !old.contains(e)),
                "the old beans are gone"
            );
            assert_eq!(entities(&app), base_entities + n, "no entity leak at {n}");
            assert_eq!(live_assets(&app), base_assets, "no asset leak at {n}");
            assert_eq!(app.world().resource::<Settings>().bean_count, n);
            // Every bean is on the pile, inside the funnel.
            let mut idx: Vec<u32> = now.iter().map(|(_, b)| b.idx()).collect();
            idx.sort_unstable();
            assert!(idx.iter().copied().eq(0..n as u32), "bean ids 0..{n}");
            for (_, b) in &now {
                let p = bean_pose(RoastPhase::Idle, 0.0, b, 0.0).unwrap().pos;
                let r = Vec2::new(p.x, p.z - HOPPER_Z).length();
                let wall = mesh_inner_radius((p.y - BEAN_REACH).max(1.60));
                assert!(
                    r + BEAN_REACH <= wall + 1e-4,
                    "bean outside the funnel at {n}"
                );
            }
        }
    }

    #[test]
    fn spawn_respawn_respawn_keeps_the_entity_count() {
        let mut app = respawn_app(1_000, PhysicsMode::Off);
        let first = entities(&app);
        request(&mut app, SettingsRequest::Beans(300));
        request(&mut app, SettingsRequest::Beans(1_000));
        assert_eq!(entities(&app), first);
        assert_eq!(beans(&mut app).len(), 1_000);
    }

    #[test]
    fn a_respawn_resets_the_cycle_to_idle_and_tells_the_physics() {
        let mut app = respawn_app(300, PhysicsMode::Custom);
        // With physics the beans start hidden until the settled pile is ready.
        let mut q = app.world_mut().query::<&Visibility>();
        assert!(q.iter(app.world()).all(|v| *v == Visibility::Hidden));
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Done;
        request(&mut app, SettingsRequest::Beans(1_000));
        assert_eq!(app.world().resource::<RoastCycle>().phase, RoastPhase::Idle);
        let msgs = app.world().resource::<Messages<RespawnBeans>>();
        let mut cursor = msgs.get_cursor();
        assert_eq!(
            cursor.read(msgs).map(|m| m.count).collect::<Vec<_>>(),
            [1_000]
        );
    }

    #[test]
    fn beans_cannot_be_respawned_mid_roast_or_while_settling() {
        let mut app = respawn_app(300, PhysicsMode::Off);
        let before: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Roast;
        request(&mut app, SettingsRequest::Beans(1_000));
        request(&mut app, SettingsRequest::Physics(true));
        app.world_mut().resource_mut::<RoastCycle>().phase = RoastPhase::Idle;
        app.world_mut().resource_mut::<BeanSettling>().0 = true;
        request(&mut app, SettingsRequest::Beans(1_000));
        let after: Vec<Entity> = beans(&mut app).iter().map(|(e, _)| *e).collect();
        assert_eq!(before.len(), after.len());
        assert!(before.iter().all(|e| after.contains(e)), "same beans");
        assert_eq!(
            *app.world().resource::<PhysicsMode>(),
            PhysicsMode::Off,
            "mode untouched"
        );
    }
}
