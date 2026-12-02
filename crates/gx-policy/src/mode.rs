//! The view mode a run uses.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

/// What a policy is shown: the masked seat view (`--view=masked`, the
/// default) or the clairvoyant full view (`--view=clairvoyant`). A runtime
/// option of the driver, never a Cargo feature. The mode goes in the trace
/// header and in every report; parity runs and live tables are masked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// A [`crate::Policy`] over `gx_encode::SeatView`.
    #[default]
    Masked,
    /// A [`crate::ClairvoyantPolicy`] over `gx_encode::FullView`.
    Clairvoyant,
}

impl ViewMode {
    /// The name `--view=` takes and a trace header records.
    pub fn name(self) -> &'static str {
        match self {
            ViewMode::Masked => "masked",
            ViewMode::Clairvoyant => "clairvoyant",
        }
    }

    /// The mode called `name`, if it is one.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "masked" => Some(ViewMode::Masked),
            "clairvoyant" => Some(ViewMode::Clairvoyant),
            _ => None,
        }
    }
}
