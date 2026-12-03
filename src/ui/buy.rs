//! The Buy station's screen (slice task 8): two lot cards on the right, the matching
//! sacks lit on the pallets, and the "carry to hopper" cue. No rules here: everything
//! goes through [`BuyScreen`] (`game/buy.rs`) as [`BuyInput`]s, and the one purchase
//! it gives back is sent as a [`GameCommand`].
//!
//! - Mouse: hovering a sack or a card lights both; clicking either picks the lot; the
//!   card's Buy button buys. Panels hide the sacks behind them, and a press during a
//!   fly-over only lands the camera. (The orbit camera is locked at a station.)
//! - Keys, only at Buy while lots are on sale: Left/Right pick, Enter buys. They are
//!   taken in [`ClaimKeys`], so they neither move the airflow nor start a roast.
//! - Buying shows a short cue; any key or click skips it.
//!
//! With the scenery off there are no sacks; the cards do everything.

use super::game_panel::{PANEL_TOP, WIDTH};
use super::help::HelpOpen;
use super::settings::SettingsOpen;
use super::style::*;
use super::{UiOverlay, UiPointer, UiSlots};
use crate::game::buy::{Glow, SHELF, batch_line, card, lot_of_sack, on_sale};
use crate::game::{BuyInput, BuyScreen, GameCommand, GameState};
use crate::roaster::{CameraMode, CameraRig, ClaimKeys, Station, StationRequest};
use crate::scenery::SackPrint;
use bevy::picking::PickingSystems;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;
use std::collections::HashMap;

/// Height of the carry cue above the bottom of the screen: over the control bar.
const CUE_BOTTOM: f32 = 165.0;
const CUE_WIDTH: f32 = 360.0;

const AT_BUY: CameraMode = CameraMode::Station(Station::Buy);

pub struct BuyPlugin;

impl Plugin for BuyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BuyScreen>()
            .init_resource::<Flying>()
            .add_message::<BuyInput>()
            .add_systems(PreUpdate, sack_pointer.after(PickingSystems::Hover))
            .add_systems(
                Update,
                (
                    (card_pointer, drive).chain().in_set(ClaimKeys),
                    (layout, light_cards, light_sacks).chain(),
                )
                    .chain(),
            );
    }
}

/// Whether a fly-over was on when this frame's input arrived (the camera lands it
/// before the keys reach [`drive`]).
#[derive(Resource, Default)]
struct Flying(bool);

/// The mouse on the sacks. Writes only on change, so scripted inputs (the tour) stand
/// while there is no pointer.
#[allow(clippy::too_many_arguments)]
fn sack_pointer(
    hover: Option<Res<HoverMap>>,
    buttons: Res<ButtonInput<MouseButton>>,
    rig: Option<Res<CameraRig>>,
    screen: Res<BuyScreen>,
    sacks: Query<&SackPrint>,
    nodes: Query<(), With<Node>>,
    mut flying: ResMut<Flying>,
    mut over: Local<Option<usize>>,
    mut out: MessageWriter<BuyInput>,
) {
    flying.0 = rig.is_some_and(|r| r.flying());
    let hits = || hover.iter().flat_map(|h| h.values()).flat_map(|m| m.keys());
    let now = if flying.0 || !screen.open() || hits().any(|e| nodes.contains(*e)) {
        None
    } else {
        hits().find_map(|&e| sacks.get(e).ok().and_then(|s| lot_of_sack(s.0)))
    };
    if *over != now {
        *over = now;
        out.write(BuyInput::HoverSack(now));
    }
    if let Some(lot) = now
        && buttons.just_pressed(MouseButton::Left)
    {
        out.write(BuyInput::Select(lot));
    }
}

/// A lot card.
#[derive(Component, Clone, Copy)]
pub struct Card(pub usize);

/// A card's Buy button.
#[derive(Component, Clone, Copy)]
pub struct BuyButton(pub usize);

