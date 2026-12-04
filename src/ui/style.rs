//! The shared look of every on-screen panel: Fira Mono, rounded semi-transparent
//! dark panels, one amber accent for active/lit things, and buttons with hover,
//! pressed, lit and disabled states.
//!
//! Build new UI from [`panel`], [`text`], [`button`] and [`key_chip`] so it matches.
//! Buttons get their colours from [`style_buttons`]; set [`ButtonState`] to light or
//! grey one out and never touch its colours by hand.

use bevy::prelude::*;

/// Fira Mono Medium (SIL OFL, licence beside it). Bevy's built-in default font is
/// a subset of it without the degree sign, so every panel embeds the full one.
pub const FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/FiraMono-Medium.ttf");

/// The embedded font, shared by every UI text.
#[derive(Resource, Clone)]
pub struct UiFont(pub Handle<Font>);

// ---- palette -----------------------------------------------------------------

pub const PANEL_BG: Color = Color::srgba(0.045, 0.05, 0.065, 0.86);
pub const PANEL_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.10);
pub const TEXT: Color = Color::srgb(0.93, 0.94, 0.96);
pub const TEXT_DIM: Color = Color::srgb(0.58, 0.61, 0.67);
pub const TEXT_OFF: Color = Color::srgb(0.34, 0.36, 0.40);
/// Warm amber: lit toggles, the current phase, the first-crack badge.
pub const ACCENT: Color = Color::srgb(1.0, 0.70, 0.24);
/// Finished phases.
pub const DONE: Color = Color::srgb(0.42, 0.80, 0.52);
pub const DANGER: Color = Color::srgb(0.86, 0.17, 0.14);
/// Dark text on a solid accent button.
const ON_ACCENT: Color = Color::srgb(0.10, 0.07, 0.02);

// ---- sizes -------------------------------------------------------------------

pub const RADIUS: f32 = 10.0;
pub const PAD: f32 = 10.0;
pub const GAP: f32 = 8.0;
/// Distance of a panel from the screen edge.
pub const MARGIN: f32 = 10.0;
pub const FONT_SMALL: f32 = 11.0;
pub const FONT_BODY: f32 = 14.0;
pub const FONT_TITLE: f32 = 18.0;

// ---- helpers -----------------------------------------------------------------

/// A rounded, semi-transparent dark panel. `node` supplies the layout (direction,
/// gaps, position); the panel adds padding, border, radius and colours.
pub fn panel(node: Node) -> impl Bundle {
    (
        Node {
            padding: UiRect::all(Val::Px(PAD)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS)),
            ..node
        },
        BackgroundColor(PANEL_BG),
        BorderColor::all(PANEL_BORDER),
    )
}

/// A line of text in the shared font. Ignores the pointer so clicks reach the panel.
pub fn text(font: &UiFont, size: f32, color: Color, s: impl Into<String>) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font: font.0.clone(),
            font_size: size,
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// How prominent a button is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Normal,
    /// Solid accent (Start / Next).
    Primary,
    /// Red (E-STOP).
    Danger,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct UiButton(pub ButtonKind);

/// What a button shows: `lit` is the accent "on" look, `enabled: false` greys it out
/// and the click is ignored.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonState {
    pub lit: bool,
    pub enabled: bool,
}

impl Default for ButtonState {
    fn default() -> Self {
        Self {
            lit: false,
            enabled: true,
        }
    }
}

/// The main text of a button.
#[derive(Component)]
pub struct ButtonLabel;
/// The small key hint of a button.
#[derive(Component)]
pub struct ButtonHint;

