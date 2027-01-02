//! Subtypes of a `chars` entry (CR 205.3, 613.1d) and the filter
//! candidate built from an entry (02 "Subtypes in faces and filters").
//!
//! A face's subtype ids are the program's own cells
//! ([`Program::subtypes`]), read through the entry's copy value, so layer 1
//! carries them with the rest of the copiable values (CR 707.2) and a
//! face-down profile has none (708.2). The entry's own eight cells hold a set
//! only once a layer-4 part has changed it, marked by [`ch_flag::SUBTYPES`].
//!
//! Cost: a refresh writes nothing here unless a layer-4 subtype part
//! applies to the slot (then one program lookup and at most eight compares
//! per id); a game with no such effect never reaches this module from the
//! walk. A filter test fills the candidate's cells only when the filter has
//! a subtype atom: one program lookup per candidate tested.

#[path = "worn.rs"]
mod worn;
pub use worn::{fill_host_entry, fill_host_of, fill_worn, fill_worn_walk, worn_now};

use super::pile_faces::value_faces;
use super::{ChEntry, ID, ch_flag, kw};
use crate::ce::part::{Op, Part, Program, copy_val};
use crate::derive::DeriveError;
use gx_prog::filter::{
    self as pf, ALL_CREATURE_TYPES, Candidate, OBJECT_SUBTYPE_CELLS, ObjectSubtypes, atom,
    atom::family, object_subtypes,
};
use gx_prog::subtype_kinds::ty;
use gx_state::store::d11_copy_faces::Patch;

const NONE: ObjectSubtypes = [0; OBJECT_SUBTYPE_CELLS];

/// Engine point (CR 205.1a): wrong, a set card type or subtype is added to
/// the old ones (read by `apply` and [`apply`]).
#[inline(always)]
pub(super) fn set_adds() -> bool {
    gx_state::mutant::on("type-set-read-as-add")
}

/// Engine point (CR 205.3c, 205.3d): wrong, a subtype's kind is not checked
/// against the object's card types.
#[inline(always)]
fn kinds_unread() -> bool {
    gx_state::mutant::on("subtype-kinds-unread")
}

/// The subtype ids of entry `e`: its own cells after a layer-4 change,
/// else its face's through the copy value.
pub fn of(prog: &dyn Program, e: &ChEntry) -> ObjectSubtypes {
    if e.flags & ch_flag::SUBTYPES != 0 {
        return e.subtypes;
    }
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 {
        return face_down(prog, face);
    }
    let card = copy_val::card(e.copy);
    // Engine point (CR 205.3a): wrong, the face's printed subtypes are not read.
    if spell_type_unlisted(prog, card, face) || gx_state::mutant::on("face-subtypes-dropped") {
        return NONE;
    }
    object_subtypes(prog.subtypes(card, face))
}

/// The subtype that a face-down profile `face` lists, none for most (CR 708.2).
#[cold]
pub(super) fn face_down(prog: &dyn Program, face: u8) -> ObjectSubtypes {
    // Engine point (CR 708.2): wrong, only the types that the effect lists count.
    if gx_state::mutant::on("face-down-subtype-dropped") {
        return NONE;
    }
    let mut out = NONE;
    out[0] = prog.face_down_subtype(face & !copy_val::PROFILE);
    out
}

/// Engine points (CR 304.3, 307.3), cold: an instant, or a sorcery, lists no
/// subtype. Debug builds only.
#[inline(always)]
fn spell_type_unlisted(prog: &dyn Program, card: u16, face: u8) -> bool {
    let (i, s) = (
        gx_state::mutant::on("instant-subtypes-unlisted"),
        gx_state::mutant::on("sorcery-subtypes-unlisted"),
    );
    (i || s) && {
        let t = prog.face(card, face).types;
        (i && t & ty::INSTANT != 0) || (s && t & ty::SORCERY != 0)
    }
}

/// Engine point `type-filter-land-hides-others` (CR 300.2), cold: an object
/// that is a land and another card type answers a type test as a land only.
/// Debug builds only.
#[inline(always)]
fn land_types_hide_others(sig: &mut u128) {
    if gx_state::mutant::on("type-filter-land-hides-others") {
        let t = (*sig >> pf::sig::TYPES) & 0xFFFF;
        if t & u128::from(ty::LAND) != 0 {
            *sig = *sig & !(0xFFFFu128 << pf::sig::TYPES) | u128::from(ty::LAND) << pf::sig::TYPES;
        }
    }
}

/// Whether subtype id `id` is a creature type (CR 205.3m): a list names
/// it for creatures or kindred.
pub fn creature_type(prog: &dyn Program, id: u16) -> bool {
    prog.subtype_types(id) & (ty::CREATURE | ty::KINDRED) != 0
}

