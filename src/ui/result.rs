//! The result card (slice task 11 of `docs/game-design.md` 6.1) on screen. At the
//! Cupping station it takes the middle of the view (the control bar, which has nothing
//! to do then, makes way); at any other camera it is a small card on the right. Its
//! text and the rules for its keys are `game/result.rs`; the graph is the roast HUD's.
//!
//! `Enter` roasts the same lot again, [`CHANGE_LOT_KEY`] changes lot. Both, and the
//! buttons, only act at the result, a moment after the card has come up.

use super::controlbar::BarPanel;
use super::cupping::cup_dot;
use super::game_panel::{GameButton, HINT_TOP, HintRow, WIDTH, dodge_hud, panel_place};
use super::help::HelpOpen;
use super::hud;
use super::settings::SettingsOpen;
use super::style::*;
use super::{UiOverlay, UiPointer, UiSlots};
use crate::game::cupping::brew_colour;
use crate::game::quality::GOOD_ENOUGH;
use crate::game::result::{Part, colour_points};
use crate::game::{CardGate, GameCommand, GameState, ResultAction, ResultCard, Stage, result_card};
use crate::roaster::{CameraMode, CameraRig, ClaimKeys, Station, StationRequest};
use bevy::prelude::*;

/// Another lot (the "other" one); every other letter near it is taken.
pub const CHANGE_LOT_KEY: KeyCode = KeyCode::KeyO;
/// The card's keys. `Enter` is claimed at the result, so it never also starts a roast.
pub const KEYS: [(KeyCode, ResultAction); 3] = [
    (KeyCode::Enter, ResultAction::RoastAgain),
    (KeyCode::NumpadEnter, ResultAction::RoastAgain),
    (CHANGE_LOT_KEY, ResultAction::ChangeLot),
];

/// Top of the full card: under the station tabs.
const TOP: f32 = MARGIN + 160.0;
/// While the full card is up the closed-station hint sits this far above the bottom
/// edge, where the control bar was.
const HINT_FROM_BOTTOM: f32 = 52.0;
const MAX_WIDTH: f32 = 1240.0;
const PADDING: f32 = 10.0;
const COLUMN_GAP: f32 = 16.0;
const SCORE_COLUMN: f32 = 310.0;
const FACTS_COLUMN: f32 = 380.0;
/// Room for text on the small card.
const AWAY_TEXT: f32 = WIDTH - 2.0 * (PAD + 1.0);
const GRAPH_HEIGHT: f32 = 228.0;
/// The advice is the largest text on the card.
pub const ADVICE_SIZE: f32 = 22.0;
const SCORE_SIZE: f32 = 21.0;
const BODY: f32 = FONT_BODY - 1.0;
const SMALL: f32 = FONT_SMALL;
const WARN: Color = Color::srgb(1.0, 0.55, 0.45);

/// Holds the full card.
#[derive(Component)]
pub(super) struct CardRoot;

/// Holds the small card shown away from the tray.
#[derive(Component)]
pub(super) struct AwayRoot;

/// A card button and what it asks for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultButton(pub ResultAction);

/// "Show the card": back to the tray.
#[derive(Component)]
struct ShowButton;

pub struct ResultPlugin;

impl Plugin for ResultPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CardGate>()
            .add_message::<ResultAction>()
            .add_systems(Startup, spawn.after(super::spawn_root))
            // Before the roast cycle reads Enter.
            .add_systems(Update, (follow, keys).chain().in_set(ClaimKeys))
            .add_systems(
                Update,
                (clicks, act, rebuild, arm_buttons, dodge_hud::<AwayRoot>)
                    .chain()
                    .after(ClaimKeys),
            )
            .add_systems(Update, make_way);
    }
}

fn spawn(mut commands: Commands, slots: Res<UiSlots>, rig: Res<CameraRig>) {
    if !rig.enabled {
        return;
    }
    commands.spawn((
        CardRoot,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(TOP - MARGIN),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(slots.top_centre),
    ));
    commands.spawn((
        AwayRoot,
        panel_place(false),
        Pickable::IGNORE,
        ChildOf(slots.top_right),
    ));
}

