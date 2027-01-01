//! `gx-core::control::activate::costs::counters`: the cost legs that put or
//! remove counters on the source (CR 118.3, 602.2b, 122.6).
//!
//! Two kinds: [`leg::ADD_COUNTERS_SELF`] puts `amount` counters of one kind on
//! the source as a cost (CR 118.3), and [`leg::REMOVE_COUNTERS_SELF`] removes
//! them, unpayable while the source has fewer (CR 602.2b, 122.6). The kind and
//! the amount ride in the leg's `n`: the amount in bits 0 to 7, the counter
//! kind in bits 8 to 15 (`n = amount | kind << 8`), so one `u16` carries both
//! as [`crate::exec`]'s counter word does. Both are paid in the cost stage
//! under the activation's undo mark (D6), so the add or remove is rolled back
//! with the rest of an activation that fails later.
//!
//! Counters of no named kind: their player says which go ([`kinds`]).
//!
//! Cost: a remove leg reads one counter on the source (the three inline cells
//! first, then its spill chain); an add leg reads nothing. Each asks one flag of the
//! program, and the replacement index only where a card forbids such an event.

use gx_prog::filter::atom::ANY_COUNTER;
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::emit::NOT_BY_EFFECT;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::sba_cand::counter;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::super::xcost;
use super::event::By;
use super::{OBJ, PART, Paid, SEAT};

pub(in crate::control) mod kinds;

pub(in crate::control::activate) fn remove_reps<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    spent: u32,
) -> (u16, u32) {
    let (mut cap, mut per) = (u16::MAX, 0u32);
    for l in ab
        .costs
        .iter()
        .filter(|l| l.kind == leg::REMOVE_COUNTERS_SELF)
    {
        let (amt, kind) = amount_kind(l.n);
        if amt == 0 || kind == 0 {
            return (0, 0);
        }
        per = per.saturating_add(u32::from(amt));
        let q = have(cx, slot, kind).saturating_sub(spent) / u32::from(amt);
        cap = cap.min(u16::try_from(q).unwrap_or(u16::MAX));
    }
    (cap, per)
}

/// The amount (bits 0 to 7) and counter kind (bits 8 to 15) of a leg's number `n`.
pub(in crate::control) const fn amount_kind(n: u16) -> (u8, u8) {
    ((n & 0xff) as u8, (n >> 8) as u8)
}

/// Whether the encoded kind is a counter at all (CR 122.1). An amount of 0 is that of an X announced
/// as 0, and is paid by removing none (CR 107.3a, 601.2b).
pub(super) fn well_formed(l: &Leg) -> bool {
    amount_kind(l.n).1 != 0
}

/// The amount and kind leg `l` of the source in `slot` takes or puts: for "all" what is there now (CR 122.1;
/// [`pay`] stops past 255); for an X not announced yet the least it can be.
fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    l: &Leg,
) -> (u8, u8) {
    let (amount, kind) = amount_kind(l.n);
    if !spell_legs::takes_all_counters(l) {
        return (amount, kind);
    }
    (u8::try_from(have(cx, slot, kind)).unwrap_or(u8::MAX), kind)
}

/// The counters of kind `id` on the object in `slot`, of every kind for
/// `gx_prog::filter::atom::ANY_COUNTER` (CR 122.1).
pub(in crate::control) fn have<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    id: u8,
) -> u32 {
    let r = cx.g.regions();
    r.slots.get(usize::from(slot)).map_or(0, |s| {
        if id == ANY_COUNTER {
            counter::counters_total(r.counter_spill, s)
        } else {
            counter::counters_in(r.counter_spill, s, id)
        }
    })
}

/// Whether a cost of `seat` that puts (`AddCounters`) or takes (`RemoveCounters`) the
/// counters `word` (kind and amount) on the object in `si` can't be paid, since an effect
/// says that this can't happen (CR 614.17b, 614.17c).
pub(super) fn cant<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    event: K,
    (si, seat): (usize, u8),
    word: u32,
) -> bool {
    watched(cx)
        && super::tap::cant_event(cx, si, event, |b, o| {
            Event::new(event, b).with_a(o).with_seat(seat).with_c(word)
        })
}