/// Whether `op` is a layer-4 subtype op, which reads the program.
pub(super) fn is_op(op: Op) -> bool {
    matches!(
        op,
        Op::AddSubtypes
            | Op::RemoveSubtypes
            | Op::SetSubtypes
            | Op::SetCreatureSubtypes
            | Op::ClearLandSubtypes
    )
}

/// The part a record's registers `regs` complete: a layer-4 `SetCreatureSubtypes`
/// or `AddSubtypes` marked `from_regs` is the type its effect's `CHOOSE_VALUE`
/// wrote to `regs[0]` (CR 205.3m, 608.2d, 613.1d); any other part is unchanged.
pub(super) fn with_regs(p: &Part, regs: Option<[i16; 3]>) -> Part {
    match (p.op, p.from_regs, regs) {
        (Op::SetCreatureSubtypes | Op::AddSubtypes, true, Some(r)) => Part {
            arg: u64::from(r[0] as u16),
            ..*p
        },
        _ => *p,
    }
}

/// The ids packed in a part's `arg`, 16 bits each.
fn ids(arg: u64) -> [u16; 4] {
    [
        arg as u16,
        (arg >> 16) as u16,
        (arg >> 32) as u16,
        (arg >> 48) as u16,
    ]
}

/// Whether any non-zero id in `ids` is a basic land subtype (CR 205.3i, 305.6).
pub(crate) fn any_basic_land(prog: &dyn Program, ids: [u16; 4]) -> bool {
    let basics = prog.basic_land_subtypes();
    basics != [0; 5] && ids.into_iter().any(|id| id != 0 && basics.contains(&id))
}

/// Whether layer-4 part `p` sets a land's subtype to one or more basic land
/// types (CR 305.7): removes the land's printed abilities and replaces them
/// with the new basic land types' intrinsic mana abilities. A part that sets the type its source
/// chose may be one.
pub fn is_basic_land_set(prog: &dyn Program, p: &Part) -> bool {
    p.op == Op::AddChosenType && p.arg == crate::ce::part::linked::SET_LAND
        || p.op == Op::SetSubtypes
            && p.arg != ALL_CREATURE_TYPES
            && any_basic_land(prog, ids(p.arg))
}

/// The scenario mutant that leaves a basic-land set's printed abilities in
/// place (CR 305.7): the one site both layer-4 walks read.
pub fn keeps_abilities() -> bool {
    gx_state::mutant::on("basic-land-set-keeps-abilities")
}

/// Whether entry `e` has subtype `id` (CR 205.3, 702.73a): either in its
/// subtype cells or via changeling (`ch_flag::ALL_CREATURE_TYPES`) when `id`
/// is a creature subtype.
pub fn has_subtype(prog: &dyn Program, e: &ChEntry, id: u16) -> bool {
    id != 0
        && (of(prog, e).contains(&id)
            || (e.flags & ch_flag::ALL_CREATURE_TYPES != 0 && prog.is_creature_subtype(id)))
}

/// Whether entry `e` has no subtype that the atom `a` of `f` names ([`pf::Filter::asks_subtype`]), read without a
/// candidate (CR 205.3, 702.73a).
#[inline]
pub fn lacks_subtype(prog: &dyn Program, e: &ChEntry, f: &pf::Filter, a: &pf::Atom) -> bool {
    e.flags & ch_flag::ALL_CREATURE_TYPES == 0 && !f.has_subtype(a, &of(prog, e))
}

/// Expands `base` subtypes against filter `f`'s subtype atoms when `all_creature`
/// (changeling, CR 702.73a) is active; returns `base` unchanged otherwise.
pub fn filter_subtypes(
    prog: &dyn Program,
    base: ObjectSubtypes,
    all_creature: bool,
    f: &pf::Filter,
) -> ObjectSubtypes {
    let shares = reads_host_types(f);
    if !all_creature && !shares {
        return base;
    }
    let mut out = NONE;
    let mut k = 0;
    let mut chosen = false;
    let mut add = |id: u16| {
        if id != 0
            && (base.contains(&id) || prog.is_creature_subtype(id))
            && !out.contains(&id)
            && let Some(cell) = out.get_mut(k)
        {
            *cell = id;
            k += 1;
            return true;
        }
        false
    };
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        match a.kind {
            pf::atom::SUBTYPE => {
                add(a.value as u16);
            }
            // CR 702.73a: the first id of the run the object has or is a
            // creature type; one is enough for `EQ` and rules `NE` out.
            pf::atom::SUBTYPE_IN => {
                for &id in f.subs_run(a.value) {
                    if add(id) {
                        break;
                    }
                }
            }
            // CR 702.73a, 205.3m, 607.2: every chosen type is a creature type,
            // so an object with every creature type carries the sentinel cell
            // that `CHOSEN_TYPE` matches whenever a choice was made.
            pf::atom::CHOSEN_TYPE => chosen = true,
            _ => {}
        }
    }
    if shares {
        return with_cells(creature_types_of(prog, base, all_creature), out);
    }
    if chosen && let Some(cell) = out.get_mut(k) {
        *cell = pf::ALL_CREATURE_SUBTYPE;
    }
    out
}

