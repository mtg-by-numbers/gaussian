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
use super::{hand, operand, others, pay, plain, room, try_ready_in, walk};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, code};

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
    let mut af = Afford::new();
    try_list_with(cx, seat, cls, sink, &mut af)
}

/// [`try_list`] reusing a caller-owned [`Afford`] cache across the same board.
#[inline]
pub(in crate::control) fn try_list_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<(), StepError> {
    // Asked only where the seat has an ability to list, and as a rule the first word
    // of the bitmap answers it.
    if cls == crate::legal::class::ACTIVATE {
        let r = cx.g.regions();
        if gx_state::free_scan::first_set_from(r.free, 0, r.slots.len()).is_none()
            // Engine point: listed with no slot for the ability's object.
            && !gx_state::mutant::on("activation-listed-in-a-full-store")
        {
            return no_slot(cx, seat, af);
        }
    }
    try_list_acts(cx, seat, cls, sink, af)
}

/// An activated ability becomes an object on the stack (CR 602.2a), which needs a
/// slot of the store; a mana ability does not (605.3b). With none free the list
/// leaves every activation out, so that answering one cannot end the game (05 "Dead
/// ends"), and each listing that leaves one out is counted
/// ([`limit`](gx_state::mutant::limit)), as `R-CAP-1a` too.
#[cold]
#[inline(never)]
fn no_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    af: &mut Afford,
) -> Result<(), StepError> {
    use crate::control::monitor::Id;
    use gx_state::mutant::{limit, monitor};
    let mut any = Sink::nth(0);
    try_list_acts(cx, seat, crate::legal::class::ACTIVATE, &mut any, af)?;
    if any.count() > 0 {
        limit::hit(limit::Limit::ObjectSlot);
        if monitor::armed() & Id::Approx.bit() != 0 {
            monitor::note(Id::Approx as u8, 2, 1);
        }
    }
    Ok(())
}

/// [`try_list_with`] whatever slots are free.
#[inline]
fn try_list_acts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<(), StepError> {
    // Abilities worked from a hand (CR 702.29) and abilities any player may
    // activate (CR 602.2): merged with the battlefield's by slot, so the list
    // stays in canonical order.
    if cls == crate::legal::class::ACTIVATE && (cx.env.any_player || hand::any(cx.env.derive.prog))
    {
        return try_list_with_held(cx, seat, cls, sink, af);
    }
    list_except(cx, seat, (cls, false), &Bar::NONE, None, sink, af)
}

#[cold]
#[inline(never)]
fn try_list_with_held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<(), StepError> {
    let mut held = crate::legal::Held::new();
    let hand = hand::any(cx.env.derive.prog);
    let mut fit = !hand || hand::try_collect_with(cx, seat, &mut held, af)?;
    if fit && cx.env.any_player {
        fit = others::try_collect(cx, seat, &mut held)?;
    }
    if fit {
        let some_held = (!held.is_empty()).then_some(&mut held);
        list_except(cx, seat, (cls, false), &Bar::NONE, some_held, sink, af)?;
        held.flush(u32::MAX, sink);
    } else {
        list_except(cx, seat, (cls, false), &Bar::NONE, None, sink, af)?;
        hand::try_list(cx, seat, sink)?;
        if cx.env.any_player {
            others::try_list(cx, seat, sink)?;
        }
    }
    Ok(())
}

/// [`try_list`] leaving out what `bar` bars. A [`Bar`] holds a slot set, too wide to
/// copy at every ability, so the walk reads the one its caller has.
#[inline]
fn list_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cls, paying): (u8, bool),
    bar: &Bar,
    held: Option<&mut crate::legal::Held>,
    sink: &mut Sink,
    af: &mut Afford,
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
    list_except_nonempty(cx, seat, (cls, paying), bar, held, sink, af)
}

#[inline(never)]
fn list_except_nonempty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cls, paying): (u8, bool),
    bar: &Bar,
    mut held: Option<&mut crate::legal::Held>,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<(), StepError> {
    let mana_class = cls == crate::legal::class::MANA;
    walk(cx, seat, mana_class, true, |cx, slot, orig_want| {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(cls, operand(slot, 0)), sink)
        {
            return Ok(false);
        }
        if bar.reserved == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        let (at, flags, st) = plain::bf_slot_info(cx.g, &*cx.d, prog, slot);
        let pre_ok = at.is_some() && flags & gx_view::chars::ch_flag::LOST_ALL == 0;
        let mut track =
            if mana_class && orig_want < 128 && (2..=6).contains(&orig_want.count_ones()) {
                let memo = af.plain.get_or_insert_with(plain::Memo::new);
                super::potential::MultiTrack::new_plain(memo, at, orig_want, flags)
            } else {
                super::potential::MultiTrack::new(false, None, 0)
            };
        let mut past = plain::Past::new();
        let mut want = orig_want;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            match list_ability(
                cx,
                (seat, slot, i, want != 0, st),
                (cls, paying, at, pre_ok),
                bar,
                (&mut past, &mut track, af, sink),
            )? {
                Some(true) => {}
                Some(false) => return Ok(false),
                None => break,
            }
        }
        if mana_class && let Some(memo) = af.plain.as_mut() {
            track.finish_into(memo);
        }
        Ok(true)
    })
}

