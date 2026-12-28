//! `gx-core::control::cast::on_stack`: a cast is listed for the targets it has
//! with its card on the stack (CR 601.2a, 601.2c, 601.2e).
//!
//! The target decision of a cast is posed after the card has moved to the stack
//! (601.2a), so a candidate is judged there: a creature whose power is the size
//! of its controller's hand has one card less when that card is the spell. A
//! listing that judged the card in the hand listed a cast whose only target
//! stopped being legal, and its target decision had no options. When the
//! committed board reads a hand or the stack ([`board_reads_hand_or_stack`]) the
//! listing therefore puts the card on the stack under an undo mark, asks the
//! target test there and takes it back, the way a cast that is not made does
//! (601.2e, 734.1); a board that reads neither pays one test.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::needs;
use gx_prog::spell::Spell;
use gx_state::event::chars_field::FieldMask;
use gx_state::event::emit::open_mark;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, GameStore, StepError};
use super::candidates;

/// Whether the committed board reads a hand or the stack: one bit of the `ce`
/// header, kept where the entries change ([`board_reads_hand_or_stack`]), so a
/// listing asks it before it reads a program record and a card with a target
/// pays one test.
#[inline(always)]
pub(in crate::control) fn board_reads<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if gx_view::derive::fresh_by_mask(&*cx.d, ViewId::Chars) {
        return Ok(gx_view::chars::board_reads_hand_or_stack(&cx.d.view()));
    }
    board_reads_pulled(cx)
}

/// [`board_reads`] after a pull of `chars`, out of line.
#[cold]
#[inline(never)]
fn board_reads_pulled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    Ok(gx_view::chars::board_reads_hand_or_stack(&cx.d.view()))
}

/// The characteristics that the move of a card from the hand of `seat` to the stack can change on the
/// committed board ([`gx_view::chars::hand_stack_writes`]): none while [`board_reads`] says no.
pub(in crate::control) fn writes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<FieldMask, StepError> {
    if !board_reads(cx)? {
        return Ok(0);
    }
    let (f, prog, v) = (cx.g.facts(), cx.env.derive.prog, cx.d.view());
    Ok(gx_view::chars::hand_stack_writes(
        &f,
        prog,
        &v,
        seat,
        &mut |_| {},
    ))
}

/// Whether the move of the spell's card from the hand of `seat` to the stack can change
/// a candidate of one of its targets (CR 601.2a, 601.2c), for a board that reads
/// a hand or the stack. A candidate is judged by its characteristics, its zone
/// and its status, and the move changes only the fields a hand or stack reading
/// part writes ([`gx_view::chars::hand_stack_writes`]: for a counted power or
/// toughness, those two, of the objects named there), so a spell whose target
/// filters read none of them, or only of objects in no zone a target is taken
/// from, has the candidates with the card in the hand that it has on the stack
/// (the card is never its own candidate). A filter that reads X, an earlier
/// target or a computed operand is not told by its fields: it is tried. Out of
/// line, after [`board_reads`].
pub(super) fn differs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    spell: &Spell<'_>,
) -> bool {
    use gx_state::event::chars_field::CHARS_PT;
    const SOURCES: usize = 4;
    let (mut own, mut n, mut wide) = ([0u16; SOURCES], 0, false);
    let w = gx_view::chars::hand_stack_writes(
        &cx.g.facts(),
        cx.env.derive.prog,
        &cx.d.view(),
        seat,
        &mut |s| {
            match own.get_mut(n) {
                Some(at) if s != gx_view::chars::WIDE => *at = s,
                _ => wide = true,
            }
            n += 1;
        },
    );
    if w == 0 {
        return false;
    }
    let layout = cx.layout_seats();
    // The zone codes of the objects the move can change.
    let mut zones = 0u8;
    if w == CHARS_PT && !wide {
        let r = cx.g.regions();
        for s in own.iter().take(n) {
            let z = r.slots.get(usize::from(*s)).map(|s| s.zone);
            zones |= z
                .and_then(|z| crate::target::code_of(z, layout))
                .map_or(u8::MAX, |c| 1u8 << c);
        }
    } else {
        zones = u8::MAX;
    }
    spell.targets.iter().any(|t| {
        t.filter.needs & (needs::X | needs::TARGETS | needs::OPERANDS) != 0
            || (t.filter.chars_reads & w != 0 && (zones & crate::target::widened(t.zones) != 0))
    })
}

