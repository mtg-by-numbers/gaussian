//! The CR 702.88a rebound rules entry of `repl_index` (07 "Data"): one
//! mandatory `class::OTHER` entry for a rebound spell on the stack that was
//! cast from its owner's hand, redirecting its move to the graveyard as it
//! resolves to exile. It is ordered with every other replacement effect of
//! that move by its controller (CR 616.1, 616.1e: rebound is a static
//! ability, not a self-replacement effect of the spell, CR 614.15), and
//! tracked in `rows.applied` (CR 614.5), so another effect applied first
//! leaves it nothing to replace (CR 616.1f).
//!
//! The entry is [`routine::MADNESS`] with [`ARG`]: the same rewrite to exile,
//! and a mark on the card it makes there for the delayed upkeep trigger
//! (`gx-core::replace::rider`, `trigger::madness`).
//!
//! Cost: one zone compare per slot rebuilt, and the program flag test only for a
//! slot on the stack, while no card has rebound.

use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, routine};
use crate::ce::part::Program;
use crate::derive::{DeriveError, Facts};
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneClass, status};

/// The qualifier row of a spell's move as it resolves (CR 608.2n): cause
/// `Resolve`; `gx-core::replace::qual` also reads the move's `b`, nonzero for
/// a spell that did not resolve (CR 608.2b).
pub const RESOLVED: u8 = 9;

/// The qualifier rows of a move from a graveyard, and from a library, any
/// cause ("cards in graveyards can't enter", CR 614.17d):
/// `gx-core::replace::qual` reads the move's from-zone.
pub const FROM_GRAVEYARD: u8 = 13;
/// See [`FROM_GRAVEYARD`].
pub const FROM_LIBRARY: u8 = 14;

/// The [`routine::MADNESS`] argument that makes the entry rebound's.
pub const ARG: u16 = 1;

/// Exec zone code of a hand (`gx_core::exec::zone_code::HAND`) plus one, the
/// value of the cast-from fact of a spell cast from a hand.
const CAST_FROM_HAND: u64 = 2;

/// The CR 702.88a rebound rules entry: a spell's move to a graveyard as it
/// resolves goes to exile instead.
///
/// The wrong engine (scoped point `ReboundNoChoice`) gives it another class
/// than the other effects on the move, so it applies first and its
/// controller is not asked.
pub fn def() -> ReplDef {
    let class = if gx_state::mutant::on("rebound-no-choice") {
        class::BACK_FACE
    } else {
        class::OTHER
    };
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: 1 << ZoneClass::ToGraveyard as u16,
        qualifier: RESOLVED,
        class,
        flags: flags::RULES,
        routine: routine::code(routine::MADNESS, ARG),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Whether the slot `si` holds a rebound spell on the stack that was cast
/// from its owner's hand (CR 702.88a), not a copy or a token (CR 707.10). The
/// wrong engine (scoped point `ReboundIgnoresCastZone`) takes any cast zone.
#[inline]
pub fn here(prog: &dyn Program, facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    slot.zone == zone::stack(facts.n)
        && prog.has_rebound()
        && slot.status & (status::TOKEN | status::COPY) == 0
        && prog.rebound(slot.card, slot.face)
        && facts.slot_facts.get(si).is_some_and(|w| {
            let from = gx_state::facts::get(*w, gx_state::facts::ZONE);
            from == CAST_FROM_HAND || gx_state::mutant::on("rebound-ignores-cast-zone")
        })
}

/// Adds the rebound entry of the spell in slot `si`.
pub(super) fn add(b: &mut Build<'_>, slot: &Slot, si: usize) -> Result<(), DeriveError> {
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let def = def();
    let e = entry_of(&def, src, NIL);
    b.add(&e, def.zq, Some(si))
}