/// Whether the full card is what the camera is looking at (or flying to).
fn in_full(game: &GameState, rig: &CameraRig) -> bool {
    game.playing()
        && game.stage() == Stage::Result
        && rig.shown() == CameraMode::Station(Station::Cupping)
}

fn follow(
    time: Res<Time<Real>>,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    help: Res<HelpOpen>,
    settings: Res<SettingsOpen>,
    mut gate: ResMut<CardGate>,
) {
    let settled = !rig.flying() && !help.0 && !settings.0;
    let mut next = *gate;
    next.follow(&game, time.delta_secs().min(0.1), settled);
    gate.set_if_neq(next);
}

#[allow(clippy::too_many_arguments)]
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    help: Res<HelpOpen>,
    settings: Res<SettingsOpen>,
    mut was_flying: Local<bool>,
    mut gate: ResMut<CardGate>,
    mut out: MessageWriter<GameCommand>,
) {
    // The key that lands a fly-over does nothing else.
    let flying = std::mem::replace(&mut *was_flying, rig.flying()) || rig.flying();
    if !game.playing() || game.stage() != Stage::Result {
        return;
    }
    let ignored = flying || help.0 || settings.0;
    for (key, action) in KEYS {
        if !keys.just_pressed(key) {
            continue;
        }
        keys.clear_just_pressed(key);
        if let Some(command) = gate.key(action, &game, ignored) {
            out.write(command);
        }
    }
}

fn clicks(
    buttons: Query<(&ResultButton, &Interaction), Changed<Interaction>>,
    show: Query<&Interaction, (With<ShowButton>, Changed<Interaction>)>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<ResultAction>,
    mut camera: MessageWriter<StationRequest>,
) {
    for (button, interaction) in &buttons {
        if *interaction == Interaction::Pressed {
            ui.press_on_ui = true;
            out.write(button.0);
        }
    }
    if show.iter().any(|i| *i == Interaction::Pressed) {
        ui.press_on_ui = true;
        camera.write(StationRequest(CameraMode::Station(Station::Cupping)));
    }
}

fn act(
    mut actions: MessageReader<ResultAction>,
    game: Res<GameState>,
    mut gate: ResMut<CardGate>,
    mut out: MessageWriter<GameCommand>,
) {
    for action in actions.read() {
        let mut next = *gate;
        let command = next.press(*action, &game);
        gate.set_if_neq(next);
        if let Some(command) = command {
            out.write(command);
        }
    }
}

/// The buttons are greyed until the card takes them.
fn arm_buttons(gate: Res<CardGate>, mut buttons: Query<&mut ButtonState, With<ResultButton>>) {
    for mut state in &mut buttons {
        if state.enabled != gate.armed() {
            state.enabled = gate.armed();
        }
    }
}

