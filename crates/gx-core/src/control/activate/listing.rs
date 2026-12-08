//! `gx-core::control::activate::listing`: priority and cost-payment
//! listings of activated abilities ([`list`], [`list_paying`], [`any_mana`]):
//! moved out of `activate.rs` unchanged, so that file keeps room under the
//! line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::afford::Afford;
use super::bar::Bar;
use super::{hand, operand, others, pay, plain, try_ready_in, walk};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, code};
use gx_view::act_sets;
use gx_view::derive::Buffer;

/// Appends `seat`'s activations of class `cls` (`class::MANA` for mana
/// abilities, `class::ACTIVATE` for the rest; `paying` lists mana abilities
/// only, CR 605.3a) in slot, then index, order, decoding only the abilities
/// `act_sets::to_decode` names (B52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
) {
    let _ = try_list(cx, seat, cls, sink);
}

/// Fallible [`list`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    try_list_inner(cx, seat, cls, None, sink)
}

/// [`try_list`], seeded with a mana potential already computed by `cast::list`
/// in the same priority decision.
#[inline]
pub(crate) fn try_list_with_pot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    pot: &mut Option<(crate::mana::Supply, bool)>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    try_list_inner(cx, seat, cls, Some(pot), sink)
}

#[inline]
fn try_list_inner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    pot: Option<&mut Option<(crate::mana::Supply, bool)>>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    // Abilities worked from a hand (CR 702.29) and abilities any player may
    // activate (CR 602.2): merged with the battlefield's by slot, so the list
    // stays in canonical order.
    if cls == crate::legal::class::ACTIVATE
        && (cx.env.any_player || cx.env.derive.prog.has_hand_abilities())
    {
        return try_list_with_held(cx, seat, cls, pot, sink);
    }
    list_except(cx, seat, (cls, false), Bar::NONE, None, pot, sink)
}

#[cold]
#[inline(never)]
fn try_list_with_held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    pot: Option<&mut Option<(crate::mana::Supply, bool)>>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mut held = crate::legal::Held::new();
    let hand = cx.env.derive.prog.has_hand_abilities();
    let mut fit = !hand || hand::try_collect(cx, seat, &mut held)?;
    if fit && cx.env.any_player {
        fit = others::try_collect(cx, seat, &mut held)?;
    }
    if fit {
        list_except(
            cx,
            seat,
            (cls, false),
            Bar::NONE,
            Some(&mut held),
            pot,
            sink,
        )?;
        held.flush(u32::MAX, sink);
    } else {
        list_except(cx, seat, (cls, false), Bar::NONE, None, pot, sink)?;
        hand::try_list(cx, seat, sink)?;
        if cx.env.any_player {
            others::try_list(cx, seat, sink)?;
        }
    }
    Ok(())
}

/// [`try_list`] leaving out what `bar` bars.
#[inline]
fn list_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cls, paying): (u8, bool),
    bar: Bar,
    held: Option<&mut crate::legal::Held>,
    pot: Option<&mut Option<(crate::mana::Supply, bool)>>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mana_class = cls == crate::legal::class::MANA;
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    if gx_view::act_sets::walked(
        &gx_view::derive::Buffer::view(&*cx.d),
        usize::from(seat),
        mana_class,
    )
    .mask()
        == 0
    {
        return Ok(());
    }
    list_except_nonempty(cx, seat, (cls, paying), bar, held, pot, sink)
}

#[inline(never)]
fn list_except_nonempty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cls, paying): (u8, bool),
    bar: Bar,
    mut held: Option<&mut crate::legal::Held>,
    pot: Option<&mut Option<(crate::mana::Supply, bool)>>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mana_class = cls == crate::legal::class::MANA;
    let mut af = Afford::from_pot(pot.and_then(Option::take));
    let mut memo = plain::Memo::new();
    walk(cx, seat, mana_class, true, |cx, slot, mut want| {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(cls, operand(slot, 0)), sink)
        {
            return Ok(false);
        }
        if bar.reserved == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        // `ability_of` is `face_of` then `ability_at`; the face is read once.
        // A face-down permanent has none of its own, only granted ones.
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let (card, face) = at.unwrap_or((0, u8::MAX));
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let key = plain::key(card, face, i);
            // A plain mana ability (see `plain`), decoded now or before: ready
            // is `{T}`, and `bars` is `bars_plain`. Only a printed one is
            // memoised: a granted one's index names no face's ability.
            if !(mana_class && memo.get(key).is_some()) {
                let printed = at.and_then(|(c, f)| prog.ability(c, f, i));
                let own = printed.is_some();
                let granted = || act_sets::ability_at(prog, &cx.d.view(), at, slot.into(), i);
                let Some(ab) = printed.or_else(granted) else {
                    break;
                };
                if !(mana_class && own && plain::is_plain(prog, &ab)) {
                    if ab.mana == mana_class
                        && !bar.bars(slot, &ab)
                        && try_ready_in(cx, seat, slot, &ab, paying, &mut af)?
                        && !sink.push(code(cls, operand(slot, i)))
                    {
                        return Ok(false);
                    }
                    continue;
                }
                memo.note(key, 0);
            }
            if !bar.bars_plain(slot)
                && pay::can_tap(cx, slot)
                && !sink.push(code(cls, operand(slot, i)))
            {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Appends the mana abilities `seat` may activate while paying (CR 601.2g,
/// 605.3a), as `class::MANA` codes.
pub fn list_paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    list_paying_bar(cx, seat, Bar::NONE, sink);
}

/// [`list_paying`] leaving out what `bar` bars.
pub fn list_paying_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    sink: &mut Sink,
) {
    let _ = try_list_paying_bar(cx, seat, bar, sink);
}

/// Fallible [`list_paying_bar`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_list_paying_bar<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    sink: &mut Sink,
) -> Result<(), StepError> {
    list_except(
        cx,
        seat,
        (crate::legal::class::MANA, true),
        bar,
        None,
        None,
        sink,
    )
}

/// Whether `seat` has a mana ability it may activate now.
pub fn any_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    any_mana_bar(cx, seat, Bar::NONE)
}

/// [`any_mana`] leaving out what `bar` bars.
pub fn any_mana_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
) -> bool {
    try_any_mana_bar(cx, seat, bar).unwrap_or(false)
}

/// Fallible [`any_mana_bar`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_any_mana_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
) -> Result<bool, StepError> {
    let mut s = Sink::nth(0);
    try_list_paying_bar(cx, seat, bar, &mut s)?;
    Ok(s.count() > 0)
}
