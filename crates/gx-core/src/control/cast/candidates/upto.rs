//! `gx-core::control::cast::candidates::upto`: the targets of an "up to N
//! target ..." word (CR 115.1, 601.2c) at the target stages of a cast, an
//! activation and a trigger (CR 602.2b, 603.3d).
//!
//! `Program::up_to_targets` gives a spell's or ability's mask: bit `i` when
//! target `i` may be left unchosen, bit `8 + i` when target `i` continues the
//! word of target `i - 1`. At an optional target the decision also lists
//! `DONE` ([`DONE`]): it leaves that target and the rest of its word unchosen
//! (unwritten, so `stack_word::UNCHOSEN`, never seat 0: a dead register on
//! resolution that counts as no target, CR 608.2b). A later
//! target of a word never repeats an object an earlier one chose (CR 601.2c:
//! one object is chosen once for one word "target"). An optional target with
//! no candidate never makes the spell or ability unchoosable.
//!
//! Cost: a spell or ability whose mask is 0 reads it only where a target has
//! no candidate, or at a later target of a stack object's listing.

use gx_prog::filter::{atom, cmp};
use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use crate::control::{Ctx, GameStore, cast};
use crate::legal::{class, code};

/// The code an optional target's decision lists to leave it unchosen.
pub const DONE: u32 = code(class::DONE, 0);

/// Whether target `i` may be left unchosen under `mask`.
pub(crate) fn optional(mask: u16, i: usize) -> bool {
    i < 8 && mask >> i & 1 != 0
}

/// Whether target `i` continues the word of target `i - 1` under `mask`.
pub(crate) fn continues(mask: u16, i: usize) -> bool {
    i < 8 && mask >> (8 + i) & 1 != 0
}

/// Whether `mask` has any required target continuing an earlier target's word
/// (CR 115.3, 601.2c: continuation bit set in the high byte, optional bit clear).
#[inline]
pub(crate) fn has_required_distinct(mask: u16) -> bool {
    ((mask >> 8) & !mask & 0xFF) != 0
}

/// Whether `mask` has any required continuing target inside `range`.
#[inline]
pub(crate) fn has_required_distinct_in(mask: u16, range: core::ops::Range<usize>) -> bool {
    let lo = range.start.min(8);
    let hi = range.end.min(8);
    if hi <= lo {
        return false;
    }
    let rmask = ((1u16 << hi) - 1) & !((1u16 << lo) - 1);
    (((mask >> 8) & !mask) & rmask) != 0
}

/// One past the last target of the word an amount is divided over (CR 601.2d), for a spell or
/// ability with no modes and up-to mask `mask`: that word is the first and has optional places, so
/// what follows the last optional one is of another word ("any number of targets. Tap two target
/// permanents"), which takes no share and may name the same target again (CR 115.3). 8 when no place is optional.
pub(crate) fn divided_end(mask: u16) -> usize {
    match mask as u8 {
        0 => 8,
        m => 8 - m.leading_zeros() as usize,
    }
}

/// One past the last target of the word of target `i`, among `n` targets.
pub(crate) fn word_end(mask: u16, i: usize, n: usize) -> usize {
    let mut j = i + 1;
    while j < n && continues(mask, j) {
        j += 1;
    }
    j
}

/// The routine of the stack object in slot `me`: its ability's, or its
/// spell's; `None` for any other slot and a delayed or reflexive record.
pub(crate) fn routine_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> Option<u16> {
    let s = cx.g.regions().slots.get(usize::from(me)).copied()?;
    if zone::kind(s.zone, cx.layout_seats()) != zone::ZoneKind::Stack {
        return None;
    }
    let routine = if s.stack_source != 0 {
        s.stack_ability
    } else {
        cx.env.derive.prog.spell(s.card, s.face)?.routine
    };
    (routine & gx_view::trig_index::ABILITY_RECORD == 0).then_some(routine)
}

/// The up-to mask of the stack object in slot `me`: its ability routine's,
/// or its spell's; 0 for any other slot and a delayed or reflexive record.
pub(crate) fn mask_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> u16 {
    let Some(r) = routine_of(cx, me) else {
        return 0;
    };
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(me)).copied();
    match s.and_then(|s| {
        Some((
            crate::control::resolve::effect_of(prog, &s)?,
            s.controller(),
        ))
    }) {
        Some((t, by)) => mask(cx, (t.targets, r), by),
        None => prog.up_to_targets(r),
    }
}

/// The up-to mask of `specs`, the targets of `routine` that `by` chooses. A place for what one
/// opponent controls ([`atom::SEAT_OFFSET`]: "for each player, target ... that player controls") asks
/// for nothing where no such player is in the game (CR 601.2c, 800.4a), so it may be left empty.
pub(crate) fn mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, routine): (&[Target], u16),
    by: u8,
) -> u16 {
    let mut m = cx.env.derive.prog.up_to_targets(routine);
    for (i, t) in specs.iter().take(8).enumerate() {
        let of = t.filter.atoms.iter().take(usize::from(t.filter.atoms_n));
        for a in of.filter(|a| a.kind == atom::SEAT_OFFSET && a.cmp == cmp::EQ) {
            if absent(cx.g, by, a.value) {
                m |= 1 << i;
            }
        }
    }
    m
}

