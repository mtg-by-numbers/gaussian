//! `gx-view::ce`'s static-ability half of the build: every part of every
//! static ability whose source is in a zone it functions in (CR 604.5, 604.6,
//! 611.3), plus the CR 122.1j hone counter's built-in part.
//!
//! A static's entry goes with its source (CR 604.7, 611.3b: no LKI), so this
//! pass reads the slots below the high-water mark and nothing else. Entries
//! are numbered by `effect`, the builder's run counter over the records and
//! these statics together (613.7 tie-break).

use super::build::Builder;
use super::builtin::BUILTIN_ENTRY_COPY_ROUTINE;
use super::part::{self, copy_val, layer};
use super::quiet::{cond_reserve, cond_state};
use super::{ID, head, hone, part_of, push_static_parts, zone_bit_of};
use crate::derive::{DeriveError, Facts, Program};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::status;

/// [`cond_reserve`] of the static `at = (card, face, idx)` of `slot`, and
/// `STATUS_SCOPE` when it is a gate that reads a status of what it counts or of
/// its host (CR 110.5, 506.4, 611.3a): decided in the walk, which walks again when a
/// status moves.
fn kept_reserve(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    slot: (usize, &Slot),
    at: (u16, u8, u8),
    monarch: bool,
) -> Option<u16> {
    let r = cond_reserve(f, prog, slot, at, monarch, &mut b.dyn_codes)?;
    if super::cond::reads_status(prog, r as u8, at)
        && !gx_state::mutant::on("static-gate-status-not-rewalked")
    {
        b.special |= head::special::STATUS_SCOPE;
    }
    Some(r)
}

/// Whether a count gate whose filter reads power or toughness is, under the
/// `static-gate-power-not-rewalked` mutant, left out of the full walk, so a
/// power that moves does not decide it again (CR 611.3a, 613.4).
fn gate_power_unwalked(prog: &dyn Program, reserve: u16, at: (u16, u8, u8)) -> bool {
    reserve as u8 == part::static_cond::CONTROLS_AT_LEAST
        && gx_state::mutant::on("static-gate-power-not-rewalked")
        && prog
            .static_cond_filter(at.0, at.1, at.2)
            .is_some_and(|g| g.chars_reads & gx_prog::op::spec::chars_field::CHARS_PT != 0)
}

/// The Class level in `ctl_base` (CR 717.2d), `0` in a program with no Class.
#[inline(always)]
fn class_level(prog: &dyn Program, ctl_base: u8) -> u8 {
    crate::chars::level_of(prog, ctl_base)
}

/// The zones static `idx` of `slot`'s face functions in (CR 604.5, 604.6), if
/// `here`, the slot's own, is one and the static is on: a Class ability below
/// its level is not there yet, nor an unsolved Case's "solved"
/// ability. `gates` is the slot's Class level, 0 for none, and
/// whether it is an unsolved Case.
#[inline]
fn zones_now(
    f: &Facts<'_>,
    prog: &dyn Program,
    (slot, here): (&Slot, u8),
    (card, face, idx, zones): (u16, u8, u8, u8),
    (level, unsolved): (u8, bool),
) -> Option<u8> {
    if (level != 0 && level < prog.static_min_level(card, face, idx))
        || (unsolved && prog.static_requires_solved(card, face, idx))
    {
        return None;
    }
    let zones = crate::emblem::static_zones(zones, slot, prog, f.n);
    (zones & here != 0).then_some(zones)
}

/// Whether the card in `slot` may have a static that functions there: it is
/// no free slot, phased out or face down, and a card in a seat's library, hand
/// or graveyard (the zones below the battlefield's, `zone::battlefield`) is one
/// `named` has a static for (`Program::statics_off_field`; `None` knows
/// nothing). Most slots of a game stop at the last test.
#[inline]
fn may_function(
    (named, statics): (Option<&[u64]>, Option<&[u64]>),
    slot: &Slot,
    n: usize,
    hidden: u16,
) -> bool {
    let here = |w: &[u64]| part::CardMasks::has(w, slot.card);
    slot.zone != gx_state::zone::NONE
        && slot.status & hidden == 0
        && (slot.zone >= gx_state::zone::battlefield(n) || named.is_none_or(here))
        && statics
            .is_none_or(|w| copy_val::patch(slot.base) != 0 || part::CardMasks::has(w, slot.card))
}

