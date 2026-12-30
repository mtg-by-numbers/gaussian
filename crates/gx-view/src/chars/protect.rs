//! Protection from a quality (CR 702.16a-e): the one test targeting,
//! blocking, damage prevention and attachment share.
//!
//! The colour and everything bits are tested inline; a face with
//! `PROTECTION_FILTERED` also reads the filters `Program::protection_filters`
//! serves, on a cold path, so a game with no filtered protection pays one bit
//! test. A grant of protection from a quality (an Aura's "enchanted creature
//! has protection from artifacts", CR 613.1f) sits in the object's grant
//! chain of the `chars` spill pool, and the same cold path tests its filters
//! (`Program::granted_protection_filter`). Design: [10-combat](../../../../docs/hld/10-combat.md).

use super::sig::{self, set_field};
use super::{
    Kept, PROTECTION_EVERYTHING, PROTECTION_FILTERED, candidate, colour_byte, colours, protection,
};
use crate::ce::part::{Face, Program, copy_val};
use gx_prog::filter::{self, FilterCx};
use gx_state::store::d06_layers::ChEntry;

/// Where the qualities of an object's protections are, past its entry: the `chars_spill` region, which holds the
/// granted ones, and the patch pool, by which a merged permanent has those of its lower cards (CR 702.140e).
pub type Given<'a> = (&'a [u8], &'a [gx_state::store::d11_copy_faces::Patch]);

/// Whether `protected` has protection from the object `source` (its `chars`
/// entry, or a last-known-information image; `source_obj` is its object
/// reference; `spill` is where the qualities of `protected` are held): from everything (CR 702.16j), from one of its colours, or from
/// a quality a printed filter names (CR 702.16a). `cx.controller` is the
/// protected permanent's controller.
#[inline]
pub fn protected_from(
    prog: &dyn Program,
    spill: Given<'_>,
    protected: &ChEntry,
    source: &ChEntry,
    source_obj: u32,
    cx: &FilterCx,
) -> bool {
    removes(prog, spill, protected, (source, source_obj), cx, None)
}

/// Whether `protected` has protection from the player `by` (CR 702.16k), who controls a spell or
/// ability that would target it, whoever controls the source: only a quality that names players
/// alone speaks of them.
#[cold]
pub fn protected_from_player(
    prog: &dyn Program,
    spill: Given<'_>,
    protected: &ChEntry,
    by: u8,
    cx: &FilterCx,
) -> bool {
    if protection(protected) & PROTECTION_FILTERED == 0 {
        return false;
    }
    let Some(theirs) = theirs(by) else {
        return false;
    };
    let of_player = |f: &filter::Filter| f.is_of_player();
    filtered(prog, spill, protected, (&theirs, 0), cx, None, of_player)
}

/// Whether `f`, a quality that names players alone, takes the player `by` (CR 702.16k).
#[cold]
pub fn is_theirs(prog: &dyn Program, f: &filter::Filter, by: u8, cx: &FilterCx) -> bool {
    theirs(by).is_some_and(|e| filter::test(f, &candidate(prog, &e, 0, f, None), cx))
}

/// An object of which no more is known than that the player `by` controls it.
#[cold]
fn theirs(by: u8) -> Option<ChEntry> {
    // Engine point (wrong, CR 702.16k): only who controls the source of the ability counts.
    if gx_state::mutant::on("protection-from-a-player-asks-the-source-alone") {
        return None;
    }
    let mut e = ChEntry::ZERO;
    super::controlled_by(&mut e, by);
    Some(e)
}

/// Whether a protection of `protected` removes the attachment `source` in slot `aura`, an Aura there
/// (CR 702.16c, 702.16n): [`protected_from`] but for the grants that do not remove it. Another
/// protection from the same quality does.
#[inline]
pub(crate) fn removes(
    prog: &dyn Program,
    spill: Given<'_>,
    protected: &ChEntry,
    source: (&ChEntry, u32),
    cx: &FilterCx,
    aura: Option<u16>,
) -> bool {
    let p = protection(protected);
    if p & (PROTECTION_EVERYTHING | colours(source.0) & 0x1f) != 0 {
        return true;
    }
    p & PROTECTION_FILTERED != 0 && filtered(prog, spill, protected, source, cx, aura, |_| true)
}

/// Whether a grant that keeps `kept` lets the Aura in slot `aura` stay (CR 702.16n).
fn stays(kept: Kept, aura: Option<u16>) -> bool {
    aura.is_some_and(|at| match kept {
        Kept::None => false,
        // Engine point (wrong): a grant for its own Aura keeps every Aura.
        Kept::In(slot) => slot == at || gx_state::mutant::on("protection-keeps-other-auras"),
        Kept::Auras => true,
    })
}