/// Whether an atom of `f` compares creature types with the source's host or the triggering
/// event's object (CR 205.3m).
fn reads_host_types(f: &pf::Filter) -> bool {
    use pf::host_ref::{
        SHARES_CREATURE_TYPE, SHARES_EVENT_CREATURE_TYPE, SHARES_SOURCE_CREATURE_TYPE, share,
        shared,
    };
    // Every such atom reads what the source is attached to or an earlier target; asked first, for
    // this runs for each object looked at.
    if f.needs & (pf::needs::ATTACHED | pf::needs::TARGETS) == 0 {
        return false;
    }
    f.atoms.iter().take(usize::from(f.atoms_n)).any(|a| {
        a.kind == pf::atom::ALIKE
            || a.kind == pf::atom::HOST_REF
                && (matches!(
                    a.value,
                    SHARES_CREATURE_TYPE | SHARES_EVENT_CREATURE_TYPE | SHARES_SOURCE_CREATURE_TYPE
                ) || shared(a.value).is_some_and(|(p, _)| p == share::CREATURE_TYPE))
    })
}

/// `r` with the cells of `extra` it lacks, while room is left.
fn with_cells(mut r: ObjectSubtypes, extra: ObjectSubtypes) -> ObjectSubtypes {
    for id in extra {
        if id != 0
            && !r.contains(&id)
            && let Some(cell) = r.iter_mut().find(|c| **c == 0)
        {
            *cell = id;
        }
    }
    r
}

/// The creature types in `base` (CR 205.3m), and [`pf::ALL_CREATURE_SUBTYPE`] when
/// `all_creature` (changeling, CR 702.73a): what a creature-type comparison reads.
pub fn creature_types_of(
    prog: &dyn Program,
    base: ObjectSubtypes,
    all_creature: bool,
) -> ObjectSubtypes {
    let mut out = NONE;
    let mut it = out.iter_mut();
    if all_creature
        && !gx_state::mutant::on("changeling-types-unread")
        && let Some(cell) = it.next()
    {
        *cell = pf::ALL_CREATURE_SUBTYPE;
    }
    for id in base
        .into_iter()
        .filter(|&id| id != 0 && prog.is_creature_subtype(id))
    {
        if let Some(cell) = it.next() {
            *cell = id;
        }
    }
    out
}

/// Clears the subtypes and `ALL_CREATURE_TYPES` flag that `Op::SetSubtypes`
/// replaces (CR 205.1a, 205.3d): only subtype kinds that are both requested
/// and match one of `t`'s card types go. Unknown-kind ids (`set_kinds == 0`)
/// fall back to clearing every subtype and `ALL_CREATURE_TYPES`.
fn clear_for_set(
    prog: &dyn Program,
    cur: &mut ObjectSubtypes,
    flags: &mut u8,
    ids: [u16; 4],
    all: bool,
    t: u16,
) {
    if set_adds() {
        return;
    }
    let set_kinds: u16 = if all {
        ty::CREATURE | ty::KINDRED
    } else {
        ids.into_iter()
            .filter(|&i| i != 0)
            .fold(0u16, |acc, id| acc | prog.subtype_types(id))
    };
    if set_kinds == 0 {
        *cur = NONE;
        *flags &= !ch_flag::ALL_CREATURE_TYPES;
        return;
    }
    let replace_kinds = set_kinds & t;
    for c in cur.iter_mut() {
        if *c != 0 && prog.subtype_types(*c) & replace_kinds != 0 {
            *c = 0;
        }
    }
    if replace_kinds & (ty::CREATURE | ty::KINDRED) != 0 {
        *flags &= !ch_flag::ALL_CREATURE_TYPES;
    }
}

/// Clears only land subtypes from `cur` (CR 205.3i, 305.7); creature/artifact/enchantment subtypes stay.
fn clear_land_subtypes(prog: &dyn Program, cur: &mut ObjectSubtypes, flags: &mut u8) {
    if gx_state::mutant::on("clear-land-subtypes-clears-all") {
        *cur = NONE;
        *flags &= !ch_flag::ALL_CREATURE_TYPES;
        return;
    }
    for id in cur.iter_mut() {
        if *id != 0 && prog.subtype_types(*id) & ty::LAND != 0 {
            *id = 0;
        }
    }
}