/// The statics of face `face` of `card`: none for a face-down profile, the copiable values of a
/// face-down object, which have no text (CR 708.2a, 707.2).
pub(super) fn statics_of(prog: &dyn Program, card: u16, face: u8) -> &[part::Static] {
    // A sticker sheet's are those of the objects its stickers are on (`super::sticker`).
    if face & copy_val::PROFILE != 0 || prog.has_stickers() && prog.sticker_sheet(card).is_some() {
        &[]
    } else {
        prog.statics(card, face)
    }
}

/// The card and face whose statics the object in slot `si` has (CR 707.2, 611.3a): the copiable
/// values of the entry copy record that scopes it, else its own card and up face. A copy of a
/// face-down object names a face-down profile, which has none ([`statics_of`]). Cost: one scan of the records, which the callers that hold `ce`'s header bit
/// (`copies`) skip when it is clear.
#[inline]
pub(crate) fn source_face(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, si: usize) -> (u16, u8) {
    let v = source_value(f, prog, slot, si);
    let card = copy_val::card(v);
    (
        card,
        crate::chars::printed_face(prog, card, copy_val::face(v)),
    )
}

/// The copiable value that [`source_face`] is of, with the patch that holds the lower components of a merged
/// permanent (CR 702.140e, 707.2).
#[inline]
fn source_value(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, si: usize) -> u32 {
    entry_copy(f, prog, slot, si).unwrap_or_else(|| own_value(slot))
}

/// The copiable value of the object in `slot` under no copy effect.
#[inline(always)]
fn own_value(slot: &Slot) -> u32 {
    copy_val::pack(slot.card, slot.face, copy_val::patch(slot.base))
}

/// The face that `entry`'s static of component `nth` of its source `slot` is on, 0 the top.
pub(crate) fn component_face(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot): (usize, &Slot),
    nth: usize,
) -> Option<(u16, u8)> {
    let patch = copy_val::patch(source_value(f, prog, slot, si));
    crate::chars::lower_faces(prog, f.patches, patch).nth(nth.checked_sub(1)?)
}

/// [`source_face`] of the source slot of entry `e`.
#[inline]
pub(crate) fn entry_face(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, e: &CeEntry) -> (u16, u8) {
    source_face(f, prog, slot, e.src as u16 as usize)
}

/// The copy value of the newest live copy record (a layer-1a part: an entry copy's, or a
/// resolved spell's "becomes a copy", CR 707.2, 613.2a) whose scope holds slot `si`, if any. It
/// may name a face-down profile.
#[inline(never)]
fn entry_copy(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, si: usize) -> Option<u32> {
    // Wrong engine (debug builds only): the copy's statics are the printed card's (CR 707.2).
    if gx_state::mutant::on("entry-copy-statics-printed") {
        return None;
    }
    let me = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let stride = f.locked.len() / ce_scope::SETS as usize;
    let mut best: Option<(u32, u32)> = None;
    // Only the live rows: a board with no record reads the free mask alone.
    for (w, &free) in f.ce_free.iter().enumerate() {
        let mut live = !free;
        while live != 0 {
            let k = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            let Some(r) = f.ce.get(k) else { continue };
            let scoped = r.scope == me
                || ce_scope::set(r.scope).is_some_and(|set| {
                    crate::derive::has(
                        f.locked
                            .get(set * stride..(set + 1) * stride)
                            .unwrap_or(&[]),
                        si,
                    )
                });
            // CR 707.2: a resolved spell's copy effect, as an entry copy, gives the statics of
            // the card it copies. Wrong engine: only an entry copy does.
            let copying = r.routine == BUILTIN_ENTRY_COPY_ROUTINE
                || (!gx_state::mutant::on("copy-statics-entry-record-only")
                    && copies_part(prog, r));
            if scoped && best.is_none_or(|(ts, _)| r.ts >= ts) && copying {
                best = Some((r.ts, copy_val::from_regs(r.regs)));
            }
        }
    }
    let (_, v) = best?;
    // Wrong engine (debug builds only): a copy of a face-down object keeps the printed card's
    // statics (CR 708.2a).
    if copy_val::face(v) & copy_val::PROFILE != 0
        && gx_state::mutant::on("face-down-copy-keeps-printed-statics")
    {
        return None;
    }
    Some(v)
}

