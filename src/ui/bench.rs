//! The Bench station's panel and input (slice task 9): the weigh-in readout, the
//! Weigh / Bag it / Done buttons, Enter and a click on the scale.
//!
//! The rules are `game/bench.rs`; this file shows them and passes on confirms.
//! Enter and the scale work only with the camera settled at the Bench station while
//! the batch is there, and never with the help or settings pop-up open. Away from the
//! station the panel only offers to go there.

use super::game_panel::{GameButton, WIDTH, dodge_hud, panel_place};
use super::help::HelpOpen;
use super::settings::SettingsOpen;
use super::style::*;
use super::{UiPointer, UiSlots};
use crate::game::bench::{BenchDesk, BenchStep, STACK_MAX, WeighIn, bags_line};
use crate::game::{GameCommand, GameState};
use crate::roaster::{CameraMode, CameraRig, Station, StationRequest};
use crate::scenery::Scenery;
use crate::scenery::bench_station::{PadMaterial, ScalePad};
use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;

/// More mouse travel than this (pixels) makes a press a drag, not a click.
const CLICK_TRAVEL: f32 = 6.0;

/// A button of this panel that is not a [`GameCommand`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchButton {
    BagIt,
    GoToBench,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Game(GameCommand),
    Bench(BenchButton),
    /// Shown greyed out while the scale counts.
    Waiting,
}

/// What the panel shows, apart from the live scale reading.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchPanelModel {
    pub title: String,
    pub notice: Option<&'static str>,
    /// Whether the big scale readout is part of the panel.
    pub readout: bool,
    pub lines: Vec<String>,
    pub button: (&'static str, Press),
    pub hint: Option<&'static str>,
}

/// The panel at the Bench stage; `here`: the camera is at (or going to) the Bench
/// station; `scenery`: the bench is in the room.
pub fn bench_panel(
    game: &GameState,
    desk: &BenchDesk,
    here: bool,
    scenery: bool,
) -> Option<BenchPanelModel> {
    let step = desk.step(game)?;
    let batch = game.batch()?;
    let title = format!("Weigh and bag batch {}", batch.number);
    let notice = game.notice().map(|n| n.message());
    if !here {
        return Some(BenchPanelModel {
            title,
            notice,
            readout: false,
            lines: vec!["The cooled beans wait at the Bench.".to_owned()],
            button: ("Go to the Bench (3)", Press::Bench(BenchButton::GoToBench)),
            hint: None,
        });
    }
    let weigh = WeighIn::of(batch)?;
    let mut lines = vec![weigh.green_line()];
    if matches!(step, BenchStep::BagIt | BenchStep::Done) {
        lines.extend([
            weigh.roasted_line(),
            weigh.loss_line(),
            weigh.verdict_line(),
        ]);
    }
    if let Some(bags) = desk.bags(game) {
        lines.push(bags_line(bags));
        if scenery && bags.count > STACK_MAX {
            lines.push(format!("{STACK_MAX} of them are on the bench."));
        }
    }
    let button = match step {
        BenchStep::Weigh => ("Weigh", Press::Game(GameCommand::Weighed)),
        BenchStep::Weighing => ("Weighing…", Press::Waiting),
        BenchStep::BagIt => ("Bag it", Press::Bench(BenchButton::BagIt)),
        BenchStep::Done => ("Done", Press::Game(GameCommand::Bagged)),
    };
    let hint = Some(if scenery {
        "Press Enter or click the scale."
    } else {
        "Press Enter."
    });
    Some(BenchPanelModel {
        title,
        notice,
        readout: true,
        lines,
        button,
        hint,
    })
}

/// The live HUD line of the scale.
pub fn reading_line(kg: f32) -> String {
    format!("Scale {kg:>5.2} kg")
}

/// What Enter and the scale may do this frame. Set before the camera reacts to this
/// frame's keys and clicks, so the press that lands a fly-over confirms nothing.
#[derive(Resource, Default, Debug)]
pub struct BenchInput {
    /// Settled at the Bench station with the batch there and no pop-up open.
    pub ready: bool,
    /// The pointer is on the scale, with no panel in the way.
    pub over_scale: bool,
    /// A press that began on the scale, and how far the mouse has moved since.
    armed: Option<f32>,
}

#[derive(Component)]
pub struct BenchRoot;

#[derive(Component)]
struct ReadoutText;

/// The system that sets [`BenchInput`] each frame.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct BenchTrack;

pub struct BenchUiPlugin;

