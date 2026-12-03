//! The panel's UI: built from [`panel_model`](super::model::panel_model), rebuilt only
//! when that changes. It sits on the right under the progress strip; while the camera
//! is away from the tray it is a small card that steps aside for the roast graph.

use super::model::{AWAY, CupPanel, Part, Revealed, Swatch, View, panel_model};
use crate::game::{CupAction, GameCommand, GameState, Tasting};
use crate::roaster::CameraRig;
use crate::ui::game_panel::{GameButton, PANEL_TOP};
use crate::ui::hud::RoastHud;
use crate::ui::style::*;
use crate::ui::{UiPointer, UiSlots};
use bevy::prelude::*;

/// Width of the panel on a screen `view` logical pixels wide: room for long lines, but
/// clear of the tray in the middle of the Cupping framing.
pub fn width(view: f32) -> f32 {
    (view * 0.28).clamp(360.0, 470.0).round()
}

const SMALL: f32 = FONT_BODY - 2.0;
const BODY: f32 = FONT_BODY - 1.0;
const WARN: Color = Color::srgb(1.0, 0.55, 0.45);

/// Holds the panel.
#[derive(Component)]
pub struct CupPanelRoot;

/// A panel button and what it sends.
#[derive(Component, Clone, Copy, Debug)]
pub struct CupButton(pub CupAction);

pub(super) fn add(app: &mut App) {
    app.add_systems(Startup, spawn.after(crate::ui::spawn_root))
        .add_systems(Update, (clicks, (rebuild, place).chain().after(super::act)));
}

fn spawn(mut commands: Commands, slots: Res<UiSlots>) {
    commands.spawn((
        CupPanelRoot,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(PANEL_TOP - MARGIN),
            right: Val::Px(0.0),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(slots.top_right),
    ));
}

/// Sizes the panel to the screen, and moves the small away card left of the roast graph.
fn place(
    hud: Res<RoastHud>,
    rig: Res<CameraRig>,
    slots: Res<UiSlots>,
    mut commands: Commands,
    cameras: Query<&Camera, With<bevy::ui::IsDefaultUiCamera>>,
    windows: Query<&Window>,
    mut root: Query<(Entity, &mut Node, &ChildOf), With<CupPanelRoot>>,
) {
    let view = cameras
        .iter()
        .find_map(Camera::logical_viewport_size)
        .or_else(|| windows.iter().next().map(|w| w.size()))
        .map_or(1280.0, |s| s.x);
    let aside = hud.visible(rig.shown(), false);
    for (entity, mut node, parent) in &mut root {
        let slot = if aside {
            slots.top_left
        } else {
            slots.top_right
        };
        if parent.parent() != slot {
            commands.entity(entity).insert(ChildOf(slot));
        }
        let (left, right) = if aside {
            (Val::Px(0.0), Val::Auto)
        } else {
            (Val::Auto, Val::Px(0.0))
        };
        let want = Val::Px(width(view));
        if node.width != want || node.left != left {
            node.width = want;
            node.left = left;
            node.right = right;
        }
    }
}

fn clicks(
    buttons: Query<(&CupButton, &ButtonState, &Interaction), Changed<Interaction>>,
    mut ui: ResMut<UiPointer>,
    mut out: MessageWriter<CupAction>,
) {
    for (button, state, interaction) in &buttons {
        if *interaction == Interaction::Pressed {
            ui.press_on_ui = true;
            if state.enabled {
                out.write(button.0);
            }
        }
    }
}

fn rebuild(
    mut commands: Commands,
    game: Res<GameState>,
    tasting: Res<Tasting>,
    rig: Res<CameraRig>,
    font: Res<UiFont>,
    root: Query<Entity, With<CupPanelRoot>>,
    mut shown: Local<Option<CupPanel>>,
) {
    // The camera moves every frame of a flight; the model only changes with its target.
    let want = panel_model(&game, &tasting, rig.shown());
    if *shown == want {
        return;
    }
    shown.clone_from(&want);
    let Ok(root) = root.single() else { return };
    commands.entity(root).despawn_children();
    let Some(model) = want else { return };
    let body = commands
        .spawn((
            panel(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            }),
            ChildOf(root),
        ))
        .id();
    let mut b = Builder {
        commands: &mut commands,
        font: &font,
        body,
    };
    b.line(FONT_BODY + 1.0, TEXT, &model.title);
    if !model.swatches.is_empty() {
        b.swatches(&model.swatches);
    }
    match &model.view {
        View::Away => {
            b.line(BODY, TEXT, AWAY);
            b.quit();
        }
        View::Taste {
            chips,
            prompt,
            can_reveal,
        } => {
            let row = b.row(4.0);
            for (cup, chip) in chips.iter().enumerate() {
                b.chip(row, cup, chip.label, chip.colour, chip.picked);
            }
            b.line(BODY, TEXT, prompt);
            b.commands
                .spawn((
                    CupButton(CupAction::Reveal),
                    toggle_button(b.font, "Reveal the score  (Enter)"),
                    ChildOf(b.body),
                ))
                .insert((
                    UiButton(ButtonKind::Primary),
                    ButtonState {
                        lit: false,
                        enabled: *can_reveal,
                    },
                ));
            b.quit();
        }
        View::Result(r) => b.revealed(r),
    }
}