/// The "Go to the Buy station" button shown elsewhere while no lot is bought.
#[derive(Component)]
pub struct GoToBuy;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn card_pointer(
    cards: Query<(&Card, &Interaction)>,
    buys: Query<(&BuyButton, &ButtonState, &Interaction)>,
    go: Query<&Interaction, (With<GoToBuy>, Changed<Interaction>)>,
    changed: Query<(), (Changed<Interaction>, Or<(With<Card>, With<BuyButton>)>)>,
    mut ui: ResMut<UiPointer>,
    mut over: Local<Option<usize>>,
    mut out: MessageWriter<BuyInput>,
    mut camera: MessageWriter<StationRequest>,
) {
    if go.iter().any(|i| *i == Interaction::Pressed) {
        ui.press_on_ui = true;
        camera.write(StationRequest(AT_BUY));
    }
    // A card's own button takes the pointer from the card: count both.
    let now = cards
        .iter()
        .map(|(c, i)| (c.0, i))
        .chain(buys.iter().map(|(b, _, i)| (b.0, i)))
        .find(|(_, i)| **i != Interaction::None)
        .map(|(lot, _)| lot);
    if *over != now {
        *over = now;
        out.write(BuyInput::HoverCard(now));
    }
    if changed.is_empty() {
        return;
    }
    for (c, i) in &cards {
        if *i == Interaction::Pressed {
            ui.press_on_ui = true;
            out.write(BuyInput::Select(c.0));
        }
    }
    for (b, state, i) in &buys {
        if *i == Interaction::Pressed && state.enabled {
            ui.press_on_ui = true;
            out.write(BuyInput::Buy(Some(b.0)));
        }
    }
}

/// Takes the station's keys, applies the inputs and sends the purchase.
#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time<Real>>,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    flying: Res<Flying>,
    help: Res<HelpOpen>,
    settings: Res<SettingsOpen>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut inputs: MessageReader<BuyInput>,
    mut screen: ResMut<BuyScreen>,
    mut out: MessageWriter<GameCommand>,
) {
    let at_buy = rig.shown() == AT_BUY;
    // Written through `bypass` so an idle screen is not "changed" every frame.
    let s = screen.bypass_change_detection();
    let seen = |s: &BuyScreen| (s.open(), s.picked(), s.carrying(), [s.glow(0), s.glow(1)]);
    let before = seen(s);
    s.sync(&game, at_buy);
    let mut bought = None;
    let carrying = s.carrying().is_some();
    if carrying || (at_buy && on_sale(&game)) {
        let pressed =
            keys.get_just_pressed().next().is_some() || mouse.get_just_pressed().next().is_some();
        let mut take = |key| {
            let hit = keys.just_pressed(key);
            if hit {
                keys.clear_just_pressed(key);
            }
            hit
        };
        let left = take(KeyCode::ArrowLeft);
        let right = take(KeyCode::ArrowRight);
        let enter = take(KeyCode::Enter) | take(KeyCode::NumpadEnter);
        if carrying {
            if pressed && s.skippable() {
                bought = s.input(BuyInput::Skip);
            }
        } else if !flying.0 && !help.0 && !settings.0 {
            if left {
                s.input(BuyInput::Step(-1));
            }
            if right {
                s.input(BuyInput::Step(1));
            }
            if enter {
                s.input(BuyInput::Buy(None));
            }
        }
    }
    for input in inputs.read() {
        bought = bought.or(s.input(*input));
    }
    bought = bought.or_else(|| s.tick(time.delta_secs().min(0.1)));
    if let Some(cmd) = bought {
        out.write(cmd);
    }
    if before != seen(s) {
        screen.set_changed();
    }
}

/// Which of the screen's panels is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Hidden,
    /// No lot bought yet and the camera is somewhere else.
    Elsewhere,
    /// The cards; `loaded` is the lot already at the roaster.
    Cards { loaded: Option<usize> },
}

pub fn view(game: &GameState, shown: CameraMode) -> View {
    if !on_sale(game) {
        View::Hidden
    } else if shown == AT_BUY {
        View::Cards {
            loaded: game.lot().and_then(|l| lot_of_sack(l.origin)),
        }
    } else if game.lot().is_none() {
        View::Elsewhere
    } else {
        View::Hidden
    }
}

/// The root of whichever panel is up.
#[derive(Component)]
pub struct BuyRoot;

#[derive(Component)]
pub struct CarryCue;

#[derive(Component)]
struct CueFill;