impl Plugin for BenchUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BenchInput>()
            .add_systems(Startup, spawn.after(super::spawn_root))
            .add_systems(
                PreUpdate,
                track
                    .in_set(BenchTrack)
                    .after(PickingSystems::Hover)
                    .after(InputSystems),
            )
            .add_systems(
                Update,
                (input, clicks, rebuild, readout, dodge_hud::<BenchRoot>).chain(),
            )
            .add_systems(Update, tint_scale);
    }
}

fn spawn(mut commands: Commands, slots: Res<UiSlots>, rig: Res<CameraRig>) {
    if !rig.enabled {
        return;
    }
    commands.spawn((
        BenchRoot,
        panel_place(false),
        Pickable::IGNORE,
        ChildOf(slots.top_right),
    ));
}

#[allow(clippy::too_many_arguments)]
fn track(
    game: Res<GameState>,
    desk: Res<BenchDesk>,
    rig: Res<CameraRig>,
    help: Res<HelpOpen>,
    settings: Res<SettingsOpen>,
    hover: Option<Res<HoverMap>>,
    nodes: Query<(), With<Node>>,
    pads: Query<(), With<ScalePad>>,
    mut input: ResMut<BenchInput>,
) {
    input.ready = rig.enabled
        && !rig.flying()
        && rig.mode == CameraMode::Station(Station::Bench)
        && !help.0
        && !settings.0
        && desk.step(&game).is_some();
    let hits = || hover.iter().flat_map(|h| h.values()).flat_map(|m| m.keys());
    input.over_scale = !hits().any(|e| nodes.contains(*e)) && hits().any(|e| pads.contains(*e));
}

/// Enter, and a click (press and release without dragging) on the scale.
fn input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    game: Res<GameState>,
    mut desk: ResMut<BenchDesk>,
    mut input: ResMut<BenchInput>,
    mut out: MessageWriter<GameCommand>,
) {
    let enter = keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter);
    if mouse.just_pressed(MouseButton::Left) {
        input.armed = (input.ready && input.over_scale).then_some(0.0);
    }
    let moved = motion.map_or(0.0, |m| m.delta.length());
    if let Some(travel) = &mut input.armed {
        *travel += moved;
    }
    let mut click = false;
    if mouse.just_released(MouseButton::Left) {
        click = input.armed.take().is_some_and(|t| t <= CLICK_TRAVEL) && input.over_scale;
    }
    if input.ready
        && (enter || click)
        && let Some(cmd) = desk.confirm(&game)
    {
        out.write(cmd);
    }
}