fn srgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

/// A round cup seen from above: the brew, or empty.
fn cup_dot(size: f32, colour: Option<[f32; 3]>) -> impl Bundle {
    (
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(size)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(colour.map_or(Color::NONE, srgb)),
        BorderColor::all(Color::srgb(0.82, 0.80, 0.74)),
        Pickable::IGNORE,
    )
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    font: &'a UiFont,
    body: Entity,
}

impl Builder<'_, '_, '_> {
    fn line(&mut self, size: f32, colour: Color, s: &str) {
        self.commands
            .spawn((text(self.font, size, colour, s), ChildOf(self.body)));
    }

    fn row(&mut self, gap: f32) -> Entity {
        self.commands
            .spawn((
                Node {
                    column_gap: Val::Px(gap),
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(self.body),
            ))
            .id()
    }

    fn swatches(&mut self, swatches: &[Swatch]) {
        let row = self.row(14.0);
        for s in swatches {
            self.commands.spawn((
                Node {
                    column_gap: Val::Px(6.0),
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(row),
                children![
                    cup_dot(26.0, Some(s.colour)),
                    text(self.font, SMALL, TEXT, s.caption.clone()),
                ],
            ));
        }
    }

    fn chip(
        &mut self,
        row: Entity,
        cup: usize,
        label: &str,
        colour: Option<[f32; 3]>,
        picked: bool,
    ) {
        self.commands.spawn((
            CupButton(CupAction::Pick(cup)),
            Button,
            UiButton(ButtonKind::Normal),
            ButtonState {
                lit: picked,
                enabled: true,
            },
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                padding: UiRect::axes(Val::Px(0.0), Val::Px(5.0)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(3.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
            ChildOf(row),
            children![
                cup_dot(24.0, colour),
                (ButtonLabel, text(self.font, FONT_SMALL, TEXT, label)),
            ],
        ));
    }

    fn revealed(&mut self, r: &Revealed) {
        let row = self.row(10.0);
        self.commands.spawn((
            text(self.font, FONT_TITLE + 14.0, ACCENT, r.score.clone()),
            ChildOf(row),
        ));
        self.commands.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(row),
            children![
                text(self.font, BODY, TEXT, "Cup score"),
                text(self.font, SMALL, TEXT_DIM, r.green.clone()),
            ],
        ));
        self.line(BODY, TEXT, &r.quality);
        for part in &r.parts {
            self.part(part);
        }
        self.commands
            .spawn((separator_across(), ChildOf(self.body)));
        self.line(BODY, TEXT, &r.notes);
        for d in &r.defects {
            let colour = if r.defects[0] == "No defects." {
                DONE
            } else {
                WARN
            };
            self.line(BODY, colour, d);
        }
        self.line(BODY, ACCENT, &format!("Next time: {}", r.advice));
    }

    /// Name, bar and percentage, with the measurement under it.
    fn part(&mut self, part: &Part) {
        let block = self
            .commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(self.body),
            ))
            .id();
        let colour = if part.value >= crate::game::quality::GOOD_ENOUGH {
            DONE
        } else {
            ACCENT
        };
        self.commands.spawn((
            Node {
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(block),
            children![
                (
                    Node {
                        width: Val::Px(156.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![text(self.font, BODY, TEXT, part.label)],
                ),
                (
                    Node {
                        flex_grow: 1.0,
                        height: Val::Px(7.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)),
                    Pickable::IGNORE,
                    children![(
                        Node {
                            width: Val::Percent(part.value.clamp(0.0, 1.0) * 100.0),
                            ..default()
                        },
                        BackgroundColor(colour),
                        Pickable::IGNORE,
                    )],
                ),
                (
                    Node {
                        width: Val::Px(36.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::FlexEnd,
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![text(
                        self.font,
                        BODY,
                        TEXT,
                        format!("{:.0}%", part.value * 100.0)
                    )],
                ),
            ],
        ));
        if let Some(detail) = &part.detail {
            self.commands.spawn((
                text(self.font, FONT_SMALL, TEXT_DIM, detail.clone()),
                ChildOf(block),
            ));
        }
    }

    /// The game panel is not up while cupping, so this panel offers the way out.
    fn quit(&mut self) {
        self.commands.spawn((
            GameButton(GameCommand::Quit),
            toggle_button(self.font, "Quit to demo"),
            ChildOf(self.body),
        ));
    }
}

/// A thin horizontal rule.
fn separator_across() -> impl Bundle {
    (
        Node {
            height: Val::Px(1.0),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
        Pickable::IGNORE,
    )
}
