//! PLACEHOLDER game UI (slice task 7): a Play button, one small panel with confirm
//! buttons that walk the loop, and the hint that says why a station is closed. The
//! Buy, Bench, Cupping stations and the result card (slice tasks 8 to 11) replace the
//! panel; Play and the hint stay.
//!
//! No rules here: the panel is [`panel_model`] of the [`GameState`], and every button
//! sends a [`GameCommand`].

use super::hud::RoastHud;
use super::style::*;
use super::{UiPointer, UiSlots};
use crate::game::{BAG_GRAMS, BRAZIL, COLOMBIA, GameCommand, GameState, RoastStep, Stage};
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
    /// Which later station replaces this placeholder.
    pub replaced_by: &'static str,
    pub notice: Option<&'static str>,
    pub lines: Vec<String>,
    pub buttons: Vec<(String, GameCommand)>,
}

/// The placeholder panel for this point of the game; none in the demo.
pub fn panel_model(game: &GameState) -> Option<PanelModel> {
    if !game.playing() {
        return None;
    }
    let mut lines = Vec::new();
    let mut buttons = Vec::new();
    let batch = game.batch();
    let number = batch.map_or(0, |b| b.number);
    let (title, replaced_by) = match game.stage() {
        Stage::ChooseLot => {
            lines.push("Pick the green coffee for one 12 kg batch.".to_owned());
            for lot in [COLOMBIA, BRAZIL] {
                lines.push(format!(
                    "{} ({:.0} points): {}",
                    lot.origin, lot.green_score, lot.description
                ));
                buttons.push((
                    format!("Buy {} ${:.0}/kg", lot.origin, lot.price_per_kg),
                    GameCommand::ChooseLot(lot),
                ));
            }
            ("Choose a lot".to_owned(), "Buy station")
        }
        Stage::Roast => {
            let origin = batch.map_or("", |b| b.lot.origin);
            lines.push(match game.step() {
                RoastStep::Loaded => format!("{origin}, 12 kg green. Press Start (Enter)."),
                RoastStep::Heating { phase } => match phase {
                    RoastPhase::Preheat => "Preheating the drum.".to_owned(),
                    RoastPhase::Charge => "Beans are going into the drum.".to_owned(),
                    _ => "Roasting. Steer with the arrow keys; Enter drops.".to_owned(),
                },
                RoastStep::Cooling => {
                    "Dropped. The Bench opens when the beans are cool (Enter skips).".to_owned()
                }
            });
            if game.step() == RoastStep::Loaded {
                buttons.push(("Change lot".to_owned(), GameCommand::ChangeLot));
            }
            // The roast HUD (`hud/`) is this station's real UI; the panel keeps the
            // instructions and buttons.
            (format!("Roast batch {number}: {origin}"), "")
        }
        Stage::Bench => {
            match batch.and_then(|b| b.roast.as_ref().map(|r| (b, r))) {
                Some((b, r)) if b.weighed => {
                    lines.push(format!("Green in  {:.2} kg", b.green_kg));
                    lines.push(format!(
                        "Roasted   {:.2} kg (loss {:.1}%)",
                        r.roasted_kg,
                        r.weight_loss * 100.0
                    ));
                    buttons.push(("Bag it".to_owned(), GameCommand::Bagged));
                }
                _ => {
                    lines.push("The cooled beans are in the tub.".to_owned());
                    buttons.push(("Weigh it".to_owned(), GameCommand::Weighed));
                }
            }
            (format!("Weigh and bag batch {number}"), "Bench station")
        }
        Stage::Cup => {
            if let Some(bags) = batch.and_then(|b| b.bags) {
                lines.push(format!(
                    "{} bags of {BAG_GRAMS:.0} g, {} g left over.",
                    bags.count, bags.left_over_g
                ));
            }
            buttons.push(("Cup it".to_owned(), GameCommand::Cupped));
            (format!("Cup batch {number}"), "Cupping station")
        }
        Stage::Result => {
            if let Some(b) = batch
                && let (Some(r), Some(bags), Some(cup)) = (&b.roast, b.bags, &b.cup)
            {
                lines.push(format!(
                    "Cup score {:.1} (green {:.0})",
                    cup.score, b.lot.green_score
                ));
                lines.push(format!(
                    "Roast quality {:.0}%, loss {:.1}%, {} bags",
                    r.quality.total * 100.0,
                    r.weight_loss * 100.0,
                    bags.count
                ));
                lines.push(format!("Notes: {}", cup.notes.join(", ")));
                lines.extend(r.quality.defects.iter().map(|d| format!("{}.", d.reason)));
                lines.push(cup.advice.clone());
            }
            buttons.push(("Roast again".to_owned(), GameCommand::RoastAgain));
            buttons.push(("Change lot".to_owned(), GameCommand::ChangeLot));
            (format!("Result: batch {number}"), "result card")
        }
    };
    Some(PanelModel {
        title,
        replaced_by,
        notice: game.notice().map(|n| n.message()),
        lines,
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

/// Where the panel sits: below the progress strip, on the right or, while the roast
/// graph has that side, on the left.
fn dodge_hud(
    mut commands: Commands,
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    slots: Res<UiSlots>,
    mut root: Query<(Entity, &mut Node, &ChildOf), With<PanelRoot>>,
) {
    let aside = hud.visible(rig.shown(), false);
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

fn panel_place(aside: bool) -> Node {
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

#[derive(Component)]
struct HintText;

pub struct GamePanelPlugin;

impl Plugin for GamePanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn.after(super::spawn_root))
            .add_systems(Update, (clicks, rebuild, dodge_hud, show_hint));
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
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(MARGIN + 148.0),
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

fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    font: Res<UiFont>,
    root: Query<Entity, With<PanelRoot>>,
    mut play: Query<&mut Node, With<PlayButton>>,
    mut shown: Local<Option<PanelModel>>,
) {
    if !game.is_changed() {
        return;
    }
    let want = panel_model(&game);
    if *shown == want {
        return;
    }
    *shown = want.clone();
    for mut node in &mut play {
        node.display = if want.is_some() {
            Display::None
        } else {
            Display::Flex
        };
    }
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
    if !model.replaced_by.is_empty() {
        line(
            &mut commands,
            FONT_SMALL,
            TEXT_DIM,
            format!("PLACEHOLDER until the {}", model.replaced_by),
        );
    }
    line(&mut commands, FONT_BODY + 1.0, TEXT, model.title);
    if let Some(n) = model.notice {
        line(&mut commands, FONT_BODY - 1.0, ACCENT, n.to_owned());
    }
    for s in model.lines {
        line(&mut commands, FONT_BODY - 1.0, TEXT, s);
    }
    for (i, (label, cmd)) in model.buttons.into_iter().enumerate() {
        let kind = if i == 0 && cmd != GameCommand::ChangeLot {
            ButtonKind::Primary
        } else {
            ButtonKind::Normal
        };
        commands
            .spawn((GameButton(cmd), toggle_button(&font, &label), ChildOf(body)))
            .insert(UiButton(kind));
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

/// A closed station says why when its tab is under the pointer, or for a few seconds
/// after its key (or a request) was refused.
#[allow(clippy::too_many_arguments)]
fn show_hint(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<GameState>,
    mut requests: MessageReader<StationRequest>,
    tabs: Query<(&super::stations::StationTab, &Interaction)>,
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
        .find_map(|(t, _)| station_of(t.0));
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
            let roast = game.stage() == Stage::Roast;
            assert_eq!(m.replaced_by.is_empty(), roast);
            m
        };
        assert_eq!(check(&game).buttons.len(), 2);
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