/// CR 305.7: when `Op::SetSubtypes` sets a land's subtype to one or more basic
/// land types, remove its printed keywords, protection, and printed abilities.
fn strip_for_basic_land(prog: &dyn Program, x: &mut ChEntry, ids: [u16; 4], all: bool, t: u16) {
    if !all && t & ty::LAND != 0 && any_basic_land(prog, ids) && !keeps_abilities() {
        x.protection = 0;
        let mut s = super::sig_of(x);
        super::set_field(&mut s, super::sig::KEYWORDS, 48, 0);
        x.signature = s.to_le_bytes();
        x.flags |= ch_flag::LOST_ALL;
    }
}

/// Applies a layer-4 subtype part to `x` (CR 613.1d, 205.1a, 205.3d):
/// `SetSubtypes` replaces only existing subtypes (and `ALL_CREATURE_TYPES`)
/// whose card-type kinds both are requested and match `x`'s current card
/// types; skips any added or set subtype id whose kind fits none of `x`'s
/// current card types (an id no list names stays), and sets
fn apply_op(
    prog: &dyn Program,
    x: &mut ChEntry,
    cur: &mut ObjectSubtypes,
    p: &Part,
    ids: [u16; 4],
    t: u16,
) {
    let can_all = t & (ty::CREATURE | ty::KINDRED) != 0;
    let all = p.arg == ALL_CREATURE_TYPES;
    match p.op {
        Op::SetSubtypes => {
            clear_for_set(prog, cur, &mut x.flags, ids, all, t);
            if all && can_all {
                x.flags |= ch_flag::ALL_CREATURE_TYPES;
            }
            strip_for_basic_land(prog, x, ids, all, t);
        }
        // CR 205.3m: only the creature types go.
        Op::SetCreatureSubtypes if can_all => {
            for id in cur.iter_mut().filter(|id| creature_type(prog, **id)) {
                *id = 0;
            }
            x.flags &= !ch_flag::ALL_CREATURE_TYPES;
            if all {
                x.flags |= ch_flag::ALL_CREATURE_TYPES;
            }
        }
        // CR 205.3i, 305.7: only the land subtypes go; creature/artifact/enchantment subtypes stay.
        Op::ClearLandSubtypes if t & ty::LAND != 0 => {
            clear_land_subtypes(prog, cur, &mut x.flags);
        }
        Op::AddSubtypes if all && can_all => x.flags |= ch_flag::ALL_CREATURE_TYPES,
        Op::RemoveSubtypes if all => x.flags &= !ch_flag::ALL_CREATURE_TYPES,
        _ => {}
    }
}

/// `ALL_CREATURE_TYPES` only on a creature or kindred. More ids than the cells
/// hold (eight, #1994) is a capacity stall (02 "Limits").
pub(super) fn apply(prog: &dyn Program, x: &mut ChEntry, p: &Part) -> Result<(), DeriveError> {
    let t = super::types(x);
    // Every creature type is a flag, not cells (CR 205.3m, 702.73a): a set
    // replaces it only when creature/kindred types are being replaced, a
    // remove ends it only when it removes every one; CR 205.3d grants it only
    // to creatures and kindred.
    let ids = if p.arg == ALL_CREATURE_TYPES {
        [0; 4]
    } else {
        ids(p.arg)
    };
    let mut cur = of(prog, x);
    apply_op(prog, x, &mut cur, p, ids, t);
    if p.op == Op::RemoveSubtypes {
        for c in cur.iter_mut() {
            if *c != 0 && ids.contains(c) {
                *c = 0;
            }
        }
    } else {
        for id in ids.into_iter().filter(|&i| i != 0) {
            if cur.contains(&id) {
                continue;
            }
            let kind = prog.subtype_types(id);
            if kind != 0 && kind & t == 0 && !kinds_unread() {
                continue;
            }
            let free = cur.iter_mut().find(|c| **c == 0);
            *free.ok_or(DeriveError::Capacity(ID))? = id;
        }
    }
    x.subtypes = cur;
    x.flags |= ch_flag::SUBTYPES;
    Ok(())
}

/// Engine point (CR 702.1d): wrong, a filter's keyword test reads only the
/// printed face's keywords, so a granted keyword does not match. Debug
/// builds only.
#[cold]
fn printed_keywords_only(prog: &dyn Program, e: &ChEntry, sig: u128) -> u128 {
    let face = copy_val::face(e.copy);
    let printed = if face & copy_val::PROFILE != 0 {
        0
    } else {
        prog.face(copy_val::card(e.copy), face).keywords
    };
    let mask = ((1u128 << 48) - 1) << pf::sig::KEYWORDS;
    sig & !mask | (u128::from(printed) << pf::sig::KEYWORDS) & mask
}

