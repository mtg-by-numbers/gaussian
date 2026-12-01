//! The subject test of a program trigger row for damage dealt (CR 603.2, 120.1, 510.2).
//!
//! A `DamageDealt` row (03 catalogue: source in `a`, recipient in `b`, amount in `c`,
//! `flags` bit 0 for combat damage) is one occurrence of damage from one source to one
//! recipient, so a batch of combat damage already gives one occurrence per source and
//! recipient (CR 510.2) and a row triggers once for each. [`matches`] tests the row's
//! [`bits`] (`gx-compile::dmgtrig` writes them into the row's `seat` byte): the amount,
//! the combat bit, the recipient's class and, for a player, its relation to the
//! controller; then the row's `this` and `filter` on the source or on the recipient
//! object. An occurrence of 0 damage (prevented, CR 120.8, 603.2g) triggers nothing.
//!
//! Cost: none unless an entry is in the damage bucket; then one read of the row, and
//! one `chars` read only for a row with a filter.

use super::{Seen, slot_of};
use crate::exec::SEAT_LIMIT;
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{seat, this};
use gx_state::event::EmitStore;
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};

/// The extra bits of a damage row's `seat` byte; `gx_compile::dmgtrig::bits` has the same values.
pub mod bits {
    /// Bits 2 and 3: the recipient class.
    pub const CLASS: u8 = 3 << 2;
    /// The recipient class: a player.
    pub const PLAYER: u8 = 0;
    /// The recipient class: an object.
    pub const OBJECT: u8 = 1 << 2;
    /// Combat damage only (CR 510.2).
    pub const COMBAT: u8 = 1 << 4;
    /// The row's `this` and `filter` test the recipient, not the source.
    pub const ON_RECIPIENT: u8 = 1 << 5;
    /// The source must be the row's own source.
    pub const SRC_SELF: u8 = 1 << 6;
    /// The source must be the object the row's source is attached to now.
    pub const SRC_ATTACHED: u8 = 1 << 7;
}

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT: u8 = 1;

/// Whether program row `t` of entry `e` matches the damage event at `at`,
/// for a trigger controlled by `ctl`.
pub(super) fn matches<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let (ev, fl) = (at.ev, t.seat);
    // CR 120.8, 603.2g: no damage dealt, no occurrence.
    if ev.c() == 0 || (fl & bits::COMBAT != 0 && ev.flags() & COMBAT == 0) {
        return false;
    }
    let to = ev.b;
    let player = to < SEAT_LIMIT;
    let class = fl & bits::CLASS;
    if player {
        let s = to as u8;
        let rel_ok = match fl & 3 {
            seat::YOU => s == ctl,
            seat::OPPONENT => s != ctl,
            _ => true,
        };
        if class == bits::OBJECT || !rel_ok {
            return false;
        }
    } else if class == bits::PLAYER {
        return false;
    }
    if fl & bits::SRC_SELF != 0 && ev.a != e.source {
        return false;
    }
    if fl & bits::SRC_ATTACHED != 0 {
        let host = super::attached_of(g.regions().slots, e.source);
        if host == 0 || ev.a != host {
            return false;
        }
    }
    let obj = if fl & bits::ON_RECIPIENT != 0 {
        if player {
            return false;
        }
        to
    } else {
        ev.a
    };
    let same = obj == e.source;
    let rel = t.this & this::RELATION_MASK;
    if (rel == this::SOURCE && !same) || (rel == this::OTHER && same) {
        return false;
    }
    if t.filter.is_any() {
        return true;
    }
    let v = d.view();
    // CR 113.7a, 608.2h: a source that has left its zone still dealt the damage, and is
    // tested by its last known information: the LKI row the resolving stack object holds.
    let Some(ch) = slot_of(g, obj)
        .and_then(|si| chars::get(&v, si))
        .or_else(|| crate::act::held_source_lki(g, obj))
    else {
        return false;
    };
    let c = chars::candidate(prog, &ch, obj, &t.filter);
    let cx = FilterCx {
        controller: ctl,
        source: e.source,
        attached: if t.filter.reads_attached() {
            super::attached_of(g.regions().slots, e.source)
        } else {
            0
        },
    };
    pf::test(&t.filter, &c, &cx)
}