/// "Bag it" and "Go to the Bench"; the panel's other buttons are [`GameButton`]s.
fn clicks(
    buttons: Query<(&BenchButton, &Interaction), Changed<Interaction>>,
    game: Res<GameState>,
    mut desk: ResMut<BenchDesk>,
    mut ui: ResMut<UiPointer>,
    mut camera: MessageWriter<StationRequest>,
) {
    for (button, interaction) in &buttons {
        if *interaction != Interaction::Pressed {
            continue;
        }
        ui.press_on_ui = true;
        match button {
            BenchButton::BagIt => desk.bag_it(&game),
            BenchButton::GoToBench => {
                camera.write(StationRequest(CameraMode::Station(Station::Bench)));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    desk: Res<BenchDesk>,
    rig: Res<CameraRig>,
    scenery: Res<Scenery>,
    font: Res<UiFont>,
    root: Query<Entity, With<BenchRoot>>,
    mut shown: Local<Option<BenchPanelModel>>,
) {
    let here = rig.shown() == CameraMode::Station(Station::Bench);
    let want = bench_panel(&game, &desk, here, scenery.0);
    if *shown == want {
        return;
    }
    let Ok(root) = root.single() else { return };
    shown.clone_from(&want);
    commands.entity(root).despawn_children();
    let Some(model) = want else { return };
    let body = commands
        .spawn((
            panel(Node {
                width: Val::Px(WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                ..default()
            }),
            ChildOf(root),
        ))
        .id();
    let line = |commands: &mut Commands, size: f32, color: Color, s: String| {
        commands.spawn((text(&font, size, color, s), ChildOf(body)));
    };
    line(&mut commands, FONT_BODY + 1.0, TEXT, model.title);
    if let Some(n) = model.notice {
        line(&mut commands, FONT_BODY - 1.0, ACCENT, n.to_owned());
    }
    if model.readout {
        let kg = desk.reading(&game).unwrap_or(0.0);
        commands.spawn((
            ReadoutText,
            text(&font, FONT_TITLE + 6.0, DONE, reading_line(kg)),
            ChildOf(body),
        ));
    }
    for s in model.lines {
        line(&mut commands, FONT_BODY - 1.0, TEXT, s);
    }
    let (label, press) = model.button;
    let mut button = commands.spawn((toggle_button(&font, label), ChildOf(body)));
    button.insert(UiButton(ButtonKind::Primary));
    match press {
        Press::Game(cmd) => button.insert(GameButton(cmd)),
        Press::Bench(b) => button.insert(b),
        Press::Waiting => button.insert(ButtonState {
            lit: false,
            enabled: false,
        }),
    };
    if let Some(hint) = model.hint {
        line(&mut commands, FONT_SMALL, TEXT_DIM, hint.to_owned());
    }
    commands.spawn((
        GameButton(GameCommand::Quit),
        toggle_button(&font, "Quit to demo"),
        ChildOf(body),
    ));
}

/// Keeps the scale line counting without rebuilding the panel (and its buttons).
fn readout(
    game: Res<GameState>,
    desk: Res<BenchDesk>,
    mut texts: Query<&mut Text, With<ReadoutText>>,
) {
    let want = reading_line(desk.reading(&game).unwrap_or(0.0));
    for mut t in &mut texts {
        if t.0 != want {
            t.0.clone_from(&want);
        }
    }
}

/// The scale glows faintly under the pointer when a click would confirm.
fn tint_scale(
    input: Res<BenchInput>,
    pads: Query<&PadMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let alpha = if input.ready && input.over_scale {
        0.09
    } else {
        0.0
    };
    for pad in &pads {
        if materials
            .get(&pad.0)
            .is_some_and(|m| m.base_color.alpha() != alpha)
            && let Some(m) = materials.get_mut(&pad.0)
        {
            m.base_color.set_alpha(alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bench::tests::at_the_bench;
    use crate::game::{COLOMBIA, Stage};

    fn model(game: &GameState, desk: &BenchDesk) -> BenchPanelModel {
        bench_panel(game, desk, true, true).unwrap()
    }

    #[test]
    fn each_step_offers_its_one_button_and_the_games_numbers() {
        let mut game = at_the_bench(COLOMBIA);
        let mut desk = BenchDesk::default();
        let m = model(&game, &desk);
        assert_eq!(m.button, ("Weigh", Press::Game(GameCommand::Weighed)));
        assert_eq!(m.lines, ["Green in     12.00 kg"], "no spoilers");

        game.apply(GameCommand::Weighed).unwrap();
        desk.advance(&game, 0.0);
        assert_eq!(model(&game, &desk).button.1, Press::Waiting);
        desk.advance(&game, 10.0);
        let m = model(&game, &desk);
        assert_eq!(m.button, ("Bag it", Press::Bench(BenchButton::BagIt)));
        let r = game.batch().unwrap().roast.as_ref().unwrap();
        let all = m.lines.join("\n");
        assert!(all.contains(&format!("{:.2} kg", r.roasted_kg)), "{all}");
        assert!(
            all.contains(&format!("{:.1}%", r.weight_loss * 100.0)),
            "{all}"
        );
        assert!(all.contains("12-20% is normal"));
        assert!(!all.contains("bags of"));
        assert_eq!(
            reading_line(r.roasted_kg),
            format!("Scale {:>5.2} kg", r.roasted_kg)
        );

        desk.bag_it(&game);
        let m = model(&game, &desk);
        assert_eq!(m.button, ("Done", Press::Game(GameCommand::Bagged)));
        let bags = desk.bags(&game).unwrap();
        let all = m.lines.join("\n");
        assert!(all.contains(&bags_line(bags)), "{all}");
        assert!(all.contains("12 of them are on the bench."), "{all}");
        let off = bench_panel(&game, &desk, true, false).unwrap();
        assert!(!off.lines.join("\n").contains("on the bench"));
        assert_eq!(off.hint, Some("Press Enter."));
        assert!(game.check(GameCommand::Bagged).is_ok());

        // What Done leaves in the game is what the panel said.
        game.apply(GameCommand::Bagged).unwrap();
        assert_eq!(game.batch().unwrap().bags, Some(bags));
        assert_eq!(game.stage(), Stage::Cup);
        assert_eq!(bench_panel(&game, &desk, true, true), None);
    }

    #[test]
    fn away_from_the_station_it_only_offers_the_way_there() {
        let game = at_the_bench(COLOMBIA);
        let m = bench_panel(&game, &BenchDesk::default(), false, true).unwrap();
        assert_eq!(m.button.1, Press::Bench(BenchButton::GoToBench));
        assert!(!m.readout && m.hint.is_none());
        assert_eq!(
            bench_panel(&GameState::default(), &BenchDesk::default(), true, true),
            None
        );
    }
}
