//! How often a clamped layer's activations sit at either end of the clamp.

/// Names of the four clamped layers in `Work::clamped` order.
pub const CLAMPED_NAMES: [&str; 4] = ["obj", "seat", "trunk", "opt"];

/// Clamped-layer activation saturation counts over a forward pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saturation {
    /// Activations at `0.0`.
    pub zero: u64,
    /// Activations at the upper clamp (`1.0` / `127`).
    pub top: u64,
    /// Total activations observed.
    pub total: u64,
}

impl Saturation {
    pub(crate) fn observe(&mut self, xs: &[f32]) {
        for &v in xs {
            self.zero += u64::from(v <= 0.0);
            self.top += u64::from(v >= 1.0);
        }
        self.total += xs.len() as u64;
    }

    /// Combines another pass's saturation counts into `self`.
    pub fn merge(&mut self, other: Saturation) {
        self.zero += other.zero;
        self.top += other.top;
        self.total += other.total;
    }

    /// Percentage of activations at `0.0`.
    pub fn zero_pct(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            100.0 * self.zero as f64 / self.total as f64
        }
    }

    /// Percentage of activations at the upper clamp (`1.0` / `127`).
    pub fn top_pct(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            100.0 * self.top as f64 / self.total as f64
        }
    }
}
