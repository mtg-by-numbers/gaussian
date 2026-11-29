//! `gx-ir::cost`: the typed IR: costs (CR 118, 602.1a).
//!
//! A [`ManaCost`] is pips per colour, colourless, generic and X (CR 107.4,
//! 202.1); a [`Cost`] is its parts in printed order (CR 118.1, 601.2h:
//! the player pays them in any order).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Counter;
use crate::filter::{Filter, ObjRef, ObjSet};
use crate::value::Value;

/// A mana cost: one count per colour (WUBRG), colourless `{C}`, generic,
/// and `{X}` symbols (CR 107.3, 107.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaCost {
    /// Pips per type: W, U, B, R, G, then colourless `{C}`.
    pub pips: [u8; 6],
    /// Generic mana.
    pub generic: u8,
    /// `{X}` symbols.
    pub x: u8,
}

impl ManaCost {
    /// Its mana value with X as 0 (CR 202.3, 107.3).
    pub fn value(&self) -> u8 {
        self.pips
            .iter()
            .fold(self.generic, |a, &p| a.saturating_add(p))
    }
}

/// One part of a cost (CR 118, 602.1a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CostPart {
    /// Mana (CR 118.1).
    Mana(ManaCost),
    /// `{T}`: tap the source (CR 107.5).
    Tap,
    /// `{Q}`: untap the source (CR 107.6).
    Untap,
    /// Sacrifice `count` objects of a set (CR 701.21); `One(Source)` is
    /// "sacrifice this".
    Sacrifice {
        /// The objects chosen from.
        set: ObjSet,
        /// How many.
        count: u8,
    },
    /// Discard `count` cards that pass `filter` (CR 701.9).
    Discard {
        /// How many.
        count: u8,
        /// What each card must be.
        filter: Filter,
        /// At random (CR 701.9b).
        random: bool,
    },
    /// Pay life (CR 119.4).
    PayLife(Value),
    /// Remove counters from an object (CR 122.8).
    RemoveCounters {
        /// The object.
        from: ObjRef,
        /// The kind (None: any).
        counter: Option<Counter>,
        /// How many.
        count: Value,
    },
}

/// A cost: its parts in printed order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cost {
    /// The parts.
    pub parts: Vec<CostPart>,
}
