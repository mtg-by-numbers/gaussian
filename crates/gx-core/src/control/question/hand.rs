//! `gx-core::control::question::hand`: the cost of a mana ability that is being paid while a payment
//! around it is asked about (CR 602.2b, 601.2h, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! That ability can be off already: its `{T}` is paid, or its source is gone. The question does not
//! hold it then, nor what its cost takes. Those objects leave or become tapped all the same, and what
//! that ends or turns on ([`super::frees`]) keeps a no from being certain (CR 611.3a, 611.3b).

use gx_prog::static_cond::zone_bit;
use gx_prog::touch::Touch;

use super::activate::SLOT_WORDS;

/// What the cost in hand can still take, by slot. Broad: a part paid already may be in it.
#[derive(Clone, Copy, Debug)]
pub(in crate::control) struct Hand {
    /// What can leave its zone for it.
    pub leaves: [u32; SLOT_WORDS],
    /// Some of that goes to the graveyard, where a cost could take it (CR 702.66a).
    pub buries: bool,
    /// What it changes, and the effect of the ability it is for ([`Ability::changes`](gx_prog::spell::Ability::changes)).
    pub does: Touch,
    /// It has a part that could help the payment in a way no question holds: a card returned to a
    /// hand, a counter put on, the source untapped.
    pub helps: bool,
}

impl Hand {
    /// A cost that takes nothing.
    pub(in crate::control) const NOTHING: Self = Self {
        leaves: [0; SLOT_WORDS],
        buries: false,
        does: Touch::NONE,
        helps: false,
    };

    /// Whether it moves something, the object that is picked too, or changes a counter: what counts
    /// permanents or counters could read another number then (CR 106.4).
    pub(super) fn moves(&self) -> bool {
        self.does
            .meets(Touch::leaves(zone_bit::ALL).and(Touch::COUNTS))
    }

    /// Whether it counts. Engine point (wrong): only what the listed abilities take can leave or be
    /// tapped.
    pub(super) fn read(&self) -> bool {
        !gx_state::mutant::on("judge-cost-in-hand-unread")
    }
}

/// Puts `slot` into `set`.
pub(in crate::control) fn mark(set: &mut [u32; SLOT_WORDS], slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

/// Whether `slot` is in `set`.
pub(in crate::control) fn has(set: &[u32; SLOT_WORDS], slot: u16) -> bool {
    let w = set.get(usize::from(slot) / 32);
    w.is_some_and(|w| w >> (slot % 32) & 1 != 0)
}
