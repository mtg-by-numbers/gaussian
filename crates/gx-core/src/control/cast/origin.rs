//! `gx-core::control::cast::origin`: where a spell is cast from and where it goes (CR 601.2a, 601.2b, 608.2n, 702.34a).
//!
//! Called from four lines of the shared casting: [`list`] offers the casts
//! from another zone after the printed casts of `cast::list`,
//! [`wants_announce`] and [`announce`] add nothing to the announce stage (a
//! permission at the card's own cost has no decision to pose), and
//! [`leave_to`] names exile for a spell cast with flashback when it leaves
//! the stack for its owner's graveyard.
//!
//! **Flashback** (CR 702.34a): a card whose face has a
//! [`gx_prog::casting::Casting`] with [`gx_prog::casting::flag::FLASHBACK`] is
//! offered from its owner's graveyard as a cast whose operand names the
//! cast-as mode [`FLASHBACK`] (a value of the stack object's `cast_as` byte,
//! which `PushSpell` writes from the operand). The listing tests what the
//! printed cast tests (timing, targets, the pool and what could be made pays
//! the total) with the permission's cost in place of the mana cost (CR
//! 118.9), under the battlefield's cost modifiers. The mode stays on the
//! stack object, and [`leave_to`] reads it.
//!
//! [`base`] is the cost stage `TOTAL` locks for such a spell (`cast/total.rs`
//! and `announce::x_max` call it), so a permission at its own cost is priced
//! right and `gx_compile::casting::TOTAL_HOOK` is true.
//!
//! Cost: with no casting record in the program (`has_casting` false), one
//! program read per listing. With some, one walk of the seat's graveyard
//! per listing, and the printed cast's tests for the cards that have a
//! flashback record. A per-seat bit "its graveyard holds a card with a
//! record", kept by the `ZoneMove` fold, would make the walk free when it
//! holds none.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::mem::offset_of;

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::ce::part::layout;
use gx_view::chars;

use super::candidates::targets_feasible;
use super::{
    Listing, SlotWalk, costmods, header_byte, locked_total, main_phase, operand, stack_empty,
};
use crate::control::activate::SLOT_WORDS;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};
use crate::mana;

/// The cast-as mode of a spell cast with flashback: the cast operand's mode
/// nibble (`operand`), and then the stack object's `cast_as` byte (CR 702.34a).
/// Past the modes of `gx_state` `cast_as` (0 to 7), additive.
pub const FLASHBACK: u8 = 8;

/// Appends `seat`'s casts by another way or from another zone, as
/// `class::CAST` codes, after the printed casts of `cast::list`: the cards of
/// its graveyard with a flashback permission (CR 702.34a), ascending by slot.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let prog = cx.env.derive.prog;
    if !prog.has_casting() {
        return;
    }
    // One copy of the listing for a program with cost modifiers, one for a
    // program with none, as the printed listing does.
    match (prog.has_cost_mods(), cx.env.flex_pips) {
        (false, false) => flashbacks(cx, seat, sink, &mut Listing::<false, false>::new()),
        (true, false) => flashbacks(cx, seat, sink, &mut Listing::<true, false>::new()),
        (false, true) => flashbacks(cx, seat, sink, &mut Listing::<false, true>::new()),
        (true, true) => flashbacks(cx, seat, sink, &mut Listing::<true, true>::new()),
    }
}

/// [`list`] over `memo`: the graveyard's cards with a flashback record,
/// each tested by the printed cast's own tests as if in hand.
fn flashbacks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) {
    let prog = cx.env.derive.prog;
    let mut walk = SlotWalk {
        words: [0; SLOT_WORDS],
        lo: SLOT_WORDS,
        hi: 0,
    };
    {
        let r = cx.g.regions();
        for &s in zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        ) {
            let record = r.slots.get(usize::from(s)).is_some_and(|x| {
                x.status & (status::TOKEN | status::COPY) == 0
                    && chars::casting_active(prog, x.card, 0).any(|c| c.flashback())
            });
            if record {
                walk.insert(s);
            }
        }
    }
    while let Some(slot) = walk.pop() {
        let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
            continue;
        };
        // Only a one-faced card: a split or modal card's faces are the printed cast's.
        if prog.layout(card) != layout::NORMAL {
            continue;
        }
        // 702.34a: from the graveyard, as a spell of its printed face, for
        // the cost of the permission (118.9).
        let ok = flashback_castable(cx, seat, (slot, card), memo).unwrap_or(false);
        if ok && !sink.push(code(class::CAST, operand(slot, 0, FLASHBACK))) {
            return;
        }
    }
}