/// Whether record `r`'s first part is a layer-1a copy.
fn copies_part(prog: &dyn Program, r: &gx_state::store::d06_layers::CeRecord) -> bool {
    part_of(prog, r.routine, r.part)
        .is_some_and(|p| p.layer == layer::L1A && p.op == part::Op::Copy)
}

/// The characteristics (`chars::SETS_*`) a copy exception gives a value for, to component `nth` (0 the top)
/// on the object in slot `si`: its entry copy record's patch when `copying`
/// finds one, else a token's or copy's own (CR 707.2, 707.10); `0` for none.
#[inline]
fn exception_sets(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot): (usize, &Slot),
    (copying, nth): (bool, usize),
) -> u8 {
    let entry = if copying {
        entry_copy(f, prog, slot, si)
    } else {
        None
    };
    let patch = match entry {
        Some(v) => copy_val::patch(v),
        None => copy_val::patch(slot.base),
    };
    if patch == 0 {
        return 0;
    }
    match nth.checked_sub(1) {
        None => crate::chars::defines(prog, f.patches, copy_val::pack(0, 0, patch)),
        Some(nth) => crate::chars::defines_below(prog, f.patches, (patch, nth)),
    }
}

/// Whether a part of `st` defines a characteristic that `sets` names (CR 604.3,
/// 707.9d): the copy does not have that ability.
fn defines_set(prog: &dyn Program, st: &part::Static, sets: u8) -> bool {
    use crate::chars::{SETS_COLOUR, SETS_CREATURE_TYPES, SETS_SIZE};
    if gx_state::mutant::on("copy-exception-keeps-defining-ability") {
        return false;
    }
    (0..st.parts)
        .filter_map(|i| part_of(prog, st.routine, i))
        .any(|p| {
            p.cda
                && ((p.layer == layer::L4 && sets & SETS_CREATURE_TYPES != 0)
                    || (p.layer == layer::L5 && sets & SETS_COLOUR != 0)
                    || (p.layer == layer::L7A && sets & SETS_SIZE != 0))
        })
}

/// [`source_face`] when a copy effect exists (CR 707.2: a copy has the statics of the card it
/// copies, not its own), else the printed face with no record read.
#[inline(always)]
pub(super) fn face_for(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot): (usize, &Slot),
    copying: bool,
) -> (u16, u8) {
    if copying {
        source_face(f, prog, slot, si)
    } else {
        (
            slot.card,
            crate::chars::printed_face(prog, slot.card, slot.face),
        )
    }
}

/// The faces whose statics the object in slot `si` has, its own first ([`face_for`]): of a merged
/// permanent every component's (CR 702.140e), and of what copies one (CR 707.2, 731.2a).
#[inline]
pub(super) fn faces_for<'a>(
    f: &'a Facts<'_>,
    prog: &'a dyn Program,
    (si, slot): (usize, &Slot),
    copying: bool,
) -> impl Iterator<Item = (u16, u8)> + 'a {
    let v = if copying {
        source_value(f, prog, slot, si)
    } else {
        own_value(slot)
    };
    let card = copy_val::card(v);
    let top = crate::chars::printed_face(prog, card, copy_val::face(v));
    let lower = crate::chars::lower_faces(prog, f.patches, copy_val::patch(v));
    core::iter::once((card, top)).chain(lower)
}

/// Whether `test` holds for some face of [`faces_for`]: for one that copies nothing and has no patch it costs
/// the test alone.
#[inline(always)]
pub(super) fn any_face(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot): (usize, &Slot),
    copying: bool,
    test: impl Fn((u16, u8)) -> bool,
) -> bool {
    if !copying && copy_val::patch(slot.base) == 0 {
        return test(face_for(f, prog, (si, slot), false));
    }
    faces_for(f, prog, (si, slot), copying).any(test)
}