/// The control bar gives the full card its room, and the closed-station hint moves
/// down to where the bar was.
fn make_way(
    game: Res<GameState>,
    rig: Res<CameraRig>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    mut bar: Query<&mut Node, (With<BarPanel>, Without<HintRow>)>,
    mut hint: Query<&mut Node, With<HintRow>>,
) {
    let full = in_full(&game, &rig);
    let display = if full { Display::None } else { Display::Flex };
    for mut node in &mut bar {
        if node.display != display {
            node.display = display;
        }
    }
    let height = computed
        .get(overlay.0)
        .map_or(720.0, |c| c.size().y * c.inverse_scale_factor());
    // The row hangs in the top-centre slot, which starts a margin down.
    let top = Val::Px(if full {
        (height - HINT_FROM_BOTTOM - MARGIN).round()
    } else {
        HINT_TOP
    });
    for mut node in &mut hint {
        if node.top != top {
            node.top = top;
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
struct Key {
    full: bool,
    /// The screen in logical pixels, and physical pixels per logical one.
    view: Vec2,
    scale: f32,
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    font: Res<UiFont>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    mut images: ResMut<Assets<Image>>,
    full_root: Query<Entity, With<CardRoot>>,
    away_root: Query<Entity, With<AwayRoot>>,
    mut shown: Local<Option<Key>>,
) {
    let (view, scale) = computed
        .get(overlay.0)
        .ok()
        .filter(|c| c.size().x > 1.0)
        .map_or((Vec2::new(1280.0, 720.0), 1.0), |c| {
            (
                (c.size() * c.inverse_scale_factor()).round(),
                1.0 / c.inverse_scale_factor(),
            )
        });
    let key = Key {
        full: in_full(&game, &rig),
        view,
        scale,
    };
    if !game.is_changed() && *shown == Some(key) {
        return;
    }
    let (Ok(full_root), Ok(away_root)) = (full_root.single(), away_root.single()) else {
        return;
    };
    // Nothing to take down or put up: every stage but the result.
    let card = result_card(&game);
    if card.is_none() && shown.is_none() {
        return;
    }
    commands.entity(full_root).despawn_children();
    commands.entity(away_root).despawn_children();
    let Some(card) = card else {
        *shown = None;
        return;
    };
    *shown = Some(key);
    let mut b = Builder {
        commands: &mut commands,
        font: &font,
    };
    if key.full {
        b.full(full_root, &card, view, scale, &mut images);
    } else {
        b.away(away_root, &card);
    }
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    font: &'a UiFont,
}

impl Builder<'_, '_, '_> {
    /// A single line: it takes the room its words need and never wraps.
    fn line(&mut self, parent: Entity, size: f32, colour: Color, s: &str) {
        self.commands.spawn((
            text(self.font, size, colour, s),
            TextLayout::new_with_no_wrap(),
            ChildOf(parent),
        ));
    }

    /// Text that wraps at `width`. The width is stated in pixels, or the layout sizes
    /// the column around it for the text wrapped word by word.
    fn para(&mut self, parent: Entity, width: f32, size: f32, colour: Color, s: &str) {
        self.commands.spawn((
            text(self.font, size, colour, s),
            Node {
                width: Val::Px(width),
                ..default()
            },
            ChildOf(parent),
        ));
    }

    fn node(&mut self, parent: Entity, node: Node) -> Entity {
        self.commands
            .spawn((node, Pickable::IGNORE, ChildOf(parent)))
            .id()
    }

    fn column(&mut self, parent: Entity, width: f32, gap: f32) -> Entity {
        self.node(
            parent,
            Node {
                width: Val::Px(width),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(gap),
                ..default()
            },
        )
    }

    fn row(&mut self, parent: Entity, gap: f32) -> Entity {
        self.node(
            parent,
            Node {
                column_gap: Val::Px(gap),
                align_items: AlignItems::Center,
                ..default()
            },
        )
    }

    fn button(&mut self, parent: Entity, label: &str, kind: ButtonKind, what: impl Component) {
        self.commands
            .spawn((what, toggle_button(self.font, label), ChildOf(parent)))
            .insert(UiButton(kind));
    }

    fn action(&mut self, parent: Entity, label: &str, kind: ButtonKind, action: ResultAction) {
        self.commands
            .spawn((
                ResultButton(action),
                toggle_button(self.font, label),
                ChildOf(parent),
            ))
            .insert((
                UiButton(kind),
                ButtonState {
                    lit: false,
                    enabled: false,
                },
            ));
    }

    /// The headline: what to change next time.
    fn advice(&mut self, parent: Entity, advice: &str, size: f32, width: f32) {
        // Inside the bar on the left and the padding.
        let text_width = width - 24.0;
        let block = self
            .commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                    border: UiRect::left(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(ACCENT.with_alpha(0.12)),
                BorderColor::all(ACCENT),
                Pickable::IGNORE,
                ChildOf(parent),
            ))
            .id();
        self.para(block, text_width, SMALL, ACCENT, "WHAT TO CHANGE NEXT TIME");
        self.para(block, text_width, size, TEXT, advice);
    }

    fn rule(&mut self, parent: Entity) {
        self.commands.spawn((
            Node {
                height: Val::Px(1.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
            Pickable::IGNORE,
            ChildOf(parent),
        ));
    }

    fn full(
        &mut self,
        root: Entity,
        card: &ResultCard,
        view: Vec2,
        scale: f32,
        images: &mut Assets<Image>,
    ) {
        let width = (view.x - 4.0 * MARGIN).min(MAX_WIDTH);
        let body = self
            .commands
            .spawn((
                panel(Node {
                    width: Val::Px(width),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    ..default()
                }),
                ChildOf(root),
            ))
            .insert((
                Node {
                    width: Val::Px(width),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    padding: UiRect::all(Val::Px(PADDING)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(RADIUS)),
                    ..default()
                },
                // Denser than other panels: it covers the tray.
                BackgroundColor(PANEL_BG.with_alpha(0.97)),
            ))
            .id();

        let header = self.node(
            body,
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Baseline,
                column_gap: Val::Px(16.0),
                ..default()
            },
        );
        self.line(header, FONT_TITLE, TEXT, &card.title);
        self.line(header, BODY, TEXT_DIM, &card.ended);
        self.advice(
            body,
            &card.advice,
            ADVICE_SIZE,
            width - 2.0 * (PADDING + 1.0),
        );

        let columns = self.node(
            body,
            Node {
                column_gap: Val::Px(COLUMN_GAP),
                align_items: AlignItems::FlexStart,
                ..default()
            },
        );
        let graph_width =
            (width - 2.0 * (PADDING + 1.0 + COLUMN_GAP) - SCORE_COLUMN - FACTS_COLUMN)
                .max(260.0)
                .floor();
        self.score_column(columns, card);
        self.graph_column(columns, card, graph_width, scale, images);
        self.facts_column(columns, card);

        self.rule(body);
        let buttons = self.row(body, 10.0);
        self.action(
            buttons,
            "Roast again  (Enter)",
            ButtonKind::Primary,
            ResultAction::RoastAgain,
        );
        self.action(
            buttons,
            "Change lot  (O)",
            ButtonKind::Normal,
            ResultAction::ChangeLot,
        );
        self.node(
            buttons,
            Node {
                flex_grow: 1.0,
                ..default()
            },
        );
        self.button(
            buttons,
            "Quit to demo",
            ButtonKind::Normal,
            GameButton(GameCommand::Quit),
        );
    }

    fn score_column(&mut self, parent: Entity, card: &ResultCard) {
        let column = self.column(parent, SCORE_COLUMN, 6.0);
        let row = self.row(column, 10.0);
        self.line(row, SCORE_SIZE, ACCENT, &card.score);
        let words = self.column(row, SCORE_COLUMN - 90.0, 0.0);
        self.para(words, SCORE_COLUMN - 90.0, BODY, TEXT, "Cup score");
        self.para(words, SCORE_COLUMN - 90.0, SMALL, TEXT_DIM, &card.green);
        if let Some(previous) = &card.previous {
            self.para(column, SCORE_COLUMN, SMALL, DONE, previous);
        }
        self.para(column, SCORE_COLUMN, BODY, TEXT, &card.quality);
        for part in &card.parts {
            self.part(column, part);
        }
    }

    /// Name, bar and percentage, with the measurement under it.
    fn part(&mut self, parent: Entity, part: &Part) {
        let block = self.column(parent, SCORE_COLUMN, 0.0);
        let row = self.row(block, 8.0);
        let name = self.column(row, 156.0, 0.0);
        self.line(name, BODY, TEXT, part.label);
        let bar = self
            .commands
            .spawn((
                Node {
                    flex_grow: 1.0,
                    height: Val::Px(7.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)),
                Pickable::IGNORE,
                ChildOf(row),
            ))
            .id();
        let colour = if part.value >= GOOD_ENOUGH {
            DONE
        } else {
            ACCENT
        };
        self.commands.spawn((
            Node {
                width: Val::Percent(part.value.clamp(0.0, 1.0) * 100.0),
                ..default()
            },
            BackgroundColor(colour),
            Pickable::IGNORE,
            ChildOf(bar),
        ));
        let percent = self.node(
            row,
            Node {
                width: Val::Px(36.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
        );
        self.line(percent, BODY, TEXT, &format!("{:.0}%", part.value * 100.0));
        if let Some(detail) = &part.detail {
            self.para(block, SCORE_COLUMN, SMALL, TEXT_DIM, detail);
        }
    }

    fn graph_column(
        &mut self,
        parent: Entity,
        card: &ResultCard,
        width: f32,
        scale: f32,
        images: &mut Assets<Image>,
    ) {
        let column = self.column(parent, width, 5.0);
        let legend = self.row(column, 12.0);
        for (name, colour) in ["BT solid", "ET dashed", "RoR below", "target dotted"]
            .into_iter()
            .zip(hud::line_colours())
        {
            self.line(legend, SMALL, colour.with_alpha(1.0), name);
        }
        let size = Vec2::new(width, GRAPH_HEIGHT);
        let (image, labels) = hud::card_graph(size, scale, &card.lot, &card.curve);
        let area = self.node(
            column,
            Node {
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                ..default()
            },
        );
        self.commands.spawn((
            ImageNode::new(images.add(image)).with_mode(NodeImageMode::Stretch),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(area),
        ));
        for (at, s, colour) in labels {
            self.commands.spawn((
                text(self.font, hud::LABEL_SIZE, colour, s),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(at.x),
                    top: Val::Px(at.y),
                    ..default()
                },
                ChildOf(area),
            ));
        }
        self.para(column, width, BODY, TEXT, &card.development);
    }

    fn facts_column(&mut self, parent: Entity, card: &ResultCard) {
        let column = self.column(parent, FACTS_COLUMN, 2.0);
        let cups = self.row(column, 16.0);
        for (caption, progress) in [("Your cup", card.colour), ("Target", card.target_colour)] {
            let pair = self.row(cups, 6.0);
            self.commands
                .spawn((cup_dot(20.0, Some(brew_colour(progress))), ChildOf(pair)));
            let caption = format!("{caption}: colour {:.0}", colour_points(progress));
            self.line(pair, SMALL, TEXT, &caption);
        }
        for s in &card.weights {
            self.para(column, FACTS_COLUMN, BODY, TEXT, s);
        }
        self.para(column, FACTS_COLUMN, BODY, TEXT, &card.bags);
        self.rule(column);
        self.para(column, FACTS_COLUMN, BODY, TEXT, &card.notes);
        // A roast with everything wrong has five of them: smaller, so the card still fits.
        let size = if card.defects.len() > 4 { SMALL } else { BODY };
        for d in &card.defects {
            let colour = if card.clean { DONE } else { WARN };
            self.para(column, FACTS_COLUMN, size, colour, d);
        }
    }

    /// Away from the tray: the verdict in brief, and the same ways on.
    fn away(&mut self, root: Entity, card: &ResultCard) {
        let body = self
            .commands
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
        self.para(body, AWAY_TEXT, FONT_BODY + 1.0, TEXT, &card.title);
        self.para(
            body,
            AWAY_TEXT,
            BODY,
            TEXT,
            &format!("Cup score {}", card.score),
        );
        self.advice(body, &card.advice, FONT_BODY + 2.0, AWAY_TEXT);
        self.button(body, "Show the card  (4)", ButtonKind::Normal, ShowButton);
        self.action(
            body,
            "Roast again  (Enter)",
            ButtonKind::Primary,
            ResultAction::RoastAgain,
        );
        self.action(
            body,
            "Change lot  (O)",
            ButtonKind::Normal,
            ResultAction::ChangeLot,
        );
        self.button(
            body,
            "Quit to demo",
            ButtonKind::Normal,
            GameButton(GameCommand::Quit),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_advice_is_the_largest_text_on_the_card() {
        for other in [SCORE_SIZE, FONT_TITLE, BODY, SMALL, hud::LABEL_SIZE] {
            assert!(ADVICE_SIZE > other, "{other}");
        }
    }

    /// The card's keys are free: nothing else that is bound uses the new one.
    #[test]
    fn the_change_lot_key_is_free() {
        use crate::roaster::{CameraView, DIAL_KEYS, PART_KEYS, PAUSE_KEY, SPEED_KEYS, Station};
        let taken: Vec<KeyCode> = PART_KEYS
            .iter()
            .chain(DIAL_KEYS.iter())
            .map(|(k, _)| *k)
            .chain(CameraView::ALL.into_iter().map(CameraView::key))
            .chain(Station::ALL.into_iter().map(Station::key))
            .chain([PAUSE_KEY, SPEED_KEYS.0, SPEED_KEYS.1, hud::KEY])
            .chain([
                KeyCode::KeyH,
                KeyCode::KeyS,
                KeyCode::KeyP,
                KeyCode::Tab,
                KeyCode::Space,
                KeyCode::Backspace,
                KeyCode::Escape,
                KeyCode::Enter,
                KeyCode::F3,
            ])
            .collect();
        assert!(!taken.contains(&CHANGE_LOT_KEY));
    }
}