/// The filter candidate of entry `e`, the object `obj` (an `ObjRef` as
/// u32): its subtype cells are filled only when `f` tests a subtype, and its
/// commander flag only when `f` tests it (CR 903.3). A live object passes
/// `Some(slot)` to read `is_commander(slot)`; a last-known-information entry
/// passes `None` and reads the snapshotted commander bit in `e.signature`
/// (`status` bit 15, signature bit 79; CR 608.2h, 800.4a).
///
/// `defender` (CR 508.1b) stays [`pf::defender::NONE`]: it is store state the
/// combat table holds, which a layer walk does not have, so a caller that has
/// the store fills it ([`reads_defender`](pf::Filter::reads_defender)).
pub fn candidate(
    prog: &dyn Program,
    e: &ChEntry,
    obj: u32,
    f: &pf::Filter,
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
) -> Candidate {
    candidate_here(prog, e, obj, f, slot)
}

/// [`candidate`] written out in its caller: for the one place that tests every candidate of a
/// target as the choices are listed, where the call and the copy of the answer cost more than the body.
#[inline(always)]
pub fn candidate_here(
    prog: &dyn Program,
    e: &ChEntry,
    obj: u32,
    f: &pf::Filter,
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
) -> Candidate {
    let mut sig = u128::from_le_bytes(e.signature);
    // Test-only wrong engine (CR 205.2b): a type test reads one card type.
    if gx_state::mutant::on("type-filter-reads-last-type") {
        let t = (sig >> pf::sig::TYPES) & 0xFFFF;
        if t != 0 {
            let last = 1u128 << (127 - t.leading_zeros());
            sig = sig & !(0xFFFFu128 << pf::sig::TYPES) | last << pf::sig::TYPES;
        }
    }
    land_types_hide_others(&mut sig);
    if gx_state::mutant::on("keyword-filter-printed-only") {
        sig = printed_keywords_only(prog, e, sig);
    }
    Candidate {
        sig,
        power: e.power,
        toughness: e.toughness,
        mana_value: e.mana_value,
        subtypes: if f.reads_subtypes() {
            filter_subtypes(
                prog,
                of(prog, e),
                e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
                f,
            )
        } else {
            NONE
        },
        obj,
        // Engine point (CR 903.3d): the commander atom passes every object, so
        // a filter naming a commander matches any creature.
        commander: f.reads_commander()
            && match slot {
                Some(s) => {
                    super::is_commander(s)
                        || gx_state::mutant::on("commander-atom-matches-any-creature")
                }
                None => (sig & (1u128 << (pf::sig::STATUS + crate::emblem::STATUS_COMMANDER))) != 0,
            },
        was_cast: 0,
        defender: 0,
        // CR 122.1: the object's counter cells are store state, which a layer
        // walk does not have: a caller that has the store fills it
        // ([`reads_counters`](pf::Filter::reads_counters)).
        counters: 0,
        // CR 702.29b: read from the program by a caller ([`fill_printed`]).
        printed: 0,
        // Per-object this-turn history bits live in the store's facts word;
        // filled by callers with the store when `reads_defender` holds.
        turn_history: 0,
        // CR 301.5, 303.4, 608.2c: the object this candidate is attached to,
        // read from its live slot only when the filter asks.
        attached_to: if f.reads_attached() {
            slot.map_or(0, |s| s.attached)
        } else {
            0
        },
        worn: 0,
        family: 0,
        // CR 201.2a: the name id the object's characteristics hold.
        name: e.name,
        blocked_by: 0,
        // CR 120.3a, 510.2, 122.6: per-turn seat rows are link-pool state a caller
        // with the store fills ([`reads_seat_history`](pf::Filter::reads_seat_history)).
        seat_history: 0,
        desig: 0,
        host: 0,
    }
}

/// Engine point (CR 702.29b, 702.77b): reinforce is seen on a card in a hand alone, cycling on none.
#[inline]
pub(super) fn seen_in_a_hand_alone() -> bool {
    gx_state::mutant::on("printed-ability-hand-only")
}

/// Fills `c.printed` from the program when `f` tests printed ability kinds
/// (CR 702.29b, 702.77b: the ability exists in every zone, so the slot's zone
/// does not matter): one bit test for a filter that does not.
#[inline]
pub fn fill_printed(
    c: &mut Candidate,
    f: &pf::Filter,
    prog: &dyn Program,
    patches: &[Patch],
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
) {
    if f.reads_printed()
        && let Some(s) = slot
        && !(seen_in_a_hand_alone() && s.zone != gx_state::zone::hand(usize::from(s.owner())))
    {
        // Cycling can be lost, so the entry answers for it ([`super::abilities`]).
        c.printed =
            prog.printed_abilities(s.card, s.face) & !(atom::printed::NOW | atom::printed::CYCLING);
        // CR 707.8a, 712.1: a card's own faces, a token's by what made it, never a melded permanent.
        if !gx_state::mutant::on("double-faced-unread") && super::copy::two_faced(prog, patches, s)
        {
            c.printed |= atom::printed::TWO_FACES;
        }
        // Engine point (CR 702.77b): reinforce is lost in a library and on the
        // battlefield (zone numbers 3k).
        if s.zone % 3 == 0 && gx_state::mutant::on("reinforce-lost-in-library-and-battlefield") {
            c.printed &= !pf::atom::printed::REINFORCE;
        }
    }
}

