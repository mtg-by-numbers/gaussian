//! The CR 122.1c and 122.1h counter rules entries of `repl_index`: a shield
//! counter replaces damage dealt to the permanent carrying it and its
//! destruction, and a finality counter sends a battlefield-to-graveyard move
//! to exile instead. One entry each, whatever the count (CR 122.1c: "a single
//! shield counter", not one per counter).
//!
//! A rules entry, not a card's: it is sourced by the permanent that carries
//! the counter and carries [`flags::RULES`]. Its presence depends on the
//! permanent's zone and its counters, so the view reads `facet::COUNTERS`
//! (`SLOT_INPUTS`) and a counter event re-lists the slot.
//!
//! Cost: three cell compares and one spill walk per listed slot.

use super::{Build, DAMAGE_KIND, NIL, ReplDef, class, entry_of, filter, flags, qual, routine};
use crate::derive::{DeriveError, Facts};
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;
use gx_state::zone::{self, ZoneClass};

use crate::sba_cand::counter;

/// Exec zone code for exile (matches `gx-core::exec::zone_code::EXILE`).
const ZONE_EXILE: u16 = 5;

/// The CR 122.1c damage entry of one permanent with a shield counter:
/// prevention of the damage dealt to it, and [`routine::COUNTER_INSTEAD`]
/// removes one shield counter (the whole damage is prevented).
pub const fn shield_damage_def() -> ReplDef {
    ReplDef {
        kind: DAMAGE_KIND,
        zq: 0,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::PREVENTION | flags::RULES,
        routine: routine::code(routine::COUNTER_INSTEAD, counter::SHIELD as u16),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// The CR 122.1c destruction entry of one permanent with a shield counter:
/// "would be destroyed" (CR 701.8) becomes "remove one shield counter"
/// ([`routine::COUNTER_INSTEAD`]).
pub const fn shield_destroy_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: ZoneClass::Die.bit(),
        qualifier: qual::DESTROYED,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::COUNTER_INSTEAD, counter::SHIELD as u16),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// The CR 122.1h entry of one permanent with a finality counter: a
/// battlefield-to-graveyard `ZoneMove` goes to exile instead (CR 614.1a).
pub const fn finality_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: ZoneClass::Die.bit(),
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::REDIRECT, ZONE_EXILE),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Whether `slot` is a battlefield permanent the counter rules reach: on the
/// battlefield and not phased out (CR 702.26b), whatever its face or its
/// abilities (CR 613.1f: a counter's rule is no ability of the permanent).
#[inline]
pub fn here(facts: &Facts<'_>, slot: &Slot) -> bool {
    slot.zone == zone::battlefield(facts.n) && slot.status & status::PHASED_OUT == 0
}

/// The counter kinds `slot` carries that carry a rule of their own, as a mask
/// with one bit per kind ([`counter::SHIELD`], [`counter::FINALITY`]).
#[inline]
pub fn kinds_of(facts: &Facts<'_>, slot: &Slot) -> u16 {
    if (slot.counters_0 | slot.counters_1 | slot.counters_2) == 0 && slot.spill == zone::END {
        return 0;
    }
    let mut m = 0u16;
    for kind in [counter::SHIELD, counter::FINALITY] {
        if counter::counters_in(facts.counter_spill, slot, kind) != 0 {
            m |= 1u16 << kind;
        }
    }
    m
}

/// Whether slot `si` carries a shield or a finality counter on the
/// battlefield ([`slots_moved`](super)'s cheap test).
#[inline]
pub fn lists(facts: &Facts<'_>, slot: &Slot) -> bool {
    here(facts, slot) && kinds_of(facts, slot) != 0
}

/// The counter rules definitions of `slot`, in the order [`add`] writes them.
pub fn defs_of(facts: &Facts<'_>, slot: &Slot) -> impl Iterator<Item = ReplDef> {
    let kinds = if here(facts, slot) {
        kinds_of(facts, slot)
    } else {
        0
    };
    [
        (counter::SHIELD, shield_damage_def()),
        (counter::SHIELD, shield_destroy_def()),
        (counter::FINALITY, finality_def()),
    ]
    .into_iter()
    .filter(move |(kind, _)| kinds & (1u16 << kind) != 0)
    .map(|(_, def)| def)
}

/// Adds slot `si`'s counter rules entries, in the order
/// [`slot_step`](super) checks: the shield damage entry, the shield
/// destruction entry, then the finality entry.
pub(super) fn add(
    b: &mut Build<'_>,
    facts: &Facts<'_>,
    slot: &Slot,
    si: usize,
) -> Result<(), DeriveError> {
    if !here(facts, slot) {
        return Ok(());
    }
    let kinds = kinds_of(facts, slot);
    if kinds == 0 {
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    for (kind, def) in [
        (counter::SHIELD, shield_damage_def()),
        (counter::SHIELD, shield_destroy_def()),
        (counter::FINALITY, finality_def()),
    ] {
        if kinds & (1u16 << kind) == 0 {
            continue;
        }
        b.add(&entry_of(&def, src, NIL), def.zq, Some(si))?;
    }
    Ok(())
}
