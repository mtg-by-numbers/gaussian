//! Status-only refreshes (06 "Incremental behaviour").

use super::base::stack_mana_value;
use super::{ChEntry, ce, cf, entry_at, face_of, field, put_entry, set_field, sig, sig_of};
use crate::ce::part::zone_bit;
use crate::derive::{self, Refresh};
use gx_state::event::facet::{self, FacetSet};

/// Facets whose change moves only a signature status bit (tapped, attacking
/// or blocking, summoning sick, ability or spell on the stack): no layer, ce
/// filter or other slot reads them, so a slot dirty in these alone needs its
/// status field rewritten, not a walk.
pub(super) const STATUS_ONLY: FacetSet =
    facet::TAPPED | facet::COMBAT | facet::CONTROL_SINCE | facet::STACK;

/// Rewrites slot `si`'s signature status field from the store (the one field
/// a [`STATUS_ONLY`] facet moves) and commits it as `commit` does: a
/// status-only change moves no chars field, so only `gen` advances.
pub(super) fn patch_status(r: &mut Refresh<'_, '_, '_>, si: usize) {
    let Some(slot) = r.facts.slots.get(si) else {
        return;
    };
    let zb = ce::zone_bit_of(slot.zone, r.facts.n);
    let old = entry_at(r.parts.chars, si);
    let mut new = old;
    let mut s = sig_of(&new);
    set_field(
        &mut s,
        sig::STATUS,
        16,
        crate::emblem::status_bits(slot, zb, r.prog.face(slot.card, slot.face).types),
    );
    new.signature = s.to_le_bytes();
    // A spell's X is a `STACK` input too (CR 202.3e): its mana value is the
    // face's plus X, read only for a spell on the stack, so every other
    // status-only slot pays one zone test.
    if zb == zone_bit::STACK {
        let face = face_of(r.prog, old.copy).mana_value;
        new.mana_value = stack_mana_value(face, slot, zb);
    }
    if new != old {
        let (g, wrapped) = old.r#gen.overflowing_add(1);
        new.r#gen = if wrapped { 0 } else { g };
        new.changed = if new.mana_value != old.mana_value {
            cf::CHARS_NAME
        } else {
            0
        };
        if wrapped {
            r.parts.dr.bump_view(derive::CHARS_EPOCH);
        }
        put_entry(r.parts.chars, si, &new);
        if new.changed != 0 {
            r.parts.dr.set_chars_moved(si);
        }
    }
    r.parts.dr.take_slot(si, r.take_slot);
}

/// The chars fields where `a` and `b` differ (06-ch-entry `changed`).
pub(super) fn diff(a: &ChEntry, b: &ChEntry) -> u16 {
    let (sa, sb) = (sig_of(a), sig_of(b));
    let mut m = 0;
    let fields = [
        (
            field(sa, sig::TYPES, 24) != field(sb, sig::TYPES, 24),
            cf::CHARS_TYPES,
        ),
        (
            field(sa, sig::COLOURS, 8) != field(sb, sig::COLOURS, 8),
            cf::CHARS_COLORS,
        ),
        (
            field(sa, sig::KEYWORDS, 48) != field(sb, sig::KEYWORDS, 48)
                || (a.flags ^ b.flags) & !super::ch_flag::SUBTYPES != 0
                || a.protection != b.protection,
            cf::CHARS_ABILITIES,
        ),
        (
            (a.power, a.toughness) != (b.power, b.toughness),
            cf::CHARS_PT,
        ),
        (a.controller() != b.controller(), cf::CHARS_CONTROLLER),
        (
            a.name != b.name || a.mana_value != b.mana_value,
            cf::CHARS_NAME,
        ),
        (a.copy != b.copy, cf::CHARS_COPY),
        (
            a.subtypes != b.subtypes || (a.flags ^ b.flags) & super::ch_flag::SUBTYPES != 0,
            cf::CHARS_SUBTYPES,
        ),
    ];
    for (d, bit) in fields {
        if d {
            m |= bit;
        }
    }
    // Zone, owner and status bits of the signature change no chars field;
    // the entry still commits them.
    m
}