/// [`push_static_parts`], recording the static's conditions (`codes` is the
/// set before them) only when it made an entry: the walk reads no condition
/// for a static with no layer part.
fn push_kept(
    prog: &dyn Program,
    b: &mut Builder<'_>,
    st: &part::Static,
    at: (u32, u32, u8),
    (effect, reserve, codes): (u16, u16, u16),
    walks: bool,
) -> Result<(), DeriveError> {
    let before = b.n;
    push_static_parts(prog, b, st, at, (effect, reserve, 0), walks)?;
    if b.n == before {
        b.dyn_codes = codes;
    }
    Ok(())
}

/// The hone effect of `slot` at `effect` (1 added, 0 none; CR 122.1j): a hone
/// counter on an attached Equipment pumps the creature it equips, a built-in
/// layer-7c effect that is the counter's, not a static ability of the slot
/// (`hone::here` tests the attach link first: one load for every slot that has
/// none). A phased-out or face-down permanent has none (702.26b, 708.2a).
#[inline(always)]
fn add_hone(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    (si, slot): (usize, &Slot),
    (effect, effects): (usize, usize),
) -> Result<usize, DeriveError> {
    if slot.attached == ObjRef::NONE.to_u32() {
        return Ok(0);
    }
    add_hone_attached(f, prog, b, (si, slot), (effect, effects))
}

fn add_hone_attached(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    (si, slot): (usize, &Slot),
    (effect, effects): (usize, usize),
) -> Result<usize, DeriveError> {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 || !hone::here(f, slot) {
        return Ok(0);
    }
    if effect >= effects {
        return Err(DeriveError::Capacity(ID));
    }
    hone::add(b, prog, f, slot, si, effect as u16)?;
    Ok(1)
}

/// The timestamp of a static's effect: its object's (CR 613.7a). Engine
/// point: it is older than every other effect.
#[inline(always)]
fn stamp(slot: &Slot) -> u32 {
    if gx_state::mutant::on("static-stamped-oldest") {
        0
    } else {
        slot.timestamp
    }
}

/// Words of a stack slot bitmap covering up to `n8::S` slots.
const MAX_WORDS: usize = gx_state::store::n8::S.div_ceil(64);

/// Calls `f(si, slot)` in ascending slot order over the public shared zones
/// (`battlefield`, `stack`, `exile`, `command`) when `off_field_empty`, else
/// over `0..facts.slot_high`.
#[inline]
fn for_each_candidate(
    f: &Facts<'_>,
    off_field_empty: bool,
    mut visit: impl FnMut(usize, &Slot) -> Result<(), DeriveError>,
) -> Result<(), DeriveError> {
    if !off_field_empty {
        for (si, slot) in f.slots.iter().take(f.slot_high).enumerate() {
            visit(si, slot)?;
        }
        return Ok(());
    }
    let mut set = [0u64; MAX_WORDS];
    let mut words_hi = 0usize;
    for z in [
        gx_state::zone::battlefield(f.n),
        gx_state::zone::stack(f.n),
        gx_state::zone::exile(f.n),
        gx_state::zone::command(f.n),
    ] {
        for &raw in gx_state::zone::segment(f.order, f.zones, f.index, z) {
            let si = usize::from(raw);
            if si < f.slot_high
                && let Some(w) = set.get_mut(si / 64)
            {
                *w |= 1u64 << (si % 64);
                words_hi = words_hi.max(si / 64 + 1);
            }
        }
    }
    for (wi, &word) in set.iter().take(words_hi).enumerate() {
        let mut m = word;
        while m != 0 {
            let si = wi * 64 + m.trailing_zeros() as usize;
            m &= m - 1;
            if let Some(slot) = f.slots.get(si) {
                visit(si, slot)?;
            }
        }
    }
    Ok(())
}

