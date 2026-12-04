//! The game's own chrome: the Play button, the Roast stage's panel (what to do at the
//! machine, Change lot, Quit to demo) and the hint that says why a station is closed.
//! The other stages have panels of their own: Buy (`buy.rs`), Bench (`bench.rs`),
//! Cupping (`cupping/`) and the result card (`result/`).
//!
//! No rules here: the panel is [`panel_model`] of the [`GameState`], and every button
//! sends a [`GameCommand`].

use super::buy;
use super::hud::RoastHud;
use super::style::*;
use super::{UiPointer, UiSlots};
use crate::game::{GameCommand, GameState, RoastStep, Stage};
use crate::roaster::{CameraMode, CameraRig, RoastPhase, Station, StationRequest};
use bevy::prelude::*;

pub(super) const WIDTH: f32 = 290.0;
/// Distance from the top of the screen of the panel, on either side: below the
/// progress strip, which is wide enough at 1280x720 to run under the panel's corner.
pub(super) const PANEL_TOP: f32 = super::hud::TOP;
/// Seconds a "closed" hint stays after a key or a refused request.
const HINT_SECS: f32 = 3.0;

/// What the panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelModel {
    pub title: String,
    pub notice: Option<&'static str>,
    pub lines: Vec<String>,
    pub buttons: Vec<(String, GameCommand)>,
}

/// The Roast stage's panel; none at any other point of the game, nor in the demo.
pub fn panel_model(game: &GameState) -> Option<PanelModel> {
    if !game.playing() || game.stage() != Stage::Roast {
        return None;
    }
    let batch = game.batch()?;
    let origin = batch.lot.origin;
    let line = match game.step() {
        RoastStep::Loaded => format!("{origin}, 12 kg green. Press Start (Enter)."),
        RoastStep::Heating { phase } => match phase {
            RoastPhase::Preheat => "Preheating the drum.".to_owned(),
            RoastPhase::Charge => "Beans are going into the drum.".to_owned(),
            _ => "Roasting. Steer with the arrow keys; D drops.".to_owned(),
        },
        RoastStep::Cooling => "Dropped. The Bench opens when the beans are cool.".to_owned(),
    };
    let mut buttons = Vec::new();
    if game.step() == RoastStep::Loaded {
        buttons.push(("Change lot".to_owned(), GameCommand::ChangeLot));
    }
    // The roast HUD (`hud/`) is this station's real UI; the panel keeps the
    // instructions and buttons.
    Some(PanelModel {
        title: format!("Roast batch {}: {origin}", batch.number),
        notice: game.notice().map(|n| n.message()),
        lines: vec![line],
        buttons,
    })
}

/// "Bench is closed. ..." for a closed station, otherwise nothing.
pub fn hint_for(game: &GameState, station: Station) -> Option<String> {
    game.closed(station)
        .map(|why| format!("{} is closed. {why}", station.name()))
}

#[derive(Component)]
struct PlayButton;

/// Where a side panel (`M`) sits: below the progress strip, on the right or, while
/// the roast graph or the Room's day summary has that side, on the left.
pub(super) fn dodge_hud<M: Component>(
    mut commands: Commands,
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    game: Res<GameState>,
    slots: Res<UiSlots>,
    mut root: Query<(Entity, &mut Node, &ChildOf), With<M>>,
) {
    let aside = right_taken(&hud, &rig, &game);
    for (entity, mut node, parent) in &mut root {
        let slot = if aside {
            slots.top_left
        } else {
            slots.top_right
        };
        if parent.parent() != slot {
            commands.entity(entity).insert(ChildOf(slot));
            *node = panel_place(aside);
        }
    }
}

/// Whether the roast graph, the speed controls (always at the Roast station) or the day
/// summary has the right of the screen.
pub(super) fn right_taken(hud: &RoastHud, rig: &CameraRig, game: &GameState) -> bool {
    hud.visible(rig.shown(), false)
        || rig.shown() == CameraMode::Station(Station::Roast)
        || super::room::has_the_right(game, rig.shown())
}

pub(super) fn panel_place(aside: bool) -> Node {
    let (left, right) = if aside {
        (Val::Px(0.0), Val::Auto)
    } else {
        (Val::Auto, Val::Px(0.0))
    };
    Node {
        position_type: PositionType::Absolute,
        top: Val::Px(PANEL_TOP - MARGIN),
        left,
        right,
        width: Val::Px(WIDTH),
        ..default()
    }
}

/// Holds the panel; rebuilt when the model changes.
#[derive(Component)]
pub(super) struct PanelRoot;

/// A panel button and what it sends.
#[derive(Component, Clone, Copy, Debug)]
pub struct GameButton(pub GameCommand);

#[derive(Component)]
pub(super) struct HintBox;

/// The full-width row the hint is centred in.
#[derive(Component)]
pub(super) struct HintRow;

/// Where the hint row sits in the top-centre slot: under the station tabs.
pub(super) const HINT_TOP: f32 = MARGIN + 148.0;

#[derive(Component)]
struct HintText;

pub struct GamePanelPlugin;

impl Plugin for GamePanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn.after(super::spawn_root))
            .add_systems(Update, (clicks, rebuild, dodge_hud::<PanelRoot>, show_hint));
    }
}