/// Whether `spell`, the card in `slot` of a hand and cast as `face` by `seat`,
/// still has a legal candidate for each target with the card on the stack
/// (CR 601.2c). `skip` is the alt-branch targets left out. True when nothing
/// there can differ (every target a player, or a board that reads neither a hand
/// nor the stack) and when no undo mark can be opened.
pub(super) fn judged<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (slot, seat, face): (u16, u8, u8),
    skip: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 601.2c, wrong): the card is judged where it is, in the hand.
    if candidates::seats_only(spell) || gx_state::mutant::on("listing-judges-targets-in-hand") {
        return Ok(true);
    }
    // The listing also asks the test with the card in the hand, and refuses a
    // cast that fails it (`castable::printed`): the stack's answer decides only
    // a cast that passes it, so one that fails it is not tried (CR 601.2c).
    let skip = if CASTING { skip } else { 0 };
    let in_hand = candidates::feasible_at_some_x(cx, spell, slot, seat, skip)?;
    if !in_hand {
        return Ok(true);
    }
    let Some((h, moved)) = put(cx, (slot, seat), (spell.routine, face)) else {
        return Ok(true);
    };
    let ok = moved.and_then(|moved| {
        if !moved {
            Ok(true)
        } else {
            candidates::feasible_at_some_x(cx, spell, slot, seat, skip)
        }
    });
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    ok
}

/// Opens an undo mark and puts the card in `slot` on the stack there as
/// `seat`'s spell `(routine, face)`, as the cast frame does before any other
/// step (CR 601.2a): the mark, which the caller rolls back to, and whether the
/// card moved (false when there is no such slot). `None` when no mark can be
/// opened.
pub(super) fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    (routine, face): (u16, u8),
) -> Option<(MarkHandle, Result<bool, StepError>)> {
    cx.env.listing_memo.1 = 0;
    let h = open_mark::<J, L, G>(cx.g, cx.log).ok()?;
    Some((h, push(cx, (slot, seat), (routine, face))))
}

/// Puts the card in `slot` on the stack as [`put`] does, under a mark that the caller has.
fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    (routine, face): (u16, u8),
) -> Result<bool, StepError> {
    let card = cx.g.regions().slots.get(usize::from(slot));
    let Some(incarnation) = card.map(|s| s.incarnation) else {
        return Ok(false);
    };
    let o = gx_state::store::ObjRef { slot, incarnation };
    let ev = Event::new(K::PushSpell, 0)
        .with_a(o.to_u32())
        .with_b(u32::from(routine))
        .with_c(u32::from(face))
        .with_seat(seat);
    cx.emit_with(&ev, &[]).map(|_| true)
}

/// The routine of face `face` of the card in `slot`.
fn routine<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, face): (u16, u8),
) -> u16 {
    let card = cx.g.regions().slots.get(usize::from(slot));
    let spell = cx.env.derive.prog.spell(card.map_or(0, |s| s.card), face);
    spell.map_or(0, |s| s.routine)
}

/// Puts face `face` of the card in `slot` on the stack as `seat`'s spell and leaves it there, under a mark
/// that the caller has (CR 601.2a); false when there is no such card.
pub(in crate::control) fn stay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat, face): (u16, u8, u8),
) -> Result<bool, StepError> {
    let routine = routine(cx, (slot, face));
    push(cx, (slot, seat), (routine, face))
}

/// What `read` says with face `face` of the card in `slot` on the stack as `seat`'s spell, taken
/// back after (CR 601.2a, 601.2e); `None` when the card could not be moved.
#[cold]
#[inline(never)]
pub(in crate::control) fn with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat, face): (u16, u8, u8),
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> R,
) -> Result<Option<R>, StepError> {
    let routine = routine(cx, (slot, face));
    let Some((h, moved)) = put(cx, (slot, seat), (routine, face)) else {
        return Ok(None);
    };
    let said = matches!(moved, Ok(true)).then(|| read(cx));
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    Ok(said)
}