#[inline(never)]
pub(super) fn add(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    first: usize,
    effects: usize,
) -> Result<(), DeriveError> {
    // CR 702.136a: riot's haste, an effect its mark carries.
    let mut effect = super::riot::add(b, prog, f, first, effects)?;
    // A phased-out permanent's statics do not function (702.26b), and a
    // face-down one has none of its printed abilities (708.2a).
    let (hidden, conds) = (
        status::PHASED_OUT | status::FACE_DOWN,
        prog.has_static_conds(),
    );
    let (monarch, blessing) = cond_state(f, conds);
    b.special |= (u32::from(monarch) * head::special::MONARCH)
        | (u32::from(blessing) << head::special::BLESSING_SHIFT);
    let (statics_on, off_field, mut bases) = (prog.has_statics(), prog.statics_off_field(), 0u8);
    let has_copy = b.special & head::special::COPY != 0;
    let mask = (statics_on && !has_copy)
        .then(|| prog.card_masks().map(|m| m.statics))
        .flatten();
    let off_field_empty = !statics_on || off_field.is_some_and(|w| w.iter().all(|&x| x == 0));
    for_each_candidate(f, off_field_empty, |si, slot| {
        bases |= slot.ctl_base;
        effect += add_hone(f, prog, b, (si, slot), (effect, effects))?;
        if !statics_on || !may_function((off_field, mask), slot, f.n, hidden) {
            return Ok(());
        }
        let here = zone_bit_of(slot.zone, f.n);
        if here == 0 {
            return Ok(());
        }
        // A merged permanent has the statics of every component (CR 702.140e).
        for (nth, (card, face)) in faces_for(f, prog, (si, slot), has_copy).enumerate() {
            add_face_statics(
                (f, prog),
                b,
                (si, slot, here, nth),
                (card, face),
                (has_copy, conds, monarch),
                (&mut effect, effects),
            )?;
        }
        Ok(())
    })?;
    if prog.has_stickers() {
        super::sticker::add(b, prog, f, effect, effects)?;
    }
    b.special |= (u32::from(bases & 0xF != 0) * head::special::CONTROLS)
        | (u32::from(b.dyn_codes != 0) * head::special::DYNAMIC);
    Ok(())
}

/// Pushes each active static of component `(card, face)` of `slot` into `b`.
#[inline]
fn add_face_statics(
    (f, prog): (&Facts<'_>, &dyn Program),
    b: &mut Builder<'_>,
    (si, slot, here, nth): (usize, &Slot, u8, usize),
    (card, face): (u16, u8),
    (has_copy, conds, monarch): (bool, bool, bool),
    (effect, effects): (&mut usize, usize),
) -> Result<(), DeriveError> {
    let statics = statics_of(prog, card, face);
    if statics.is_empty() {
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    let level = class_level(prog, slot.ctl_base);
    let sets = exception_sets(f, prog, (si, slot), (has_copy, nth));
    let unsolved = prog.has_cases() && !gx_state::event::emit::is_solved(slot.ctl_base);
    for (idx, st) in statics.iter().enumerate() {
        if sets != 0 && defines_set(prog, st, sets) {
            continue;
        }
        let Some(zones) = zones_now(
            f,
            prog,
            (slot, here),
            (card, face, idx as u8, st.zones),
            (level, unsolved),
        ) else {
            continue;
        };
        let codes = b.dyn_codes;
        // CR 702.140e, 611.3a: the entry names the component whose static it is.
        let Some(reserve) = (!conds)
            .then_some(0)
            .or_else(|| kept_reserve(f, prog, b, (si, slot), (card, face, idx as u8), monarch))
        else {
            continue;
        };
        let reserve = super::cond::of_component(reserve, nth);
        if *effect >= effects {
            return Err(DeriveError::Capacity(ID));
        }
        let listed = b.n;
        let walks = !gate_power_unwalked(prog, reserve, (card, face, idx as u8));
        push_kept(
            prog,
            b,
            st,
            (src.to_u32(), stamp(slot), zones),
            (*effect as u16, reserve, codes),
            walks,
        )?;
        // A static that lists no entry takes no id: `quiet` sees nothing of it, so
        // the ids after it must not move when it comes or goes.
        *effect += usize::from(b.n != listed);
    }
    Ok(())
}
