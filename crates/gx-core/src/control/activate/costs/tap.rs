//! `gx-core::control::activate::costs::tap`: the cost legs that tap other
//! permanents (CR 602.2b, 702.122a, 302.6).
//!
//! Two kinds: [`leg::TAP_UNTAPPED`] taps `n` untapped permanents the
//! activator controls that pass the leg's filter, the source counting itself
//! when it passes (CR 602.2b), one pick at a time: a `Choose` decision among
//! the candidates, each answered by tapping that permanent at once through
//! `act` (CR 601.2h, under the activation's undo mark, so a replacement or a
//! "becomes tapped" trigger sees it, D4). [`leg::TAP_POWER`] taps any number
//! of untapped creatures other than the source whose total power is at least
//! `n` (CR 702.122a crew, 702.171a saddle): one pick list, nothing tapped by a
//! pick and every creature tapped in one batch at `DONE` ([`super::power`]);
//! this file only decides whether it is payable.
//!
//! The tap is a cost, not the permanent's own `{T}`, so it needs no haste:
//! a creature that entered this turn pays it like any other (CR 302.6).
//!
//! Where the progress lives: [`leg::TAP_UNTAPPED`] counts its picks in the
//! frame's `part` byte high nibble, as every multi-object leg does; a leg of
//! more than 15 (a tap of a large X) counts them in the cost plan's
//! `legs[2]` word (`costs::PICKS_AT`). A collect-evidence leg ([`super::evidence`])
//! keeps its running total as a signed 16-bit word in the cost plan's `x`
//! (05-cost-plan.toml, offset 14), read as the bits of an `i16`, which an
//! `Activate` frame never writes otherwise (a spell's announced X lives there;
//! an ability's X is the stack object's `cast_x`, [`super::power_x`]).
//!
//! A permanent a replacement keeps untapped cannot pay a tap cost (CR 101.2,
//! 614.17c): the tap the cost would make never happens, so it is no candidate
//! here and adds no power, as `cast::convoke` decides for its own taps.
//!
//! Cost: only an ability that carries one of the legs reaches this module;
//! the listing reads one walk of the battlefield segment for such an ability,
//! or one for all its crew costs with the same filter ([`Crew`]), plus one
//! replacement probe per candidate while a tap replacement is in play.

use core::mem::offset_of;

use gx_prog::filter::Clause;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{Who, each, fit_set};

/// The cost plan's `x` word (05-cost-plan.toml: `PLAN + 14`), a
/// collect-evidence leg's running total. See the module docs.
pub(super) const TOTAL_AT: usize = offset_of!(CastFrame, plan) + 14;

/// Whether leg kind `k` taps permanents as its cost (CR 602.2b, 702.122a).
pub(super) const fn taps(k: u8) -> bool {
    k == leg::TAP_UNTAPPED || spell_legs::taps_power(k)
}

/// The layer-7 power of the object in `si`, counters and pumps included
/// (CR 613.4c), as the arithmetic the total sums; 0 for an object with no
/// power (CR 208.5). `crew` is whether the leg is crew's: only crew counts the
/// bonus, saddle's total is the plain power (CR 702.171a).
pub(super) fn power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    crew: bool,
) -> i64 {
    let own = i64::from(gx_view::chars::power(&cx.d.view(), si).unwrap_or(0));
    // CR 702.122a: "crews Vehicles as though its power were 2 greater".
    let bonus = crew
        && gx_view::chars::crew_bonus(&cx.d.view(), si)
        && !gx_state::mutant::on("crew-bonus-ignored");
    own + if bonus {
        i64::from(gx_view::chars::ch_flag::spare::CREW_BONUS_POWER)
    } else {
        0
    }
}

/// Whether `seat` can pay leg `l` now (CR 602.2b, 702.122a): [`leg::TAP_UNTAPPED`]
/// has `n` candidates, [`leg::TAP_POWER`] has candidates with a subset whose
/// powers sum to `n` or more, which is the sum of its positive powers, the
/// activator leaving every negative one out (CR 107.1b). Every caller has
/// pulled `chars`. The count stops at `n` candidates.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    w: Who,
) -> bool {
    if super::evidence::is(l.kind) {
        return super::evidence::payable(cx, l, w);
    }
    let need = i64::from(l.n);
    if !spell_legs::taps_power(l.kind) {
        let mut have = 0i64;
        each(cx, l, w, |_| {
            have += 1;
            have < need
        });
        return have >= need;
    }
    let set = fit_set(cx, l, w);
    let mut have = 0i64;
    for si in members(&set, 0) {
        have += power(cx, si, l.kind == leg::TAP_POWER).max(0);
    }
    have >= need
}

/// What the crew costs of one listing share (CR 702.122a): the creatures `seat`
/// may tap that pass a filter, and the sum of their positive powers. Each cost
/// leaves out its own source, so its answer is the total less the source's own
/// share.
///
/// # Why one walk serves them all
///
/// A filter of one clause and no atom tests signature bits against the seat
/// alone (`gx_prog::filter::test`), never its ability's source, and the other
/// tests of a candidate ([`super::pick`]) read the store, `chars` and the
/// replacement index for the candidate and the seat. Nothing writes those while
/// a listing is walked, so two such costs with equal clauses have equal
/// candidates but for the sources they leave out. Any other filter is walked
/// each time.
pub(in super::super) struct Crew {
    seat: u8,
    clause: Clause,
    all: SlotSet,
    total: i64,
}

