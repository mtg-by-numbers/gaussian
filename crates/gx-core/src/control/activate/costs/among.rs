//! `gx-core::control::activate::costs::among`: a cost that takes so many counters from among permanents (CR 118.3,
//! 601.2h, 602.2b, 122.1).
//!
//! The payer says how many come off each: the part opens one pick list ([`list`]) over the permanents that hold
//! such a counter, marked once, and every pick takes one counter off, so that a permanent is listed for as long as
//! it has one more. Where a permanent holds several kinds and the cost names none, its player says which goes
//! ([`kinds`]). What a counter did for its permanent does not matter to the picks that follow: the list keeps what
//! could pay as the part began. The part of a spell's cost (CR 118.8, 601.2h) is paid the same way, over the `Cast`
//! frame, whose cost stage has the same words.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Several objects of one cost part".
//!
//! Cost: cold; a pick list of another part reads its part's kind once more a visit.

use gx_prog::filter::atom::ANY_COUNTER;
use gx_prog::spell::Leg;
use gx_state::event::EventKind as K;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::choose::several as list;
use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, cast};
use super::super::{SLOT_WORDS, frame_ability};
use super::counters::{amount_kind, free, kinds, take_rows};
use super::{KINDS_AT, PICKS_AT, Paid, SEAT, Who, event, fit_set};

/// In place of the slot of a permanent picked: none waits for its counter to go.
const NOBODY: u16 = u16::MAX;

/// The counters that the permanent in `si` can give to a part of number `n` whose payer controls it. `chars` must be
/// pulled.
pub(super) fn there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    n: u16,
) -> i64 {
    let seat = gx_view::chars::get(&cx.d.view(), si).map_or(0, |e| e.controller());
    free(cx, (si, seat), amount_kind(n).1).into()
}

/// The counters that the permanents of `set` can give together.
fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    n: u16,
) -> i64 {
    // Engine point (CR 118.3): wrong, each permanent gives one at most.
    let one = gx_state::mutant::on("counters-among-one-from-each");
    let of = |si| there(cx, si, n).min(if one { 1 } else { i64::MAX });
    members(set, 0).map(of).sum()
}

/// Whether the permanents that pay leg `l` for `w` hold enough counters together (CR 118.3).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    w: Who,
) -> bool {
    let set = fit_set(cx, l, w);
    all(cx, &set, l.n) >= i64::from(amount_kind(l.n).0)
}

/// Whether the permanents of `set` hold what the part of number `n` of a spell's cost takes (CR 118.3, 118.8).
pub(in crate::control) fn there_are<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    n: u16,
) -> bool {
    all(cx, set, n) >= i64::from(amount_kind(n).0)
}

/// Opens the list over `set` for a part of number `n` that `seat` pays in frame `f`, of an ability or of a spell.
pub(in crate::control) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, n): (u8, u16),
    set: &SlotSet,
) -> Result<(), StepError> {
    kinds::begin(cx, f, NOBODY)?;
    list::open(cx, (f.at, seat), set, Some(amount_kind(n).0))
}

/// Opens the list of leg `l`, or finds that too few counters are there.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    w: Who,
    l: &Leg,
) -> Result<Paid, StepError> {
    let (n, set) = (amount_kind(l.n).0, fit_set(cx, l, w));
    if n == 0 || all(cx, &set, l.n) < i64::from(n) {
        return Ok(Paid::Fail);
    }
    open(cx, f, (w.0, l.n), &set)?;
    Ok(Paid::On(Flow::Continue))
}

/// After a pick of the permanent in `si` of the list at `at`: one counter of it is to go ([`settle`]).
pub(in crate::control) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, f): (usize, FrameRef),
    si: usize,
) -> Result<(), StepError> {
    list::again(cx, at, si)?;
    kinds::begin(cx, f, si as u16)
}

/// Whether the permanents still on the list at `at`, of a part of number `n`, hold the counters it still owes.
pub(super) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    n: u16,
) -> bool {
    let set = list::marked(cx, at);
    all(cx, &set, n) >= i64::from(list::owed(cx, at))
}

/// The part that the ability or the spell in frame `f` is paying.
fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Leg>, StepError> {
    if f.kind == FrameKind::Cast {
        let o = cast::obj(cx, f);
        return Ok(cast::costs::cost_leg(cx, f, o));
    }
    let ab = frame_ability(cx, f).ok_or(StepError::BadFrame(f.at))?;
    let i = cx.read(usize::from(f.at) + super::PART, 1) as usize & 15;
    Ok(ab.costs.get(i).copied())
}

/// Takes the counter that the last pick of the list at `at` gave up, once its kind is said, and says whether there was
/// one: the list is visited again then. `false` for the list of another part.
pub(in crate::control) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, f): (usize, FrameRef),
) -> Result<bool, StepError> {
    let leg = part(cx, f)?.filter(|l| l.part().among());
    let slot = cx.read(usize::from(f.at) + PICKS_AT, 2) as u16;
    let Some(l) = leg.filter(|_| slot != NOBODY) else {
        return Ok(false);
    };
    let (si, kind) = (usize::from(slot), amount_kind(l.n).1);
    let o = event::object(cx.g, si);
    let kind = if kind == ANY_COUNTER {
        match kinds::ask(cx, f, (o, kinds::OF_PICK), 1)? {
            kinds::Said::Pay([(kind, _), _]) => kind,
            kinds::Said::Asked => return Ok(true),
            // Nothing can be taken from what was listed: the part stays unpaid.
            kinds::Said::Short => return Err(StepError::BadFrame(f.at)),
        }
    } else {
        kind
    };
    cx.set(usize::from(f.at) + PICKS_AT, 2, NOBODY.into())?;
    cx.set(usize::from(f.at) + KINDS_AT, 2, 0)?;
    if !event::takes_none() {
        take_rows(cx, f, o, (K::RemoveCounters, kind, 1))?;
    }
    cx.pull(ViewId::Chars)?;
    let seat = cx.read(usize::from(f.at) + SEAT, 1) as u8;
    // Engine point (CR 118.3): wrong, a permanent with none left is listed again.
    if free(cx, (si, seat), amount_kind(l.n).1) == 0
        && !gx_state::mutant::on("counters-among-again-from-none")
    {
        let mut gone = [0; SLOT_WORDS];
        if let Some(w) = gone.get_mut(si / 32) {
            *w = 1 << (si % 32);
        }
        list::without(cx, at, &gone)?;
    }
    Ok(true)
}