/// The filter half of [`protected_from`], over the qualities that `asked` takes.
#[cold]
#[inline(never)]
fn filtered(
    prog: &dyn Program,
    spill: Given<'_>,
    protected: &ChEntry,
    (source, source_obj): (&ChEntry, u32),
    cx: &FilterCx,
    aura: Option<u16>,
    asked: fn(&filter::Filter) -> bool,
) -> bool {
    let test = |f: &filter::Filter| {
        asked(f) && filter::test(f, &candidate(prog, source, source_obj, f, None), cx)
    };
    // CR 702.140e: a merged permanent's are those of every card it has.
    let mut own = super::value_faces(prog, spill.1, protected.copy);
    if own.any(|(card, face)| prog.protection_filters(card, face).iter().any(test)) {
        return true;
    }
    // CR 702.16a, 613.1f: a quality a layer-6 grant names.
    if gx_state::mutant::on("granted-protection-ignored") {
        return false;
    }
    if super::granted_protections(spill.0, protected.spill, protected.granted)
        .filter(|&(_, kept)| !stays(kept, aura))
        .filter_map(|(id, _)| prog.granted_protection_filter(id))
        .any(test)
    {
        return true;
    }
    // CR 607.2d, 702.16a, 613.1f: a granted quality reading its granter's entry choice.
    if gx_state::mutant::on("granted-chosen-type-ignored") {
        return false;
    }
    super::granted_protections_chosen(spill.0, protected.spill, protected.granted).any(
        |(id, m, kept)| {
            if stays(kept, aura) {
                return false;
            }
            let Some(f) = prog.granted_protection_filter(id) else {
                return false;
            };
            let mut gcx = *cx;
            super::chosen::set_cx(&mut gcx, m);
            // CR 702.16k: "each of your opponents" are those of the player whose static or effect grants it.
            // Engine point (wrong): of the player who controls the protected permanent now.
            if let Some(you) = m.seat()
                && f.is_of_opponents()
                && !gx_state::mutant::on("granted-protection-from-its-controllers-opponents")
            {
                gcx.controller = you;
            }
            asked(f) && filter::test(f, &candidate(prog, source, source_obj, f, None), &gcx)
        },
    )
}

/// Whether `protected` has protection from a quality that compares a mana value, printed or
/// granted (CR 702.16a): whether a spell may target it can then change with its X (202.3e).
pub fn protected_by_value(prog: &dyn Program, spill: Given<'_>, protected: &ChEntry) -> bool {
    if protection(protected) & PROTECTION_FILTERED == 0 {
        return false;
    }
    let value = |f: &filter::Filter| {
        let atoms = f.atoms.iter().take(usize::from(f.atoms_n));
        atoms.into_iter().any(|a| match a.kind {
            filter::atom::MANA_VALUE => true,
            // Engine point (CR 202.3e): wrong, X is taken not to change an odd or even value.
            filter::atom::CHOSEN_QUALITY => {
                a.value == i16::from(filter::atom::quality::PARITY)
                    && !gx_state::mutant::on("parity-ignores-x")
            }
            _ => false,
        })
    };
    let mut own = super::value_faces(prog, spill.1, protected.copy);
    let (at, n) = (protected.spill, protected.granted);
    own.any(|(card, face)| prog.protection_filters(card, face).iter().any(value))
        || super::granted_protections(spill.0, at, n)
            .map(|(id, _)| id)
            .chain(super::granted_protections_chosen(spill.0, at, n).map(|(id, ..)| id))
            .filter_map(|id| prog.granted_protection_filter(id))
            .any(value)
}

/// The entry of the face or face-down profile that copy value `v` names, exceptions apart
/// (CR 707.2, 708.2a), for an object that has no `chars` entry.
pub fn value_entry(prog: &dyn Program, v: u32) -> ChEntry {
    entry_of(&super::face_of(prog, v), v)
}

/// The entry of a card with no `chars` entry (one in a hand, about to be
/// cast), read from its printed face: what [`protected_from`] tests as a
/// source (CR 702.16a, 105.1, 202.3).
pub fn face_entry(prog: &dyn Program, card: u16, face: u8) -> ChEntry {
    entry_of(&prog.face(card, face), copy_val::pack(card, face, 0))
}

/// The entry of face values `f`, whose copy value is `v`.
fn entry_of(f: &Face, v: u32) -> ChEntry {
    let mut s = 0u128;
    set_field(&mut s, sig::TYPES, 16, u64::from(f.types));
    set_field(&mut s, sig::SUPER, 8, u64::from(f.supertypes));
    set_field(&mut s, sig::COLOURS, 8, colour_byte(u64::from(f.colours)));
    let mut e = ChEntry::ZERO;
    e.signature = s.to_le_bytes();
    e.power = f.power;
    e.toughness = f.toughness;
    e.mana_value = f.mana_value;
    e.copy = v;
    e
}