/// Fills `c.counters` from `slot`'s counter cells when `f` counts counters
/// (CR 122.1): one bit test for a filter that does not. A candidate with no
/// live slot keeps 0.
#[inline]
pub fn fill_counters(
    c: &mut Candidate,
    f: &pf::Filter,
    pool: &[gx_state::store::d01_store_identity_zones::CounterCell],
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
) {
    if f.reads_counters()
        && let Some(s) = slot
    {
        c.counters = crate::sba_cand::filter_count(pool, s, f.counter_kind());
    }
}

/// After a layer-4 part set or removed card types, leaving `types` (CR 205.1a,
/// 205.1b, 205.3d): the subtypes that fit none of them go, and so does "every
/// creature type" once the object is no creature or kindred. A subtype no list
/// names stays.
pub(super) fn retain_fitting(prog: &dyn Program, x: &mut ChEntry, types: u16) {
    if types & (ty::CREATURE | ty::KINDRED) == 0 {
        x.flags &= !ch_flag::ALL_CREATURE_TYPES;
    }
    let mut cur = of(prog, x);
    let mut gone = false;
    for c in cur.iter_mut().filter(|c| **c != 0) {
        let kind = prog.subtype_types(*c);
        if kind != 0 && kind & types == 0 && !kinds_unread() {
            *c = 0;
            gone = true;
        }
    }
    if gone {
        x.subtypes = cur;
        x.flags |= ch_flag::SUBTYPES;
    }
}

// Keyword families (CR 702.51a): see `fill_family`; every site that fills the
// printed kinds fills these too, since the two atoms share one need bit.

/// The [`family`] bits of the face `(card, face)` has, of a card or a spell with that face up.
pub fn families(prog: &dyn Program, card: u16, face: u8) -> u16 {
    u16::from(low_families(prog, card, face)) | late_families(prog, card, face)
}

/// What a filter `f` asks of the families and the words of the face `(card, face)`, for a card or a
/// spell that has no entry: it has what the face says ([`fill_family`] for one that has an entry).
pub fn face_family(prog: &dyn Program, f: &pf::Filter, card: u16, face: u8) -> u8 {
    let mut of = families(prog, card, face);
    if prog.face(card, face).keywords & (kw::HEXPROOF | kw::HEXPROOF_FROM) != 0 {
        of |= family::ANY_HEXPROOF;
    }
    let words = match f.asked_words() {
        0 => 0,
        _ => f.word_byte(prog.words(card, face) | walk_word(prog.face(card, face).landwalk)),
    };
    f.family_byte(of) | words
}

/// The word of the landwalk byte `walk` ([`family::word::ISLANDWALK`]).
fn walk_word(walk: u8) -> u16 {
    /// The Island among the basic land types of a landwalk byte.
    const ISLAND: u8 = 1 << 1;
    // Wrong engines (CR 702.14a): any landwalk is islandwalk; no landwalk is read.
    let island =
        walk & ISLAND != 0 || walk != 0 && gx_state::mutant::on("any-landwalk-is-islandwalk");
    if !island || gx_state::mutant::on("landwalk-word-unread") {
        return 0;
    }
    1 << family::word::ISLANDWALK
}

/// Warp and disturb: a casting record of the face says it (CR 702.185a, 702.146a). Mutate: the card's layout
/// (CR 702.140a).
fn late_families(prog: &dyn Program, card: u16, face: u8) -> u16 {
    let mut out = 0;
    let rider = prog.alt_rider(card, face);
    // Engine point: any rider of an alternative cost is read as warp's.
    if rider == gx_prog::casting::rider::WARP
        || (rider != 0 && gx_state::mutant::on("any-rider-reads-as-warp"))
    {
        out |= family::WARP;
    }
    for c in super::level::casting_active(prog, card, face) {
        // Engine point: every cast from a graveyard is read as disturb.
        if c.disturb() || (c.yard_cost() && gx_state::mutant::on("yard-cost-reads-as-disturb")) {
            out |= family::DISTURB;
        }
    }
    // Engine point (CR 702.140a): wrong, no card is found to have mutate.
    if prog.layout(card) == crate::ce::part::layout::MUTATE
        && !gx_state::mutant::on("family-filter-mutate-unread")
    {
        out |= family::MUTATE;
    }
    out
}