/// [`payable`] for the crew cost `l` of the permanent in `me` when it is its
/// ability's only cost part, with the listing's [`Crew`].
pub(in super::super) fn crew_payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, me): (u8, u16),
    l: &Leg,
    crew: &mut Option<Crew>,
) -> bool {
    let [clause, ..] = l.filter.clauses;
    if l.filter.n != 1 || l.filter.atoms_n != 0 {
        return payable(cx, l, (seat, me, false, None, None));
    }
    let c = match crew {
        Some(c) if c.seat == seat && c.clause == clause => &*c,
        _ => {
            // No slot has this number, so no source is left out.
            let all = fit_set(cx, l, (seat, u16::MAX, false, None, None));
            let total = members(&all, 0).map(|si| power(cx, si, true).max(0)).sum();
            crew.insert(Crew {
                seat,
                clause,
                all,
                total,
            })
        }
    };
    let me = usize::from(me);
    let listed = c.all.get(me / 32).is_some_and(|w| w >> (me % 32) & 1 != 0);
    let own = if listed {
        power(cx, me, true).max(0)
    } else {
        0
    };
    c.total - own >= i64::from(l.n)
}

/// A collect-evidence leg's running total: the mana values it has exiled so
/// far, in the word's bits.
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> i16 {
    // Fits: the i16 total `tap_one` stored as a u16 (clamped there), read back bit for bit.
    cx.read(f.at as usize + TOTAL_AT, 2) as u16 as i16
}

/// Whether a `class::CANT` replacement keeps the permanent in `si` untapped
/// (CR 101.2, 614.17c), so a tap cost cannot be paid with it: the tap would
/// not happen. Expects `chars` pulled; an index that cannot be read proves no
/// prohibition, as `cast::convoke::tap_prohibited` does.
pub(super) fn cant_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    cant_event(cx, si, EventKind::Tap, Event::tap)
}

/// Whether a `class::CANT` replacement stops the discard of the hand card in
/// `si` (CR 614.17b, 701.9a): a discard cost holding it cannot be paid with
/// that card. Expects `chars` pulled, as [`cant_tap`].
pub(super) fn cant_discard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    seat: u8,
) -> bool {
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    cant_event(cx, si, EventKind::ZoneMove, |src, obj| {
        Event::zone_move(src, obj, to, Cause::Discard)
    })
}

/// Whether some indexed replacement watches events of `kind`.
pub(in super::super) fn watched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    kind: EventKind,
) -> bool {
    cx.pull(ViewId::ReplIndex).is_ok()
        && repl_index::read(&*cx.d).is_ok_and(|idx| idx.kinds() & kind.mask() != 0)
}

/// Whether some live `class::CANT` replacement watches events of `kind`
/// (CR 614.17b). With none, [`cant_event`] is false for every object, even
/// when non-`CANT` replacements (such as exile-instead-of-dying or commander
/// redirects) watch the same kind.
pub(in super::super) fn cant_watched<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    kind: EventKind,
) -> bool {
    cx.pull(ViewId::ReplIndex).is_ok()
        && repl_index::read(&*cx.d).is_ok_and(|idx| idx.has_cant(kind))
}

/// Whether a `class::CANT` replacement drops the event `make` builds for the
/// object in `si` (CR 614.17b, 614.17c). Expects `chars` pulled.
pub(super) fn cant_event<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    kind: EventKind,
    make: impl FnOnce(u16, u32) -> Event,
) -> bool {
    if cx.pull(ViewId::ReplIndex).is_err() {
        return false;
    }
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return false;
    };
    if !idx.has_cant(kind) {
        return false;
    }
    let Some(inc) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
        return false;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    forbidden(cx, &make(0, obj.to_u32())).unwrap_or(false)
}

/// Whether a `class::CANT` replacement drops `ev` (CR 614.17c); the error of a view that cannot be
/// read.
pub(super) fn forbidden<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: &Event,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    cx.pull(ViewId::ReplIndex)?;
    let idx = repl_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    if ev.event_kind().is_some_and(|k| !idx.has_cant(k)) {
        return Ok(false);
    }
    let ch = cx.d.view();
    let cand = crate::replace::probe(
        cx.g,
        cx.env.derive.prog,
        &idx,
        &ch,
        ev,
        &repl_index::EMPTY,
        &[],
    );
    Ok(!repl_index::is_empty(&cand) && crate::replace::narrow(&idx, &cand).1)
}

/// Pays one pick of a [`leg::TAP_UNTAPPED`] leg (CR 602.2b, 601.2h): the
/// permanent in `si` is tapped at once, and the leg's pick count moves on. A
/// [`leg::TAP_POWER`] leg is no pick of this kind: it is one pick list
/// ([`super::power`]).
pub(super) fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    l: &Leg,
    part: u8,
) -> Result<(), StepError> {
    if l.kind != leg::TAP_UNTAPPED {
        return Err(StepError::OutOfRange);
    }
    // The high nibble counts the picks, or the word for a large leg.
    super::count_pick(cx, f, l, part)?;
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    // Tap replacements and "becomes tapped" triggers see it (D4, CR 603.2),
    // as they do for `{T}`. A `class::CANT` tap row makes the permanent no
    // candidate ([`cant_tap`]), so this tap always happens; a row that
    // suspends is decided when its `Replace` frame resolves.
    super::emit(cx, f, &Event::tap(0, o.to_u32())).map(|_| ())
}