/// Whether some card of the program may say that counters can't be put or removed, so that a
/// cost has to ask ([`cant`], [`super::energy`]).
pub(super) fn watched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    // Engine point (CR 614.17b): wrong, a cost of counters that can't happen is payable.
    cx.env.derive.prog.has_cant_move() && !gx_state::mutant::on("cant-counter-cost-payable")
}

/// [`cant`] for a leg on the source in `slot`; for counters of any kind, whether too few of them
/// can be taken.
fn cant_self<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    l: &Leg,
) -> bool {
    if !watched(cx) {
        return false;
    }
    let ((amount, kind), at) = (owed(cx, slot, l), (usize::from(slot), seat));
    if l.kind == leg::ADD_COUNTERS_SELF {
        return cant(
            cx,
            K::AddCounters,
            at,
            u32::from(kind) | u32::from(amount) << 8,
        );
    }
    if kind != ANY_COUNTER {
        let word = u32::from(kind) | u32::from(amount) << 8;
        // None is removed by "any number" of 0, so nothing is stopped (CR 601.2b, 614.17b).
        return amount > 0 && cant(cx, K::RemoveCounters, at, word);
    }
    // Of any kind: those that can be taken have to be enough.
    free(cx, at, kind) < u32::from(amount)
}

/// The counters of `kind`, [`ANY_COUNTER`] for all, on the object in `si` that a cost of `seat` can take, those left
/// out that an effect says can't go (CR 614.17b).
pub(super) fn free<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, seat): (usize, u8),
    kind: u8,
) -> u32 {
    let slot = si as u16;
    if !watched(cx) {
        return have(cx, slot, kind);
    }
    let ids = if kind == ANY_COUNTER {
        1..ANY_COUNTER
    } else {
        kind..kind + 1
    };
    let mut n = 0;
    for id in ids {
        let there = have(cx, slot, id);
        if there > 0 && !cant(cx, K::RemoveCounters, (si, seat), u32::from(id) | 1 << 8) {
            n += there;
        }
    }
    n
}

/// Whether `seat` can pay leg `l` of the source in `slot` now (CR 602.2b, 122.6): a remove
/// leg needs `amount` counters of its kind on the source; an add leg is always payable,
/// but for an effect that says the counters can't be put or taken ([`cant_self`]).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    l: &Leg,
) -> bool {
    if !well_formed(l) || cant_self(cx, (slot, seat), l) {
        return false;
    }
    if l.kind == leg::ADD_COUNTERS_SELF {
        return true;
    }
    let (amount, kind) = owed(cx, slot, l);
    // Mutant: a source with no counter pays a cost of counters of any kind.
    if kind == ANY_COUNTER && gx_state::mutant::on("remove-counters-any-needs-none") {
        return true;
    }
    have(cx, slot, kind) >= u32::from(amount)
}

