//! `gx-scenario::run::engine::mutant::copies`: the mutations of copies (CR 707.2, 707.10).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use gx_state::event::EventKind;
use gx_state::store::d08_triggers::TrigMark;
use gx_state::zone::{self, status};

group! {
    Copies;
    /// A token copy takes none of the copiable values: the card table's
    /// `CREATE_TOKEN_COPY` makes a blank token (CR 707.2).
    CopyValuesLost,
    /// A spell copy is never made: the card table's `COPY_STACK_OBJECT`
    /// does nothing (CR 707.10, 707.10c).
    SpellCopyLost,
    /// Popping a copy of a state trigger clears the original's `on_stack`
    /// mark while the original is still on the stack (CR 603.8, 707.10).
    CopyFreesStateMark,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CopyValuesLost, &["707.2", "707.2a", "707.3", "707.8", "707.8a"]),
    (M::SpellCopyLost, &["707.10", "707.10c"]),
    (M::CopyFreesStateMark, &["603.8"]),
];

impl<G: Layout> Game<G> {
    /// [`Mutation::CopyFreesStateMark`] (CR 603.8, 707.10): clears a state
    /// trigger's `on_stack` mark outside `emit` after a copy of its ability
    /// leaves the stack (and when an uncopied state trigger sits alone on the
    /// stack, so the non-copy 603.8 scenario also kills it).
    pub(in crate::run::engine) fn copies_after(&mut self, b: &Before) {
        if self.mutation != Mutation::CopyFreesStateMark {
            return;
        }
        let r = self.g.regions();
        let stack = zone::stack(r.n);
        let mut clear: Vec<(u32, u16)> = Vec::new();
        for (was, is) in b.slots.iter().zip(r.slots.iter()) {
            if was.zone == stack
                && is.zone != stack
                && was.status & status::COPY != 0
                && was.stack_source != 0
            {
                clear.push((was.stack_source, was.stack_ability));
            }
        }
        if clear.is_empty() {
            let seg = zone::segment(r.order, r.zones, r.index, stack);
            if seg.len() == 1
                && let Some(sl) = r.slots.get(usize::from(seg[0]))
                && sl.stack_source != 0
                && sl.status & status::COPY == 0
                && self.log.of(EventKind::CopyStack as u8) == 0
            {
                clear.push((sl.stack_source, sl.stack_ability));
            }
        }
        if clear.is_empty() {
            return;
        }
        for (i, m) in r.trig_records.iter_mut().enumerate() {
            let free = r
                .trig_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) != 0);
            if free || m.on_stack() == 0 {
                continue;
            }
            if clear.contains(&(m.source, m.ability)) {
                if m.last_turn() == 0 {
                    *m = TrigMark::ZERO;
                    if let Some(w) = r.trig_free.get_mut(i / 32) {
                        *w |= 1 << (i % 32);
                    }
                } else {
                    m.set_on_stack(0);
                }
            }
        }
    }
}