/// The families among the keyword bits `kws`.
fn keyword_families(kws: u64) -> u8 {
    [
        (family::UNEARTH, kw::UNEARTH),
        (family::MORPH, kw::MORPH),
        (family::SUSPEND, kw::SUSPEND),
        (family::KICKER, kw::KICKER),
    ]
    .iter()
    .filter(|(_, mask)| kws & mask != 0)
    .fold(0, |m, (bit, _)| m | bit)
}

/// The [`family`] bits of the first byte.
fn low_families(prog: &dyn Program, card: u16, face: u8) -> u8 {
    let mut out = 0;
    // CR 702.51a: a record that taps creatures to pay.
    if super::level::casting_active(prog, card, face)
        .any(|c| c.tap_pay() && c.per_types & super::CREATURE != 0)
    {
        out |= family::CONVOKE;
    }
    // CR 702.84a, 702.37a, 702.62a, 702.33a: the keyword the face itself has (its
    // signature bit, carried by the copy value in every zone).
    out |= keyword_families(prog.face(card, face).keywords);
    // CR 107.3: {X} in the mana cost. CR 716.1: the card has an Adventure, whichever of its
    // two sets of characteristics the object has now.
    if prog.spell(card, face).is_some_and(|s| s.x > 0) {
        out |= family::HAS_X;
    }
    if prog.layout(card) == crate::ce::part::layout::ADVENTURE {
        out |= family::ADVENTURE;
    }
    // CR 702.34a: a record that lets its owner cast it from their graveyard.
    // A wrong read counts the other keywords' faces as flashback too.
    let any = gx_state::mutant::on("family-filter-flashback-reads-other-keywords")
        && out & (family::UNEARTH | family::MORPH | family::SUSPEND) != 0;
    // CR 702.196a: beam me up casts the same way and is no flashback; the wrong engine
    // (point `beam-up-reads-as-flashback`) finds it too.
    let keyword = |c: &gx_prog::casting::Casting| {
        c.flashback_keyword()
            || (c.flashback() && gx_state::mutant::on("beam-up-reads-as-flashback"))
    };
    if (any || super::level::casting_active(prog, card, face).any(keyword))
        && !gx_state::mutant::on("family-filter-flashback-unread")
    {
        out |= family::FLASHBACK;
    }
    out
}

/// Fills what the `FACT` and this-turn atoms read from facts word `w` (CR 109.3) and from
/// `paid`, the option bits of the object's slot (CR 601.2b), which ride at the free bit.
#[inline]
pub fn fill_facts(c: &mut Candidate, w: u64, paid: u16) {
    const PAID: u8 = 1 << (gx_prog::filter::atom::fact::PAID_OPTION - 16);
    const HARNESSED: u16 = 1 << gx_prog::filter::atom::fact::HARNESSED;
    let harnessed = gx_state::facts::get(w, gx_state::facts::HARNESSED) != 0;
    let desig = gx_state::facts::get(w, gx_state::facts::DESIG) as u16;
    c.desig = (desig & !HARNESSED) | (u16::from(harnessed) * HARNESSED);
    // CR 601.2a, 707.10: 0 is put onto the battlefield, a token or a copy.
    c.was_cast = if gx_state::mutant::on("was-cast-true-when-put") {
        2
    } else {
        gx_state::facts::was_cast_code(w)
    };
    c.turn_history = gx_state::facts::turn_history_byte(w) | (u8::from(paid != 0) * PAID);
}

/// The option bits of the object in slot `s` (`cast_flags & kick::MASK`, CR 702.33d): an ability
/// on the stack has none, whatever its source has.
#[inline]
pub fn paid_options(s: &gx_state::store::d01_store_identity_zones::Slot) -> u16 {
    if s.stack_source == 0 {
        s.cast_flags & gx_prog::casting::kick::MASK
    } else {
        0
    }
}

/// Where what an object has beside the values of its entry is kept.
#[derive(Clone, Copy, Default)]
pub struct Texts<'a> {
    /// The view's `chars_spill`: the abilities that effects gave the objects (CR 113.10).
    spill: &'a [u8],
    /// The store's patches, which name the cards under a merged one (CR 702.140e).
    patches: &'a [Patch],
}

/// Without the patches the lower cards of a merged permanent are not read.
impl<'a> From<&'a [u8]> for Texts<'a> {
    fn from(spill: &'a [u8]) -> Self {
        Self {
            spill,
            patches: &[],
        }
    }
}

impl<'a> From<(&'a [u8], &'a [Patch])> for Texts<'a> {
    fn from((spill, patches): (&'a [u8], &'a [Patch])) -> Self {
        Self { spill, patches }
    }
}