/// Builds and removes the panels as the view and the cue come and go.
#[allow(clippy::too_many_arguments)]
fn layout(
    mut commands: Commands,
    game: Res<GameState>,
    rig: Res<CameraRig>,
    screen: Res<BuyScreen>,
    font: Res<UiFont>,
    slots: Res<UiSlots>,
    overlay: Res<UiOverlay>,
    roots: Query<Entity, With<BuyRoot>>,
    cues: Query<Entity, With<CarryCue>>,
    mut fills: Query<&mut Node, With<CueFill>>,
    mut shown: Local<(View, Option<usize>)>,
) {
    let carry = screen.carrying();
    if let Some((_, done)) = carry {
        for mut n in &mut fills {
            n.width = Val::Percent(done.clamp(0.0, 1.0) * 100.0);
        }
    }
    let want = (view(&game, rig.shown()), carry.map(|c| c.0));
    if *shown == want {
        return;
    }
    if shown.0 != want.0 {
        for e in &roots {
            commands.entity(e).despawn();
        }
        match want.0 {
            View::Hidden => {}
            View::Elsewhere => spawn_elsewhere(&mut commands, &font, slots.top_left),
            View::Cards { loaded } => spawn_cards(&mut commands, &font, slots.top_right, loaded),
        }
    }
    if shown.1 != want.1 {
        for e in &cues {
            commands.entity(e).despawn();
        }
        if let Some(lot) = want.1 {
            spawn_cue(&mut commands, &font, overlay.0, lot);
        }
    }
    *shown = want;
}

fn column(width: f32) -> Node {
    Node {
        width: Val::Px(width),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(7.0),
        ..default()
    }
}

fn root(commands: &mut Commands, slot: Entity, left: bool) -> Entity {
    let (l, r) = if left {
        (Val::Px(0.0), Val::Auto)
    } else {
        (Val::Auto, Val::Px(0.0))
    };
    commands
        .spawn((
            BuyRoot,
            panel(Node {
                position_type: PositionType::Absolute,
                top: Val::Px(PANEL_TOP - MARGIN),
                left: l,
                right: r,
                ..column(WIDTH)
            }),
            ChildOf(slot),
        ))
        .id()
}

fn quit_button(commands: &mut Commands, font: &UiFont, parent: Entity) {
    commands.spawn((
        super::game_panel::GameButton(GameCommand::Quit),
        toggle_button(font, "Quit to demo"),
        ChildOf(parent),
    ));
}

fn spawn_elsewhere(commands: &mut Commands, font: &UiFont, slot: Entity) {
    let body = root(commands, slot, true);
    commands.spawn((
        text(font, FONT_BODY, TEXT, "No coffee bought yet."),
        ChildOf(body),
    ));
    commands
        .spawn((
            GoToBuy,
            toggle_button(font, "Go to the Buy station"),
            ChildOf(body),
        ))
        .insert(UiButton(ButtonKind::Primary));
    quit_button(commands, font, body);
}

fn spawn_cards(commands: &mut Commands, font: &UiFont, slot: Entity, loaded: Option<usize>) {
    let body = root(commands, slot, false);
    let line = |commands: &mut Commands, parent: Entity, size: f32, color: Color, s: String| {
        commands.spawn((text(font, size, color, s), ChildOf(parent)));
    };
    line(
        commands,
        body,
        FONT_BODY + 1.0,
        TEXT,
        "Buy green coffee".into(),
    );
    line(commands, body, FONT_SMALL, TEXT_DIM, batch_line());
    for (i, lot) in SHELF.iter().enumerate() {
        let c = card(lot);
        let id = commands
            .spawn((
                Card(i),
                Button,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(PANEL_BORDER),
                ChildOf(body),
            ))
            .id();
        let head = commands
            .spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(id),
            ))
            .id();
        line(commands, head, FONT_TITLE, TEXT, c.origin.into());
        line(commands, head, FONT_BODY, ACCENT, c.price);
        line(commands, id, FONT_BODY - 1.0, TEXT, c.score);
        line(commands, id, FONT_BODY - 1.0, TEXT, c.beans);
        line(commands, id, FONT_BODY - 2.0, TEXT_DIM, c.roasts.into());
        let label = if loaded == Some(i) {
            format!("Keep {}", lot.origin)
        } else {
            c.buy
        };
        commands.spawn((BuyButton(i), toggle_button(font, &label), ChildOf(id)));
    }
    line(
        commands,
        body,
        FONT_SMALL,
        TEXT_DIM,
        "← → pick · Enter buys".into(),
    );
    quit_button(commands, font, body);
}

