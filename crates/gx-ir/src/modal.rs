//! `gx-ir::modal`: the typed IR: modal spells (CR 700.2, 700.2a, 601.2b).
//!
//! A spell that says "choose one" holds its modes in one [`Modal`] effect.
//! The modes' targets are concatenated in mode order into the body's one
//! target list, each mode keeping the offset its first target has there,
//! so a `Target(i)` inside a mode names the body's target `i` (CR 700.2c:
//! only the chosen mode's targets are chosen).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::ManaCost;
use crate::effect::Effect;

/// Most modes a modal spell lowers with (a mode word names mode `m` as bit
/// `m`, and a routine tests it with an immediate). The engine reads 30 at most.
pub const MAX_MODES: usize = 16;
const _: () = assert!(MAX_MODES <= 30);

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

/// A modal spell choosing between `min` and `max` modes, optionally with a
/// per-extra-mode mana surcharge (CR 700.2, 700.2d, 702.120a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModalPick {
    /// The modes and their target offsets.
    pub modal: Modal,
    /// The fewest modes chosen.
    pub min: u8,
    /// The most modes chosen.
    pub max: u8,
    /// Who decides which modes, and whether any.
    pub by: PickBy,
    /// Mana cost added for each chosen mode past the first (zero when none).
    pub surcharge: ManaCost,
    /// The counts by a condition asked as the modes are chosen (CR 601.2b, 603.3c, 700.2);
    /// `min` and `max` are then the least and the most of both. With [`PickBy::AsCast`] it is
    /// the condition that names the mode.
    pub when: Option<Box<PickWhen>>,
}

/// How the modes of a [`ModalPick`] are decided.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PickBy {
    /// The chooser names them (CR 700.2a, 700.2b).
    #[default]
    Choice,
    /// "You may choose two": the chooser names that many, or none.
    MayDecline,
    /// "Choose one at random": chance names one of the modes that can be chosen.
    Random,
    /// Nobody: a spell does its first mode if the condition of `when` held as it was cast, else
    /// its second (CR 601.2i, 608.2c). Its text has no modes: both have the spell's own targets.
    AsCast,
}

/// "Choose one. If ..., choose both instead": the condition with the counts it brings.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PickWhen {
    /// What is asked of the ability's controller and source.
    pub cond: crate::flow::Cond,
    /// The fewest and most modes chosen while it holds.
    pub then: (u8, u8),
    /// The fewest and most modes chosen while it does not.
    pub otherwise: (u8, u8),
    /// Who decides them while it holds, and while it does not.
    pub by: (PickBy, PickBy),
}

/// A modal spell whose modes carry a cost (CR 700.2h, 702.172a), a weight
/// under a budget (CR 107.18, 700.2i) or a repeat (CR 700.2d). Each list is
/// indexed by mode; an empty one means the default (weight 1, no repeat, no cost).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModalWeighted {
    pub pick: ModalPick,
    /// The most the chosen modes' weights may sum to (0: no budget).
    pub budget: u8,
    /// Each mode's weight.
    pub weights: Vec<u8>,
    pub same: Vec<bool>,
    pub costs: Vec<ManaCost>,
}