#[inline(always)]
fn list_plain_fast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, card, face, i, st): (u8, u16, u16, u8, u8, u16),
    (cls, bar): (u8, &Bar),
    (track, af, sink): (&mut super::potential::MultiTrack, &mut Afford, &mut Sink),
) -> Option<bool> {
    let key = plain::key(card, face, i);
    if let Some(w) = af.plain.as_ref().and_then(|m| m.get(key)) {
        track.step_word(w);
    } else if let Some(Some((w, id))) = cx.env.derive.prog.plain_mana_word(card, face, i) {
        if id != 0 {
            track.drop_out();
            if !super::identity::identity_ok(cx.g, seat, id) {
                return Some(true);
            }
        } else {
            af.plain.get_or_insert_with(plain::Memo::new).note(key, w);
            track.step_word(w);
        }
    } else {
        return None;
    }
    Some(
        bar.bars_plain(slot)
            || !pay::can_tap_status(cx, slot, st)
            || sink.push(code(cls, operand(slot, i))),
    )
}

#[inline(always)]
fn list_ability<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i, more, st): (u8, u16, u8, bool, u16),
    (cls, paying, at, pre_ok): (u8, bool, Option<(u16, u8)>, bool),
    bar: &Bar,
    (past, track, af, sink): (
        &mut plain::Past,
        &mut super::potential::MultiTrack,
        &mut Afford,
        &mut Sink,
    ),
) -> Result<Option<bool>, StepError> {
    let mana_class = cls == crate::legal::class::MANA;
    let prog = cx.env.derive.prog;
    let (card, face) = at.unwrap_or((0, u8::MAX));
    if mana_class
        && pre_ok
        && let Some(more) = list_plain_fast(
            cx,
            (seat, slot, card, face, i, st),
            (cls, bar),
            (track, af, sink),
        )
    {
        return Ok(Some(more));
    }
    let printed = at
        .filter(|_| pre_ok)
        .and_then(|(c, f)| prog.ability(c, f, i));
    let found = match printed {
        Some(ab) => Some(plain::counted(cx, slot, (ab, true))),
        None => past.beyond(cx, at, (slot, i, more)).map(|ab| (ab, false)),
    };
    let Some((ab, own)) = found else {
        track.drop_out();
        return Ok(None);
    };
    if !(mana_class && own && plain::is_plain(prog, &ab)) {
        track.drop_out();
        if ab.mana == mana_class
            && !bar.bars(cx, slot, &ab)
            && !(paying && room::short(cx.g) && room::withholds(&ab))
            && try_ready_in(cx, seat, slot, &ab, paying, af, i.saturating_add(1))?
            && !(paying && room::drops(cx, &ab))
            && !sink.push(code(cls, operand(slot, i)))
        {
            return Ok(Some(false));
        }
        return Ok(Some(true));
    }
    let w = super::potential::plain_word(prog, &ab).unwrap_or(plain::NO_WORD);
    let key = plain::key(card, face, i);
    af.plain.get_or_insert_with(plain::Memo::new).note(key, w);
    track.step_word(w);
    Ok(Some(
        bar.bars_plain(slot)
            || !pay::can_tap_status(cx, slot, st)
            || sink.push(code(cls, operand(slot, i))),
    ))
}

/// Gives `on` each mana ability that `seat` may activate while paying (CR 601.2g, 602.2b, 605.3a), by slot
/// and index in the order of the list, until it says stop, whatever its mana cost is; and whether there is
/// an undo mark for it. One that has none is no answer.
pub(in crate::control) fn each_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut on: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, (u16, u8), bool) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    walk(cx, seat, true, true, |cx, slot, mut want| {
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if let Some(room) = ready_to_pay(cx, seat, (slot, i))?
                && !on(cx, (slot, i), room)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Whether [`each_mana`] gives ability `i` of the permanent in `slot` as an answer.
pub(in crate::control) fn pays_by<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> Result<bool, StepError> {
    let want = super::walk::wanted(cx, seat, true, slot)?;
    let walked = want.checked_shr(i.into()).unwrap_or(0) & 1 != 0;
    Ok(walked && ready_to_pay(cx, seat, (slot, i))? == Some(true))
}

/// Whether `seat` may activate ability `i` of the permanent in `slot`, which the walk gives, while paying,
/// if its mana cost is left out (CR 602.2b); then whether it has an undo mark ([`room::no_mark`]).
#[inline]
fn ready_to_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> Result<Option<bool>, StepError> {
    let Some(ab) = super::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i) else {
        return Ok(None);
    };
    let bare = gx_prog::spell::Ability { cost: [0; 8], ..ab };
    let held = room::short(cx.g) && room::withholds(&ab);
    if !ab.mana || held || !super::try_ready(cx, seat, slot, &bare, true)? {
        return Ok(None);
    }
    Ok(Some(!room::no_mark(cx, &ab)))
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
    let mut af = Afford::new();
    list_except(
        cx,
        seat,
        (crate::legal::class::MANA, true),
        &bar,
        None,
        sink,
        &mut af,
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