/// Whether `seat` may cast the card `(slot, card)` of its graveyard with
/// flashback now: the printed cast's timing (CR 117.1a, 307.5), a legal
/// candidate for every target (CR 601.2c) and a total payable from the pool
/// and what could be made (CR 601.2g), the total being the permission's cost
/// under the battlefield's modifiers (CR 118.9, 601.2f).
fn flashback_castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, 0) else {
        return Ok(false);
    };
    let Some(record) = chars::casting_active(prog, card, 0).find(|c| c.flashback()) else {
        return Ok(false);
    };
    let printed = prog.face(card, 0);
    // CR 118.6: flashback equal to a no-cost card's mana cost is unpayable.
    if printed.no_cost && record.flags & gx_prog::casting::flag::PRINTED != 0 {
        return Ok(false);
    }
    // CR 205.4e: a legendary instant or sorcery needs a legendary creature or planeswalker.
    if !legendary_allowed(cx, seat, printed.types, printed.supertypes) {
        return Ok(false);
    }
    let flash = printed.keywords & gx_view::chars::kw::FLASH != 0;
    if spell.timing == Timing::Sorcery
        && !flash
        && (header_byte(cx.g, offset_of!(SeatHeader, active)) != seat
            || !stack_empty(cx.g)
            || !main_phase(cx.g))
    {
        return Ok(false);
    }
    if !targets_feasible(cx, &spell, slot, seat)? {
        return Ok(false);
    }
    spell.cost = record.cost(spell.cost);
    if MODS {
        return costmods::pays(cx, memo, seat, (slot, card, 0), &spell, false);
    }
    if !memo.has_pot {
        super::super::activate::potential_into(cx, seat, &mut memo.pot);
        memo.has_pot = true;
    }
    let admit = super::super::admit::listing(cx, seat, slot, None);
    let red = own_reduction(cx, seat, card, 0)?;
    Ok(mana::pays(&memo.pot, &locked_total(&spell, &red), admit))
}

/// Card types gated by CR 205.4e (legendary instants and sorceries).
const LEGENDARY_SPELL: u16 =
    gx_prog::subtype_kinds::ty::INSTANT | gx_prog::subtype_kinds::ty::SORCERY;

/// `UNCASTABLE | LEGENDARY_SPELL`: one bitmask test on `printed.types` gates
/// both uncastable card types and legendary instants/sorceries.
pub(super) const TYPE_GATE: u16 = super::UNCASTABLE | LEGENDARY_SPELL;

/// Permanent card types that satisfy CR 205.4e (legendary creature or planeswalker).
const LEGENDARY_HOLDER: u16 =
    gx_prog::subtype_kinds::ty::CREATURE | gx_prog::subtype_kinds::ty::PLANESWALKER;

/// Checks `types` and `supertypes` once `types & TYPE_GATE != 0`: rejects
/// uncastable types (CR 305.9, 311.2..315.3) and legendary instants/sorceries
/// whose controller controls no phased-in legendary creature or planeswalker
/// (CR 205.4e).
#[cold]
#[inline(never)]
pub(super) fn type_gate_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    types: u16,
    supertypes: u8,
) -> bool {
    if types & super::UNCASTABLE != 0 {
        return false;
    }
    if supertypes & gx_view::sba_cand::ty::LEGENDARY != 0 {
        return controls_legend(cx, seat);
    }
    true
}

/// Whether `seat` satisfies CR 205.4e for a spell of printed card types
/// `types` and supertypes `supertypes` (used by the flashback listing).
#[inline(always)]
fn legendary_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    types: u16,
    supertypes: u8,
) -> bool {
    if supertypes & gx_view::sba_cand::ty::LEGENDARY != 0 && types & LEGENDARY_SPELL != 0 {
        return controls_legend(cx, seat);
    }
    true
}

