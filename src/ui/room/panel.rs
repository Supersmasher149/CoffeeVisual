//! The day summary panel on the right and the signs over the room's objects: built from
//! [`panel_model`](super::model::panel_model) and the gates, rebuilt only on a change.

use super::model::{RoomPanel, Row, Tone, panel_model};
use super::{RoomPointer, UiPointer, UiSlots, has_the_right, landed};
use crate::game::room::{PLACES, click};
use crate::game::{DayLog, EndDay, GameState, RoomInput, RoomVisit};
use crate::roaster::{CameraRig, Station, framing};
use crate::scenery::places::sign_at;
use crate::ui::UiOverlay;
use crate::ui::game_panel::PANEL_TOP;
use crate::ui::style::*;
use bevy::prelude::*;

pub const WIDTH: f32 = 330.0;
const BODY: f32 = FONT_BODY - 1.0;
const SMALL: f32 = FONT_BODY - 2.0;
const WARN: Color = Color::srgb(1.0, 0.55, 0.45);

/// Height kept free below the panel for the control bar, what the panel needs besides
/// the list, and one batch of the list, in logical pixels.
const BELOW: f32 = 158.0;
const BESIDES: f32 = 257.0;
const ROW: f32 = 36.0;
const MAX_ROWS: usize = 12;

/// How many batches the list shows on a screen this tall.
pub fn rows_for(height: f32) -> usize {
    let free = height - PANEL_TOP - BELOW - BESIDES;
    ((free / ROW).floor().max(3.0) as usize).min(MAX_ROWS)
}

/// Width of a sign's row; the sign is centred in it.
const SIGN_ROW: f32 = 160.0;
const SIGN_HEIGHT: f32 = 30.0;

/// Holds the panel.
#[derive(Component)]
pub struct DayPanel;

/// A panel button and what it sends.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomButton(pub RoomInput);

/// A sign over a station's object.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomSign(pub Station);

/// The row a sign is centred in.
#[derive(Component, Clone, Copy, Debug)]
pub struct SignRow(pub Station);

pub(super) fn add(app: &mut App) {
    app.add_systems(Startup, spawn.after(crate::ui::spawn_root))
        .add_systems(
            Update,
            (
                clicks.before(super::act),
                (rebuild, place_signs, light_signs)
                    .chain()
                    .after(super::show_places),
            ),
        );
}

