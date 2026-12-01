//! A brief: what the customer asked for. The same data scores a free roast
//! (`docs/game-design.md` 3.5). The slice has one fixed brief, [`SLICE_BRIEF`].

/// Target roast colour and development, with tolerances. Colour is the model's roast
/// progress (0..1, see `ThermalModel::progress`), the same number that drives the bean
/// colour ramp. Development is the share of the roast time spent after first crack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brief {
    pub name: &'static str,
    /// Target roast colour (progress, 0..1).
    pub colour: f32,
    /// Full marks within this distance of `colour`.
    pub colour_tolerance: f32,
    /// Development ratio window (full marks inside it).
    pub dtr_min: f32,
    pub dtr_max: f32,
    /// How far outside the window the development score reaches zero.
    pub dtr_falloff: f32,
}

/// "Medium, development about 20%": colour 0.85 +- 0.07, development 15 to 25%.
///
/// The window is centred on 20% but starts at 15% so that the "do nothing special" roast
/// (about 14%) scores well, as the design doc asks of the default tuning.
pub const SLICE_BRIEF: Brief = Brief {
    name: "Medium roast, development about 20%",
    colour: 0.85,
    colour_tolerance: 0.07,
    dtr_min: 0.15,
    dtr_max: 0.25,
    dtr_falloff: 0.10,
};