fn spawn(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>, rig: Res<CameraRig>) {
    // Bench, record and shots runs have no game: their pictures stay as they were.
    if !rig.enabled {
        return;
    }
    // Under the Help hint.
    commands.entity(slots.top_left).with_child((
        PlayButton,
        panel(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(40.0),
            left: Val::Px(0.0),
            width: Val::Px(190.0),
            padding: UiRect::all(Val::Px(0.0)),
            ..default()
        }),
        children![(
            GameButton(GameCommand::Play),
            chip_button(&font, "Play the game", "→"),
        )],
    ));
    // On the right, below the progress strip.
    commands.spawn((
        PanelRoot,
        panel_place(false),
        Pickable::IGNORE,
        ChildOf(slots.top_right),
    ));
    // Under the station tabs.
    let row = commands
        .spawn((
            HintRow,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(HINT_TOP),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(slots.top_centre),
        ))
        .id();
    commands.spawn((
        HintBox,
        panel(Node {
            display: Display::None,
            ..default()
        }),
        Pickable::IGNORE,
        ChildOf(row),
        children![(HintText, text(&font, FONT_BODY, ACCENT, ""))],
    ));
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    mut at_buy: Local<bool>,
    font: Res<UiFont>,
    root: Query<Entity, With<PanelRoot>>,
    mut play: Query<&mut Node, With<PlayButton>>,
    mut shown: Local<Option<PanelModel>>,
) {
    // At Buy the lot cards stand where this panel would.
    let buying = matches!(buy::view(&game, rig.shown()), buy::View::Cards { .. });
    if !game.is_changed() && *at_buy == buying {
        return;
    }
    *at_buy = buying;
    // Some stages have panels of their own, so Play goes by the game, not the panel.
    for mut node in &mut play {
        let display = if game.playing() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
    }
    let want = panel_model(&game).filter(|_| !buying);
    if *shown == want {
        return;
    }
    *shown = want.clone();
    let Ok(root) = root.single() else { return };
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
    for s in model.lines {
        line(&mut commands, FONT_BODY - 1.0, TEXT, s);
    }
    for (label, cmd) in model.buttons {
        commands.spawn((GameButton(cmd), toggle_button(&font, &label), ChildOf(body)));
    }
    commands.spawn((
        GameButton(GameCommand::Quit),
        toggle_button(&font, "Quit to demo"),
        ChildOf(body),
    ));
}

fn clicks(
    buttons: Query<(&GameButton, &Interaction), Changed<Interaction>>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<GameCommand>,
) {
    for (button, interaction) in &buttons {
        if *interaction == Interaction::Pressed {
            ui.press_on_ui = true;
            out.write(button.0);
        }
    }
}

/// A closed station says why when its tab, or its object in the Room, is under the pointer, or for a few seconds
/// after its key (or a request) was refused.
#[allow(clippy::too_many_arguments)]
fn show_hint(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<GameState>,
    mut requests: MessageReader<StationRequest>,
    tabs: Query<(&super::stations::StationTab, &Interaction)>,
    room: Res<super::room::RoomHover>,
    mut boxes: Query<&mut Node, With<HintBox>>,
    mut texts: Query<&mut Text, With<HintText>>,
    mut recent: Local<Option<(Station, f32)>>,
) {
    if let Some((_, left)) = recent.as_mut() {
        *left -= time.delta_secs();
    }
    let keyed = Station::ALL
        .into_iter()
        .find(|s| keys.just_pressed(s.key()));
    let asked = requests.read().filter_map(|r| station_of(r.0)).last();
    if let Some(s) = keyed.or(asked) {
        *recent = Some((s, HINT_SECS));
    }
    let hovered = tabs
        .iter()
        .filter(|(_, i)| **i != Interaction::None)
        .find_map(|(t, _)| station_of(t.0))
        .or(room.0);
    // The hint goes when its time is up or the station opens.
    let lasting = recent.filter(|(_, left)| *left > 0.0).map(|(s, _)| s);
    let want = hovered
        .and_then(|s| hint_for(&game, s))
        .or_else(|| lasting.and_then(|s| hint_for(&game, s)));
    for mut node in &mut boxes {
        let display = if want.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    if let Some(want) = want {
        for mut t in &mut texts {
            if t.0 != want {
                t.0.clone_from(&want);
            }
        }
    }
}

fn station_of(mode: CameraMode) -> Option<Station> {
    match mode {
        CameraMode::Station(s) => Some(s),
        CameraMode::Photo => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::BRAZIL;
    use GameCommand::*;

    #[test]
    fn no_panel_in_the_demo() {
        assert_eq!(panel_model(&GameState::default()), None);
        assert_eq!(hint_for(&GameState::default(), Station::Bench), None);
    }

    #[test]
    fn every_button_shown_is_one_the_game_accepts() {
        let mut game = GameState::default();
        game.apply(Play).unwrap();
        let check = |game: &GameState| {
            let m = panel_model(game).unwrap();
            for (label, cmd) in &m.buttons {
                assert!(game.check(*cmd).is_ok(), "{label} is refused");
            }
            m
        };
        assert_eq!(panel_model(&game), None, "the Buy station's cards instead");
        game.apply(ChooseLot(BRAZIL)).unwrap();
        assert!(check(&game).title.contains("Brazil"));
        assert!(
            hint_for(&game, Station::Bench)
                .unwrap()
                .starts_with("Bench is closed.")
        );
        assert_eq!(hint_for(&game, Station::Room), None);
    }
}