fn spawn_cue(commands: &mut Commands, font: &UiFont, overlay: Entity, lot: usize) {
    let row = commands
        .spawn((
            CarryCue,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(CUE_BOTTOM),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(overlay),
        ))
        .id();
    let body = commands
        .spawn((
            panel(Node {
                align_items: AlignItems::Center,
                ..column(CUE_WIDTH)
            }),
            ChildOf(row),
        ))
        .insert(BorderColor::all(ACCENT))
        .id();
    commands.spawn((
        text(
            font,
            FONT_BODY + 1.0,
            TEXT,
            format!("Carrying {} to the hopper…", SHELF[lot].origin),
        ),
        ChildOf(body),
    ));
    commands.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(6.0),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1)),
        ChildOf(body),
        children![(
            CueFill,
            Node {
                width: Val::Percent(0.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(ACCENT),
        )],
    ));
    commands.spawn((
        text(font, FONT_SMALL, TEXT_DIM, "Any key or click skips"),
        ChildOf(body),
    ));
}

/// Cards and their buttons in step with the sacks.
fn light_cards(
    screen: Res<BuyScreen>,
    added: Query<(), Added<Card>>,
    mut cards: Query<(&Card, &mut BorderColor, &mut BackgroundColor)>,
    mut buys: Query<(&BuyButton, &mut ButtonState)>,
) {
    if !screen.is_changed() && added.is_empty() {
        return;
    }
    for (c, mut border, mut bg) in &mut cards {
        let (edge, fill) = match screen.glow(c.0) {
            Glow::Picked => (ACCENT, ACCENT.with_alpha(0.12)),
            Glow::Hover => (
                Color::srgba(1.0, 1.0, 1.0, 0.65),
                Color::srgba(1.0, 1.0, 1.0, 0.07),
            ),
            Glow::Off => (PANEL_BORDER, Color::NONE),
        };
        *border = BorderColor::all(edge);
        bg.0 = fill;
    }
    for (b, mut state) in &mut buys {
        let want = ButtonState {
            lit: screen.picked() == b.0,
            enabled: screen.carrying().is_none(),
        };
        state.set_if_neq(want);
    }
}

/// The sack's own material, kept while it is lit.
#[derive(Component)]
struct Unlit(Handle<StandardMaterial>);

/// One lit copy per print material and glow, so every sack of a lit lot still shares
/// one material and batches as before.
type Lit = HashMap<(AssetId<StandardMaterial>, Glow), Handle<StandardMaterial>>;

fn emissive(glow: Glow) -> LinearRgba {
    match glow {
        Glow::Picked => LinearRgba::rgb(1.5, 0.85, 0.18),
        Glow::Hover => LinearRgba::rgb(0.45, 0.45, 0.45),
        Glow::Off => LinearRgba::BLACK,
    }
}

fn light_sacks(
    mut commands: Commands,
    screen: Res<BuyScreen>,
    added: Query<(), Added<SackPrint>>,
    mut sacks: Query<(
        Entity,
        &SackPrint,
        &mut MeshMaterial3d<StandardMaterial>,
        Option<&Unlit>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lit: Local<Lit>,
) {
    if !screen.is_changed() && added.is_empty() {
        return;
    }
    for (e, print, mut material, unlit) in &mut sacks {
        let Some(lot) = lot_of_sack(print.0) else {
            continue;
        };
        let glow = screen.glow(lot);
        let base = unlit.map_or_else(|| material.0.clone(), |u| u.0.clone());
        let want = if glow == Glow::Off {
            base.clone()
        } else {
            lit.entry((base.id(), glow))
                .or_insert_with(|| {
                    // The print glows with the weave, so it stays readable.
                    let mut copy = materials.get(&base).cloned().unwrap_or_default();
                    copy.emissive = emissive(glow);
                    copy.emissive_texture = copy.base_color_texture.clone();
                    materials.add(copy)
                })
                .clone()
        };
        if material.0 == want {
            continue;
        }
        if glow == Glow::Off {
            commands.entity(e).remove::<Unlit>();
        } else if unlit.is_none() {
            commands.entity(e).insert(Unlit(base));
        }
        material.0 = want;
    }
}

#[cfg(test)]
#[path = "buy_tests.rs"]
mod tests;