/// Whether the table has no player `offset` seats after `by`.
fn absent<G: GameStore>(g: &mut G, by: u8, offset: i16) -> bool {
    let n = crate::exec::seats(g);
    // Engine point (CR 601.2c, 800.4a): wrong, a place of a player who is not there must be filled.
    if gx_state::mutant::on("absent-player-target-asked") {
        return false;
    }
    let seat = |o: usize| ((usize::from(by) + o) % n.max(1)) as u8;
    usize::try_from(offset).map_or(true, |o| o >= n || crate::exec::each::left(g, seat(o)))
}

/// Engine point (CR 601.2c, 115.3): wrong, a pick of a word, places or a run, may be one that the word has.
#[inline]
pub(in crate::control::cast) fn may_repeat() -> bool {
    gx_state::mutant::on("up-to-target-may-repeat")
}

/// The targets stack object `me` chose earlier in the word of target `i`,
/// when target `i` continues a word: what it may not choose again (CR 601.2c).
pub(crate) fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    i: usize,
) -> Option<([u32; 8], usize)> {
    let mask = mask_of(cx, me);
    if !continues(mask, i) || may_repeat() {
        return None;
    }
    let mut lo = i;
    while lo > 0 && continues(mask, lo) {
        lo -= 1;
    }
    let inc = cx.g.regions().slots.get(usize::from(me))?.incarnation;
    let o = ObjRef {
        slot: me,
        incarnation: inc,
    };
    Some((cast::targets_of(cx.g, o, i), lo))
}

/// Whether answer `v` for target `i` of stack object `o` repeats a target an
/// earlier target of the same word chose (CR 601.2c): the answer is refused.
pub(crate) fn repeats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    v: u32,
    i: usize,
) -> bool {
    taken(cx, o.slot, i).is_some_and(|(t, lo)| t.get(lo..i).is_some_and(|w| w.contains(&v)))
}

/// Lists `DONE` first at target `i` of stack object `me` when it is an "up
/// to" target; true while the sink takes more (the listing goes on).
pub(crate) fn offer_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    i: usize,
    sink: &mut crate::legal::Sink,
) -> Result<bool, crate::control::StepError> {
    let mask = mask_of(cx, me);
    Ok(!optional(mask, i)
        || gx_state::mutant::on("up-to-done-not-offered")
        || (!continues(mask, i) && needs_one())
        || !super::total::allows_done(cx, me, i)?
        || sink.push(DONE))
}

/// Engine point (CR 601.2c, 107.1c): a word of any number needs a first target, at a
/// place (`offer_done`) and at a run word's first pick (`cast::run::list`).
pub(crate) fn needs_one() -> bool {
    gx_state::mutant::on("any-number-needs-one")
}

/// Engine point (CR 115.6, 601.2c): an "up to" target with nothing left to
/// choose is asked anyway, at a cast's and at a trigger's target stage.
pub(crate) fn empty_asked() -> bool {
    gx_state::mutant::on("up-to-empty-target-asked")
}

/// Whether the target decision `list` writes holds `DONE` alone (CR 601.2c,
/// 115.1): an "up to" target with nothing left to choose, which poses no
/// decision. The cast goes on as if `DONE` were chosen, as a trigger's
/// target stage goes past such a target (`trigger::targets`). One listing,
/// stopped at its second code (the first real answer after `DONE`).
pub(crate) fn only_done(
    list: impl FnOnce(&mut crate::legal::Sink) -> Result<(), crate::control::StepError>,
) -> Result<bool, crate::control::StepError> {
    if empty_asked() {
        return Ok(false);
    }
    let mut buf = [0u32; 2];
    let n = {
        let mut sink = crate::legal::Sink::head(&mut buf);
        list(&mut sink)?;
        sink.count()
    };
    Ok(n == 1 && buf[0] == DONE)
}

/// Answers `DONE` at a cast or activation frame (a `CastFrame` at `at` whose
/// stack object is the `u32` at `at + obj`): the target at the cursor and the
/// rest of its word stay unchosen and the cursor moves past them (CR
/// 601.2c). Any other answer, or `DONE` at a target that must be chosen, is
/// refused.
pub(crate) fn answer_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    obj: usize,
    action: u32,
) -> Result<(), crate::control::StepError> {
    use core::mem::offset_of;
    use gx_state::store::d05_cast_resolve::CastFrame;
    let (cursor, n_tgt) = (offset_of!(CastFrame, cursor), offset_of!(CastFrame, n_tgt));
    let o = ObjRef::from_u32(cx.read(at + obj, 4) as u32);
    let (i, n) = (
        cx.read(at + cursor, 1) as usize,
        cx.read(at + n_tgt, 1) as usize,
    );
    let mask = mask_of(cx, o.slot);
    // CR 601.2c: "X target": fewer than X chosen cannot be ended.
    let below = routine_of(cx, o.slot)
        .is_some_and(|r| cast::count::bound(cx, r, at, i) == cast::count::Bound::Below);
    if action != DONE || !optional(mask, i) || below || !super::total::allows_done(cx, o.slot, i)? {
        return Err(crate::control::StepError::OutOfRange);
    }
    cx.set(at + cursor, 1, word_end(mask, i, n) as u64)
}
