//! A lot of green coffee: the numbers the thermal model reads and the shop will show.

/// One lot of green coffee. Moisture and density decide how fast the beans heat
/// (see `ThermalModel`); the first-crack temperature is where the beans start to crack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lot {
    pub origin: &'static str,
    /// One line for the lot card.
    pub description: &'static str,
    /// Water share of the green bean's weight, 0..1 (typical 0.09 to 0.13).
    pub moisture: f32,
    /// Bulk density in kg per litre (typical 0.65 to 0.80).
    pub density: f32,
    /// Probe (BT) temperature in °C where first crack starts.
    pub first_crack_temp: f32,
    /// Cupping score of the green coffee (78 commodity to 90+ micro-lot).
    pub green_score: f32,
    /// Price per kg in USD.
    pub price_per_kg: f32,
}

/// The easy lot: 84-point Colombia at 9 USD/kg. The reference the model is tuned on.
pub const COLOMBIA: Lot = Lot {
    origin: "Colombia",
    description: "Medium moisture and density; heats evenly and forgives mistakes.",
    moisture: 0.105,
    density: 0.72,
    first_crack_temp: 196.0,
    green_score: 84.0,
    price_per_kg: 9.0,
};

/// The harder lot: 82-point Brazil at 7 USD/kg. Wet, dense and slow to heat;
/// forgiving if you charge hot.
pub const BRAZIL: Lot = Lot {
    origin: "Brazil",
    description: "Wet, dense and slow to heat; forgiving if you charge hot.",
    moisture: 0.122,
    density: 0.76,
    first_crack_temp: 198.0,
    green_score: 82.0,
    price_per_kg: 7.0,
};