/// Pays leg `l` (CR 118.3, 601.2h, 122.6): the source gains or loses the
/// counters in one `AddCounters`/`RemoveCounters` row under the undo mark.
/// A row a `class::CANT` replacement drops pays nothing, so the leg fails and
/// the activation rolls back (CR 614.17c).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    l: &Leg,
    nx: u8,
) -> Result<Paid, StepError> {
    if !well_formed(l) {
        return Ok(Paid::Fail);
    }
    let (amount, kind) = owed(cx, src.slot, l);
    let remove = l.kind != leg::ADD_COUNTERS_SELF;
    // The X kept is a byte: more counters than it holds stop the game by name, never a smaller number.
    let there = have(cx, src.slot, kind);
    if spell_legs::takes_all_counters(l) && there > u32::from(u8::MAX) {
        return Err(StepError::Stall(CapacityExceeded {
            what: Capacity::ChosenNumber,
            need: there,
            free: u32::from(u8::MAX),
        }));
    }
    // CR 608.2h, 601.2h: "all" is the number there as the part is paid, whatever it was before.
    if spell_legs::takes_all_counters(l) && !gx_state::mutant::on("all-counters-not-kept") {
        xcost::keep(cx, f, amount.into())?;
    }
    if remove && have(cx, src.slot, kind) < u32::from(amount) {
        return Ok(Paid::Fail);
    }
    let event = if remove {
        K::RemoveCounters
    } else {
        K::AddCounters
    };
    let mut rows = [(kind, amount), (0, 0)];
    if remove && kind == ANY_COUNTER && there > u32::from(amount) {
        if cx.read(f.at as usize + PART, 1) >> 4 == 0 {
            kinds::begin(cx, f, 0)?;
            let part = cx.read(f.at as usize + PART, 1);
            cx.set(f.at as usize + PART, 1, part | 0x10)?;
        }
        match kinds::ask(cx, f, (src, kinds::OF_COST), amount)? {
            kinds::Said::Pay(k) => rows = k,
            kinds::Said::Asked => return Ok(Paid::On(Flow::Continue)),
            kinds::Said::Short => return Ok(Paid::Fail),
        }
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    for (kind, amount) in rows {
        if amount > 0 && !take_rows(cx, f, src, (event, kind, amount))? {
            return Ok(Paid::Fail);
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Moves on to leg `nx` once every object of leg `l` is picked: each was paid with at its pick, but one whose
/// counter goes and whose player has not said which ([`take_picked`]).
pub(super) fn after_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    nx: u8,
) -> Result<Paid, StepError> {
    if kinds::unnamed(l) {
        take_picked(cx, f, nx)
    } else {
        super::pass(cx, f.at as usize, nx)
    }
}

/// Pays a part that takes one counter of no named kind off a permanent the payer picked, once the kind is
/// said, and moves on to leg `nx` (CR 601.2h, 602.2b).
fn take_picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    nx: u8,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let si = cx.read(at + super::PICKS_AT, 2) as usize;
    let o = super::event::object(cx.g, si);
    let (kind, amount) = match kinds::ask(cx, f, (o, kinds::OF_PICK), 1)? {
        kinds::Said::Pay([one, _]) => one,
        kinds::Said::Asked => return Ok(Paid::On(Flow::Continue)),
        kinds::Said::Short => return Ok(Paid::Fail),
    };
    cx.set(at + PART, 1, u64::from(nx))?;
    if !super::event::takes_none() && !take_rows(cx, f, o, (K::RemoveCounters, kind, amount))? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}

/// The rows that take or put `amount` counters of `kind` on `src`: one row, or for
/// `ANY_COUNTER`, where all go, one per kind in id order until the amount is out (CR 122.1).
/// `false` when a replacement drops a row.
pub(super) fn take_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (event, kind, amount): (K, u8, u8),
) -> Result<bool, StepError> {
    let mut left = u32::from(amount);
    let mut id = if kind == ANY_COUNTER { 1 } else { kind };
    while left > 0 {
        let take = if kind == ANY_COUNTER {
            left.min(have(cx, src.slot, id))
        } else {
            left
        };
        // Mutant: the removal of any kind takes no counter.
        if kind == ANY_COUNTER && gx_state::mutant::on("remove-counters-any-takes-none") {
            break;
        }
        if take > 0 {
            let word = u32::from(id) | take << 8;
            let ev = paid_by(
                cx,
                f,
                Event::new(event, 0).with_a(src.to_u32()).with_c(word),
            );
            if !super::emit(cx, f, &ev)? {
                return Ok(false);
            }
            left -= take;
        }
        // Mutant: the removal of any kind stops after the first kind it takes from.
        let first =
            left < u32::from(amount) && gx_state::mutant::on("remove-counters-any-first-kind-only");
        if kind != ANY_COUNTER || first || id == ANY_COUNTER - 1 {
            break;
        }
        id += 1;
    }
    Ok(true)
}

/// `ev`, a counter row a cost stages, with the activation's source in `b` and
/// its payer in `seat`: the player who pays a cost removes or puts the
/// counters (CR 602.2b, 118.3, 122.6).
pub(super) fn named(ev: Event, by: By) -> Event {
    let ev = match ev.event_kind() {
        Some(K::AddCounters) => ev.with_b(by.src).with_cause(NOT_BY_EFFECT),
        _ => ev.with_b(by.src),
    };
    // Engine point (`gx-scenario` `eng_counter_putter`): the row names no payer,
    // so "you remove" hears the active player.
    if gx_state::mutant::on("counter-cost-names-no-payer") {
        return ev;
    }
    ev.with_seat(by.seat)
}

/// [`named`] for the activation in frame `f`.
pub(super) fn paid_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: Event,
) -> Event {
    let at = f.at as usize;
    let by = By {
        seat: cx.read(at + SEAT, 1) as u8,
        src: cx.read(at + OBJ, 4) as u32,
        cycling: false,
    };
    named(ev, by)
}