fn spawn(mut commands: Commands, font: Res<UiFont>, slots: Res<UiSlots>, overlay: Res<UiOverlay>) {
    commands.spawn((
        DayPanel,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(PANEL_TOP - MARGIN),
            right: Val::Px(0.0),
            width: Val::Px(WIDTH),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(slots.top_right),
    ));
    for place in PLACES {
        let row = commands
            .spawn((
                SignRow(place),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(SIGN_ROW),
                    height: Val::Px(SIGN_HEIGHT),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    display: Display::None,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(overlay.0),
            ))
            .id();
        // A dark plate, so the chip reads over bricks and sacks.
        let plate = commands
            .spawn((
                Node {
                    border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                ChildOf(row),
            ))
            .id();
        let label = format!("{} {}", place.index() + 1, place.name());
        commands.spawn((
            RoomSign(place),
            Button,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(PANEL_BORDER),
            ChildOf(plate),
            children![text(&font, FONT_BODY, TEXT, label)],
        ));
    }
}

fn clicks(
    buttons: Query<(&RoomButton, &ButtonState, &Interaction), Changed<Interaction>>,
    signs: Query<(&RoomSign, &Interaction), Changed<Interaction>>,
    pointer: Res<RoomPointer>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<RoomInput>,
) {
    for (button, state, interaction) in &buttons {
        if *interaction == Interaction::Pressed {
            ui.press_on_ui = true;
            if state.enabled {
                out.write(button.0);
            }
        }
    }
    for (sign, interaction) in &signs {
        if *interaction == Interaction::Pressed {
            ui.press_on_ui = true;
            if pointer.ready {
                // A closed station's sign too: the game says why.
                out.write(RoomInput::Go(sign.0));
            }
        }
    }
}

/// The screen in logical pixels.
fn view(overlay: &UiOverlay, computed: &Query<&ComputedNode>) -> Vec2 {
    computed
        .get(overlay.0)
        .ok()
        .filter(|c| c.size().x > 1.0)
        .map_or(Vec2::new(1280.0, 720.0), |c| {
            (c.size() * c.inverse_scale_factor()).round()
        })
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    log: Res<DayLog>,
    end: Res<EndDay>,
    visit: Res<RoomVisit>,
    rig: Res<CameraRig>,
    font: Res<UiFont>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    root: Query<Entity, With<DayPanel>>,
    mut shown: Local<Option<RoomPanel>>,
) {
    let want = (rig.enabled && has_the_right(&game, rig.shown())).then(|| {
        let rows = rows_for(view(&overlay, &computed).y);
        panel_model(&game, &log, &end, &visit, rows)
    });
    if *shown == want {
        return;
    }
    let Ok(root) = root.single() else { return };
    shown.clone_from(&want);
    commands.entity(root).despawn_children();
    let Some(model) = want else { return };
    Builder {
        commands: &mut commands,
        font: &font,
    }
    .panel(root, &model);
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    font: &'a UiFont,
}

/// Room for text in the panel.
const TEXT_WIDTH: f32 = WIDTH - 2.0 * (PAD + 1.0);

impl Builder<'_, '_, '_> {
    /// A single line that never wraps.
    fn line(&mut self, parent: Entity, size: f32, colour: Color, s: &str) {
        self.commands.spawn((
            text(self.font, size, colour, s),
            TextLayout::new_with_no_wrap(),
            ChildOf(parent),
        ));
    }

    fn para(&mut self, parent: Entity, size: f32, colour: Color, s: &str) {
        self.commands.spawn((
            text(self.font, size, colour, s),
            Node {
                width: Val::Px(TEXT_WIDTH),
                ..default()
            },
            ChildOf(parent),
        ));
    }

    fn column(&mut self, parent: Entity, gap: f32) -> Entity {
        self.commands
            .spawn((
                Node {
                    width: Val::Px(TEXT_WIDTH),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(gap),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(parent),
            ))
            .id()
    }

    /// Two texts at the ends of a line.
    fn pair(&mut self, parent: Entity, size: f32, left: (&str, Color), right: (&str, Color)) {
        let row = self
            .commands
            .spawn((
                Node {
                    width: Val::Px(TEXT_WIDTH),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(parent),
            ))
            .id();
        for (s, colour) in [left, right] {
            if !s.is_empty() {
                self.line(row, size, colour, s);
            }
        }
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

    fn row(&mut self, parent: Entity, row: &Row) {
        let block = self.column(parent, 0.0);
        let (score, verdict) = match row.tone {
            Tone::Clean => (ACCENT, DONE),
            Tone::Defect => (ACCENT, WARN),
            Tone::Scrapped => (WARN, WARN),
        };
        self.pair(block, BODY, (&row.name, TEXT), (&row.score, score));
        self.pair(
            block,
            SMALL,
            (&row.weights, TEXT_DIM),
            (row.verdict, verdict),
        );
    }

    fn panel(&mut self, root: Entity, model: &RoomPanel) {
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
        self.line(body, FONT_BODY + 1.0, TEXT, &model.title);
        if let Some(empty) = &model.empty {
            self.para(body, BODY, TEXT_DIM, empty);
        }
        if !model.rows.is_empty() {
            let list = self.column(body, 5.0);
            for row in &model.rows {
                self.row(list, row);
            }
            if let Some(earlier) = &model.earlier {
                self.line(list, SMALL, TEXT_DIM, earlier);
            }
        }
        if !model.totals.is_empty() {
            self.rule(body);
            let totals = self.column(body, 2.0);
            for s in &model.totals {
                self.line(totals, BODY, TEXT, s);
            }
        }
        self.rule(body);
        if let Some(note) = &model.note {
            self.para(body, SMALL, ACCENT, note);
        }
        let buttons = self
            .commands
            .spawn((
                Node {
                    column_gap: Val::Px(GAP),
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(body),
            ))
            .id();
        self.commands
            .spawn((
                RoomButton(RoomInput::Back),
                toggle_button(self.font, &model.back),
                ChildOf(buttons),
            ))
            .insert(UiButton(ButtonKind::Primary));
        let (label, kind) = if model.asking {
            ("Sure? (E)", ButtonKind::Danger)
        } else {
            ("End day (E)", ButtonKind::Normal)
        };
        self.commands
            .spawn((
                RoomButton(RoomInput::EndDay),
                toggle_button(self.font, label),
                ChildOf(buttons),
            ))
            .insert((
                UiButton(kind),
                ButtonState {
                    lit: false,
                    enabled: model.can_end,
                },
            ));
    }
}

/// The signs stand over their objects in the settled Room view.
fn place_signs(
    game: Res<GameState>,
    rig: Res<CameraRig>,
    overlay: Res<UiOverlay>,
    computed: Query<&ComputedNode>,
    mut rows: Query<(&SignRow, &mut Node)>,
) {
    let up = landed(&game, &rig);
    let view = view(&overlay, &computed);
    for (row, mut node) in &mut rows {
        let display = if up { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        if !up {
            continue;
        }
        let at = framing(Station::Room).on_screen(sign_at(row.0), view)
            - Vec2::new(SIGN_ROW, SIGN_HEIGHT) / 2.0;
        let (left, top) = (Val::Px(at.x.round()), Val::Px(at.y.round()));
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
    }
}

/// A sign is lit with its object, and grey (but readable: its hint says why) while its
/// station is closed.
fn light_signs(
    game: Res<GameState>,
    hover: Res<super::RoomHover>,
    mut signs: Query<(&RoomSign, &mut BackgroundColor, &mut BorderColor, &Children)>,
    mut texts: Query<&mut TextColor>,
) {
    if !game.is_changed() && !hover.is_changed() {
        return;
    }
    for (sign, mut bg, mut border, children) in &mut signs {
        let open = click(&game, sign.0).is_ok();
        let lit = hover.0 == Some(sign.0);
        let (fill, edge, words) = match (lit, open) {
            (true, true) => (ACCENT.with_alpha(0.32), ACCENT, TEXT),
            (true, false) => (Color::srgba(1.0, 1.0, 1.0, 0.07), TEXT_DIM, TEXT_DIM),
            (false, true) => (Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.35), TEXT),
            (false, false) => (Color::NONE, PANEL_BORDER, TEXT_DIM),
        };
        bg.0 = fill;
        *border = BorderColor::all(edge);
        for child in children.iter() {
            if let Ok(mut colour) = texts.get_mut(child) {
                colour.0 = words;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taller_screens_list_more() {
        assert!(rows_for(720.0) >= 4, "{}", rows_for(720.0));
        assert!(rows_for(1080.0) > rows_for(720.0));
        assert_eq!(rows_for(4000.0), MAX_ROWS);
        assert_eq!(rows_for(100.0), 3);
    }

    #[test]
    fn the_end_day_key_is_free() {
        use crate::roaster::{CameraView, DIAL_KEYS, PART_KEYS, PAUSE_KEY, SPEED_KEYS, Station};
        let taken: Vec<KeyCode> = PART_KEYS
            .iter()
            .chain(DIAL_KEYS.iter())
            .map(|(k, _)| *k)
            .chain(CameraView::ALL.into_iter().map(CameraView::key))
            .chain(Station::ALL.into_iter().map(Station::key))
            .chain([PAUSE_KEY, SPEED_KEYS.0, SPEED_KEYS.1, crate::ui::hud::KEY])
            .chain([crate::ui::result::CHANGE_LOT_KEY])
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
        assert!(!taken.contains(&crate::ui::room::END_DAY_KEY));
    }
}
