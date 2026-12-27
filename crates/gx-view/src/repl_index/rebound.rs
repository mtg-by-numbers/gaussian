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
//! Beside it, the entry of a spell whose cast said "if that spell would be put into a graveyard,
//! exile it instead" (CR 614.1a; `facts::INTO_EXILE`): the same redirect with no trigger, however
//! the spell leaves the stack for a graveyard, countered or resolved. And the entry of a spell
//! whose buyback cost was paid (CR 702.27a; `facts::BUYBACK`): "put this spell into its owner's hand instead of into
//! that player's graveyard as it resolves" ([`buyback_def`]).
//!
//! Cost: one zone compare per slot rebuilt, and the program's flag tests only for a
//! slot on the stack, while no card has rebound or an alternative cost's rider.

pub use super::qual::{FROM_GRAVEYARD, FROM_LIBRARY, RESOLVED};
use super::{Build, NIL, ReplDef, class, entry_of, filter, flags, routine};
use crate::ce::part::Program;
use crate::derive::{DeriveError, Facts};
pub use gx_prog::repl::rebound::ARG;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneClass, status};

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

/// The entry of a spell exiled instead of being put into a graveyard (CR 614.1a).
pub const fn into_exile_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: 1 << ZoneClass::ToGraveyard as u16,
        qualifier: super::qual::ANY,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::REDIRECT, routine::ZONE_EXILE),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// Engine point (CR 614.1a): the "instead" a resolution or a cast wrote as a mark is not read.
#[inline(always)]
pub fn instead_ignored() -> bool {
    gx_state::mutant::on("leaves-exiled-ignored")
}

/// The entry of a spell with its buyback cost paid: as it resolves it goes to its owner's hand
/// instead of the graveyard (CR 702.27a). One that does not resolve does not (CR 608.2b).
pub fn buyback_def() -> ReplDef {
    // The wrong engine (scoped point `BuybackIgnoresResolution`) returns one that did not resolve.
    let resolved = !gx_state::mutant::on("buyback-ignores-resolution");
    ReplDef {
        qualifier: if resolved { RESOLVED } else { super::qual::ANY },
        routine: routine::code(routine::ZONE_REPL, routine::SPELL_TO_HAND),
        ..into_exile_def()
    }
}

/// The facts word of the spell in slot `si`: 0 off the stack, and for a copy or a token, which was not
/// the card cast (CR 707.10).
#[inline]
fn cast_facts(facts: &Facts<'_>, slot: &Slot, si: usize) -> u64 {
    if slot.zone != zone::stack(facts.n) || slot.status & (status::TOKEN | status::COPY) != 0 {
        return 0;
    }
    facts.slot_facts.get(si).copied().unwrap_or(0)
}

/// Whether slot `si` holds a spell with an entry of this file.
#[inline]
pub fn here(prog: &dyn Program, facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    slot.zone == zone::stack(facts.n) && own(prog, facts, slot, si).next().is_some()
}

/// The entries of this file that slot `si`'s spell has, in the order of the index.
#[inline]
pub fn own(
    prog: &dyn Program,
    facts: &Facts<'_>,
    slot: &Slot,
    si: usize,
) -> impl Iterator<Item = ReplDef> {
    let word = cast_facts(facts, slot, si);
    let fact = |f| gx_state::facts::get(word, f) != 0;
    [
        rebounds(prog, facts, slot, si).then(def),
        (fact(gx_state::facts::INTO_EXILE) && !instead_ignored()).then(into_exile_def),
        fact(gx_state::facts::BUYBACK).then(buyback_def),
    ]
    .into_iter()
    .flatten()
}

/// Whether the slot `si` holds a rebound spell on the stack that was cast
/// from its owner's hand (CR 702.88a), not a copy or a token (CR 707.10). The
/// wrong engine (scoped point `ReboundIgnoresCastZone`) takes any cast zone.
#[inline]
fn rebounds(prog: &dyn Program, facts: &Facts<'_>, slot: &Slot, si: usize) -> bool {
    slot.zone == zone::stack(facts.n)
        && prog.has_rebound()
        && slot.status & (status::TOKEN | status::COPY) == 0
        && prog.rebound(slot.card, slot.face)
        && facts.slot_facts.get(si).is_some_and(|w| {
            let from = gx_state::facts::get(*w, gx_state::facts::ZONE);
            from == CAST_FROM_HAND || gx_state::mutant::on("rebound-ignores-cast-zone")
        })
}

/// Adds the entries of the spell in slot `si`.
pub(super) fn add(
    b: &mut Build<'_>,
    (prog, facts): (&dyn Program, &Facts<'_>),
    slot: &Slot,
    si: usize,
) -> Result<(), DeriveError> {
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    for def in own(prog, facts, slot, si) {
        b.add(&entry_of(&def, src, NIL), def.zq, Some(si))?;
    }
    Ok(())
}