#[cold]
#[inline(never)]
fn controls_legend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    use gx_view::derive::{Buffer, ViewId};
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    for &si in zone::segment(r.order, r.zones, r.index, bf) {
        let Some(s) = r.slots.get(usize::from(si)) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, usize::from(si)) else {
            continue;
        };
        if e.controller() == seat
            && gx_view::sba_cand::supertypes(&e) & gx_view::sba_cand::ty::LEGENDARY != 0
            && chars::types(&e) & LEGENDARY_HOLDER != 0
        {
            return true;
        }
    }
    false
}

/// The spell's own fixed reduction, "this spell costs {N} less" (CR 601.2f,
/// 118.7): the sum of the face's non-`per_type()` reduction records, zero for
/// a program with no casting record (one program read).
pub(super) fn self_reduction(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> Pips {
    let mut red: Pips = [0; 8];
    if prog.has_casting() {
        for c in chars::casting_active(prog, card, face).filter(|c| c.reduces() && !c.per_type()) {
            for (r, p) in red.iter_mut().zip(c.pips) {
                *r = r.saturating_add(p);
            }
        }
    }
    red
}

/// The spell's own reduction (CR 601.2f, 118.7, 702.41a): [`self_reduction`]
/// plus [`super::affinity::reduction`]. Zero with one program read when the
/// program has no casting record.
#[inline]
pub(super) fn own_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<Pips, StepError> {
    if !cx.env.derive.prog.has_casting() {
        return Ok([0; 8]);
    }
    own_reduction_slow(cx, seat, card, face)
}

#[inline(never)]
fn own_reduction_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    if prog.casting(card, face).is_empty() {
        return Ok([0; 8]);
    }
    let mut red = self_reduction(prog, card, face);
    let aff = super::affinity::reduction(cx, seat, card, face)?;
    for (r, p) in red.iter_mut().zip(aff) {
        *r = r.saturating_add(p);
    }
    Ok(red)
}

/// The cost stage `TOTAL` locks as the mana cost of spell `o` (CR 118.6,
/// 118.9, 601.2f): the cost its flashback permission names when it was cast
/// with flashback, else the spell's own; `None` when that cost is unpayable
/// (a face with no mana cost and no explicit alternative cost). `cast/total.rs`
/// and `announce::x_max` read it.
pub(super) fn base<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Option<Pips> {
    let prog = cx.env.derive.prog;
    let Some((card, face, as_)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face, s.cast_as))
    else {
        return Some(spell.cost);
    };
    // CR 708.4: a face-down cast costs {3} whatever the card's own cost.
    if as_ == gx_state::event::emit::cast_as::FACE_DOWN {
        return Some(super::facedown::COST);
    }
    let no_cost = prog.face(card, face).no_cost;
    if as_ == FLASHBACK
        && let Some(c) = chars::casting_active(prog, card, face).find(|c| c.flashback())
    {
        return (!(no_cost && c.flags & gx_prog::casting::flag::PRINTED != 0))
            .then(|| c.cost(spell.cost));
    }
    (!no_cost).then_some(spell.cost)
}

/// Whether the cast of `o` has a choice of way to announce (CR 601.2b), so
/// the frame passes the announce stage even for a spell with no mode and no
/// X: false, a flashback at the card's own cost has none.
pub(super) fn wants_announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let _ = (cx, o);
    false
}

/// The announce stage's own work for the cast frame `f` of spell `o`
/// (CR 601.2b): `Some(flow)` when it poses a decision or waits, `None` to
/// go on as the printed cast does. None: no decision to pose.
pub(super) fn announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let _ = (cx, f, o, spell);
    Ok(None)
}

/// The zone a spell in slot `s` leaves the stack for instead of its owner's
/// graveyard (CR 608.2n), when the way it was cast says so: exile for a
/// spell cast with flashback (CR 702.34a), whether it resolved, was
/// countered or had no legal target. A copy of such a spell was not cast
/// (CR 707.10), so it keeps the graveyard (where it ceases to exist).
pub(crate) fn leave_to_slot(
    s: &gx_state::store::d01_store_identity_zones::Slot,
    n: usize,
) -> Option<u8> {
    (s.cast_as == FLASHBACK && s.status & (status::TOKEN | status::COPY) == 0)
        .then(|| zone::exile(n))
}

/// [`leave_to_slot`] for spell `o` in `cx`.
pub(crate) fn leave_to<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<u8> {
    let r = cx.g.regions();
    leave_to_slot(r.slots.get(usize::from(o.slot))?, r.n)
}