/// A button: `label` over a small `key` hint. Add your own marker component to the
/// spawned entity to react to it (a click is `Interaction::Pressed` with an enabled
/// [`ButtonState`]).
pub fn button(font: &UiFont, kind: ButtonKind, label: &str, key: &str) -> impl Bundle {
    (
        Button,
        UiButton(kind),
        ButtonState::default(),
        Node {
            min_width: Val::Px(70.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: Val::Px(1.0),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (ButtonLabel, text(font, FONT_BODY, TEXT, label)),
            (ButtonHint, text(font, FONT_SMALL - 1.0, TEXT_DIM, key)),
        ],
    )
}

/// A big solid accent button, as wide as its column: the one thing to press.
pub fn big_button(font: &UiFont, label: &str, key: &str) -> impl Bundle {
    (
        Button,
        UiButton(ButtonKind::Primary),
        ButtonState::default(),
        Node {
            padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: Val::Px(1.0),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (ButtonLabel, text(font, FONT_TITLE, TEXT, label)),
            (ButtonHint, text(font, FONT_SMALL, TEXT_DIM, key)),
        ],
    )
}

/// A button laid out as one row: a key chip then a label (the "H Help" hint).
pub fn chip_button(font: &UiFont, label: &str, key: &str) -> impl Bundle {
    (
        Button,
        UiButton(ButtonKind::Normal),
        ButtonState::default(),
        Node {
            padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
            column_gap: Val::Px(7.0),
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (ButtonHint, text(font, FONT_BODY, TEXT_DIM, key)),
            (ButtonLabel, text(font, FONT_BODY, TEXT, label)),
        ],
    )
}

/// A compact square button for a `−` / `+` stepper.
pub fn step_button(font: &UiFont, glyph: &str) -> impl Bundle {
    (
        Button,
        UiButton(ButtonKind::Normal),
        ButtonState::default(),
        Node {
            width: Val::Px(28.0),
            height: Val::Px(26.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![(ButtonLabel, text(font, FONT_TITLE, TEXT, glyph))],
    )
}

/// A compact on/off button with one label that lights up when on.
pub fn toggle_button(font: &UiFont, label: &str) -> impl Bundle {
    (
        Button,
        UiButton(ButtonKind::Normal),
        ButtonState::default(),
        Node {
            min_width: Val::Px(64.0),
            height: Val::Px(26.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS - 3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![(ButtonLabel, text(font, FONT_BODY, TEXT, label))],
    )
}

/// A small rounded key cap ("Enter", "F3") for the help panel.
pub fn key_chip(font: &UiFont, key: &str) -> impl Bundle {
    (
        Node {
            min_width: Val::Px(26.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(5.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)),
        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)),
        Pickable::IGNORE,
        children![text(font, FONT_BODY - 1.0, TEXT, key)],
    )
}

/// A thin vertical rule between groups of buttons.
pub fn separator() -> impl Bundle {
    (
        Node {
            width: Val::Px(1.0),
            align_self: AlignSelf::Stretch,
            margin: UiRect::vertical(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
        Pickable::IGNORE,
    )
}

/// The colours of a button in one state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub bg: Color,
    pub border: Color,
    pub text: Color,
    pub hint: Color,
}

/// Pure: what a button of `kind` looks like in `state` under the pointer.
pub fn button_look(kind: ButtonKind, state: ButtonState, interaction: Interaction) -> Look {
    if !state.enabled {
        return Look {
            bg: Color::srgba(1.0, 1.0, 1.0, 0.025),
            border: Color::srgba(1.0, 1.0, 1.0, 0.05),
            text: TEXT_OFF,
            hint: TEXT_OFF,
        };
    }
    // 0 idle, 1 hovered, 2 pressed.
    let level = match interaction {
        Interaction::None => 0,
        Interaction::Hovered => 1,
        Interaction::Pressed => 2,
    };
    let a = [0.0, 0.07, 0.15][level];
    match kind {
        ButtonKind::Primary => Look {
            bg: ACCENT.with_alpha([0.88, 1.0, 0.72][level]),
            border: ACCENT.with_alpha(1.0),
            text: ON_ACCENT,
            hint: ON_ACCENT.with_alpha(0.7),
        },
        ButtonKind::Danger => Look {
            bg: DANGER.with_alpha([0.78, 0.95, 0.6][level]),
            border: Color::srgba(1.0, 0.55, 0.5, 0.7),
            text: Color::WHITE,
            hint: Color::srgba(1.0, 1.0, 1.0, 0.7),
        },
        ButtonKind::Normal if state.lit => Look {
            bg: ACCENT.with_alpha(0.20 + a),
            border: ACCENT.with_alpha(0.9),
            text: Color::srgb(1.0, 0.86, 0.55),
            hint: ACCENT.with_alpha(0.8),
        },
        ButtonKind::Normal => Look {
            bg: Color::srgba(1.0, 1.0, 1.0, 0.06 + a),
            border: Color::srgba(1.0, 1.0, 1.0, 0.10 + a),
            text: TEXT,
            hint: TEXT_DIM,
        },
    }
}

#[allow(clippy::type_complexity)]
/// Applies [`button_look`] to every button whose pointer or state just changed.
pub fn style_buttons(
    mut buttons: Query<
        (
            &UiButton,
            &ButtonState,
            &Interaction,
            &mut BackgroundColor,
            &mut BorderColor,
            &Children,
        ),
        Or<(Changed<Interaction>, Changed<ButtonState>, Added<UiButton>)>,
    >,
    mut texts: Query<(&mut TextColor, Has<ButtonHint>)>,
) {
    for (kind, state, interaction, mut bg, mut border, children) in &mut buttons {
        let look = button_look(kind.0, *state, *interaction);
        bg.0 = look.bg;
        *border = BorderColor::all(look.border);
        for child in children.iter() {
            if let Ok((mut color, is_hint)) = texts.get_mut(child) {
                color.0 = if is_hint { look.hint } else { look.text };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: ButtonState = ButtonState {
        lit: false,
        enabled: true,
    };

    #[test]
    fn font_has_the_glyphs_the_panels_use() {
        assert!(Font::try_from_bytes(FONT_BYTES.to_vec()).is_ok());
        let face = ttf_parser::Face::parse(FONT_BYTES, 0).expect("font parses");
        for c in ['°', 'C', '—', '→', '√', '−', '…'] {
            assert!(face.glyph_index(c).is_some(), "no glyph for {c:?}");
        }
    }

    #[test]
    fn hover_and_pressed_differ_from_idle() {
        for kind in [ButtonKind::Normal, ButtonKind::Primary, ButtonKind::Danger] {
            let idle = button_look(kind, STATE, Interaction::None);
            let hover = button_look(kind, STATE, Interaction::Hovered);
            let pressed = button_look(kind, STATE, Interaction::Pressed);
            assert_ne!(idle.bg, hover.bg, "{kind:?}");
            assert_ne!(hover.bg, pressed.bg, "{kind:?}");
        }
    }

    #[test]
    fn lit_differs_from_unlit() {
        let lit = ButtonState { lit: true, ..STATE };
        let a = button_look(ButtonKind::Normal, lit, Interaction::None);
        let b = button_look(ButtonKind::Normal, STATE, Interaction::None);
        assert_ne!(a.bg, b.bg);
        assert_ne!(a.border, b.border);
    }

    #[test]
    fn disabled_ignores_the_pointer() {
        let off = ButtonState {
            enabled: false,
            ..STATE
        };
        let a = button_look(ButtonKind::Normal, off, Interaction::None);
        assert_eq!(
            a,
            button_look(ButtonKind::Normal, off, Interaction::Pressed)
        );
        assert_eq!(a.text, TEXT_OFF);
    }
}
