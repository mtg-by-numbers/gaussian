//! `gx-ir::modal`: the typed IR: modal spells (CR 700.2, 700.2a, 601.2b).
//!
//! A spell that says "choose one" holds its modes in one [`Modal`] effect.
//! The modes' targets are concatenated in mode order into the body's one
//! target list, each mode keeping the offset its first target has there,
//! so a `Target(i)` inside a mode names the body's target `i` (CR 700.2c:
//! only the chosen mode's targets are chosen).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Effect;

/// Most modes a modal spell lowers with (a mode word names mode `m` as bit
/// `m`, and a routine tests it with an immediate).
pub const MAX_MODES: usize = 8;

/// Most targets a spell's modes hold in all (`gx-prog` `spell::MAX_TARGETS`).
pub const MAX_TARGETS: usize = 8;

/// A modal spell's modes and what each one does (CR 700.2a): "choose one".
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Modal {
    /// Each mode, in printed order: the index in the body's target list of
    /// its first target (its targets run to the next mode's first, the last
    /// to the end of the list), then its effects.
    pub modes: Vec<(u8, Vec<Effect>)>,
}