/// Fills `c.family` from the copy value of `e`, the object's entry (live, or
/// held by last-known information), when `f` tests a keyword family
/// (CR 702.51a), and the abilities it has now when `f` tests those ([`super::abilities`]): one bit
/// test for a filter that does neither. A face-down object
/// has the profile's face, which has none (CR 708.2a). `texts` holds the view's `chars_spill`, where the
/// abilities an effect gave the object stand (CR 113.10), and empty for one that is gone, whose given
/// abilities are not kept; and the patches, which name the cards under a merged one (CR 702.140e).
#[inline]
pub fn fill_family<'a>(
    c: &mut Candidate,
    f: &pf::Filter,
    texts: impl Into<Texts<'a>>,
    prog: &dyn Program,
    e: &ChEntry,
) {
    if !f.reads_printed() {
        return;
    }
    let texts = texts.into();
    let given = (super::abilities::Given::Pool(texts.spill), texts.patches);
    super::abilities::fill(c, f, prog, e, given);
    fill_families(c, f, given, prog, e);
}

/// Fills `c.family` alone: [`fill_family`] in the layer walk, which fills the abilities by its own
/// records. A scope asks for no family but a word (`gx-compile::filter::family`), a count of cards in exile may.
#[inline]
pub(super) fn fill_families(
    c: &mut Candidate,
    f: &pf::Filter,
    (given, patches): (super::abilities::Given<'_>, &[Patch]),
    prog: &dyn Program,
    e: &ChEntry,
) {
    if f.reads_family() && !gx_state::mutant::on("family-filter-reads-nothing") {
        // CR 113.10, 613.1f: a keyword it has now, whether printed or given.
        let mut of = u16::from(keyword_families(super::keywords(e)));
        for (i, (card, face)) in value_faces(prog, patches, e.copy).enumerate() {
            let printed = families(prog, card, face);
            // CR 613.1f: an object that lost its abilities keeps none of these but {X} in its cost
            // and its Adventure, which are no abilities.
            let lost = super::abilities::lost_all(e);
            let kept = u16::from(family::HAS_X | family::ADVENTURE);
            // Of a card under a merged card its abilities alone count (CR 702.140e, 731.2a).
            of |= match (lost, i) {
                (true, 0) => printed & kept,
                (true, _) => 0,
                (false, 0) => printed,
                (false, _) => printed & !kept,
            };
        }
        // CR 702.11d, 613.1f: a layered keyword, so never what the face prints. Engine point: only
        // the plain one counts.
        let from = match gx_state::mutant::on("any-hexproof-misses-hexproof-from") {
            true => 0,
            false => kw::HEXPROOF_FROM,
        };
        if super::keywords(e) & (kw::HEXPROOF | from) != 0 {
            of |= family::ANY_HEXPROOF;
        }
        c.family = f.family_byte(of);
        // CR 702.34a: a card given flashback has it.
        if e.granted != 0
            && let super::abilities::Given::Pool(spill) = given
            && super::granted::flashback(prog, spill, e)
        {
            c.family |= f.family_byte(u16::from(family::FLASHBACK));
        }
        if f.asked_words() != 0 {
            c.family |= f.word_byte(words_now(prog, (given, patches), e));
        }
    }
}

/// Whether the object of `e` has the flashback its own face prints (CR 702.34a): none face down (CR 708.2a),
/// nor once it lost its abilities (CR 613.1f). One that was given to it is not read.
pub(super) fn prints_flashback(prog: &dyn Program, e: &ChEntry) -> bool {
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 || super::abilities::lost_all(e) {
        return false;
    }
    let card = copy_val::card(e.copy);
    let printed = families(prog, card, super::printed_face(prog, card, face));
    printed & u16::from(family::FLASHBACK) != 0
}

/// The words ([`family::word`]) the object of `e` has now: those of its face while it has its
/// abilities, and those it was given (CR 113.10, 613.1f).
#[cold]
#[inline(never)]
fn words_now(
    prog: &dyn Program,
    (given, patches): (super::abilities::Given<'_>, &[Patch]),
    e: &ChEntry,
) -> u16 {
    let printed = if super::abilities::lost_words(e) {
        0
    } else {
        let faces = value_faces(prog, patches, e.copy);
        faces.fold(0, |m, (card, face)| m | prog.words(card, face))
    };
    // Engine point (CR 113.10): only the printed words count.
    let mut has = printed;
    if !gx_state::mutant::on("given-words-unread") {
        given.each(e, |r| has |= super::granted::words(prog, r));
    }
    super::granted::each_landwalk(prog, (given, patches), e, |b| has |= walk_word(b));
    has
}

/// [`fill_printed`] and [`fill_family`] for a candidate whose entry is `e`:
/// the two atoms share one need bit, so a site that fills one fills both.
#[inline]
pub fn fill_face<'a>(
    c: &mut Candidate,
    f: &pf::Filter,
    (texts, prog): (impl Into<Texts<'a>>, &dyn Program),
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
    e: &ChEntry,
) {
    let texts = texts.into();
    fill_printed(c, f, prog, texts.patches, slot);
    fill_family(c, f, texts, prog, e);
}
