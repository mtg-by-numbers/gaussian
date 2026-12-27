//! `gx-core::control::cast::affinity`: a spell's own counted cost reductions:
//! Affinity for a card type or subtype (CR 702.41a, 702.41b, 205.3) and total
//! power of matching permanents (CR 601.2f, 118.7a).
//!
//! Walks phased-in permanents on the battlefield whose layer-2 controller is
//! `seat` and that match each counted (`flag::PER_TYPE` or `flag::PER_POWER`)
//! casting record's `per_types` mask (or layer-4 `subtype` when `per_types` is
//! 0): `+1` per matching permanent for `per_type()` and `+power` (layer-7
//! power, which may be negative, and 0 for a noncreature, CR 208.3) for
//! `per_power()`. Clamps each record's total to `0..=255` and sums
//! `pips * total` (saturating) across active records; a conditional record
//! (`flag::AT_LEAST`, "costs {1} less if you control a Wizard", CR 601.2f)
//! takes `pips` once when its total reaches `at_least`, else none. The same
//! walk reads an alternative cost's battlefield-count condition ([`holds`],
//! CR 118.9: "if there are thirteen or more creatures on the battlefield").
//!
//! Cost: zero reads past one flag test when the face has no `counted()` record;
//! otherwise one `Chars` pull and one battlefield walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::side;
use gx_prog::side::CastExtra;
use gx_prog::spell::{Cond, CountRead, Pips, cond};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use crate::control::trigger::count::read_count;
use crate::control::{Ctx, GameStore, StepError};

/// The total cost reduction from every active `counted()` casting record on
/// `(card, face)` for `seat` (CR 601.2f, 118.7a, 702.41a, 702.41b), the card
/// in `slot` being the one cast: a graveyard count never counts it (CR
/// 601.2a: it is on the stack once cast, even when listed from there).
#[inline]
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_casting()
        || !chars::casting_active(prog, card, face).any(|c| {
            c.counted() || (c.reduces() && (c.seat_counter() || c.tally() || c.by_value()))
        })
    {
        return Ok([0; 8]);
    }
    count_reduction(cx, seat, slot, (card, face))
}

#[inline(never)]
fn count_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    let mut records = [Casting::NONE; MAX_PER_FACE];
    let mut n = 0usize;
    for &c in chars::casting_active(prog, card, face)
        .filter(|c| c.counted() || (c.reduces() && (c.seat_counter() || c.tally() || c.by_value())))
    {
        if let Some(slot) = records.get_mut(n) {
            *slot = c;
            n += 1;
        }
    }
    let mut totals = [0i32; MAX_PER_FACE];
    let slice = records.get(..n).unwrap_or(&[]);
    for (rec, total) in slice.iter().zip(totals.iter_mut()) {
        if rec.seat_counter() {
            *total = seat_counter_max(cx.g, seat, rec.subtype);
        } else if rec.reduces() && rec.tally() {
            // CR 601.2f, 118.7: a reduction while a this-turn tally reaches
            // its least count, read as the total cost is determined.
            gx_prog::spell::tally::assert_read(prog.tally_reads(), rec.subtype);
            *total = tally_max(cx.g, prog, seat, rec.subtype);
        }
    }
    if slice.iter().any(|r| r.by_value()) {
        value_totals(cx, (seat, slot), (card, face), slice, &mut totals)?;
    }
    if slice.iter().any(|r| r.counted()) {
        count(cx, seat, slot, slice, &mut totals)?;
        affinity_points(slice, &mut totals);
    }
    Ok(pips_of(slice, totals.get(..n).unwrap_or(&[])))
}

/// The totals of the records that count a value of the caster (`flag::VALUE`,
/// CR 601.2f, 118.7a): the size of its party (CR 700.8) or its devotion to the
/// record's colours (CR 700.5), read once, as the total cost is determined.
/// Devotion is `gx-view`'s count, the one `GET #PIPS` sums on the op path.
#[inline(never)]
fn value_totals<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    records: &[Casting],
    totals: &mut [i32],
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let mut read = false;
    for (rec, total) in records.iter().zip(totals.iter_mut()) {
        if let Some(r) = extra_of(prog, card_face, rec).and_then(|x| x.amount) {
            *total = counted_amount(cx, (seat, slot), card_face, r)?;
            read = true;
        }
    }
    cx.pull(ViewId::Chars)?;
    let (f, v) = (cx.g.facts(), cx.d.view());
    for (rec, total) in records.iter().zip(totals.iter_mut()) {
        if read && extra_of(prog, card_face, rec).is_some_and(|x| x.amount.is_some()) {
            continue;
        }
        if rec.party() {
            let size = i32::from(gx_view::chars::party::size(prog, &f, &v, seat));
            let ignored = gx_state::mutant::on("party-reduction-ignored");
            *total = if ignored { 0 } else { size };
        } else if rec.devotion() != 0 {
            let n = gx_view::chars::devotion::of_seat(prog, &f, &v, seat, rec.devotion());
            let ignored = gx_state::mutant::on("devotion-reduction-ignored");
            *total = if ignored {
                0
            } else {
                i32::try_from(n).unwrap_or(i32::MAX)
            };
        }
    }
    Ok(())
}

/// Engine points (CR 702.41a, 702.41b): wrong, affinity counts nothing, or
/// only the first instance of it counts. Debug builds only.
#[cold]
fn affinity_points(records: &[Casting], totals: &mut [i32]) {
    let nothing = gx_state::mutant::on("affinity-counts-nothing");
    let first = gx_state::mutant::on("affinity-first-only");
    if !nothing && !first {
        return;
    }
    let mut seen = false;
    for (rec, total) in records.iter().zip(totals.iter_mut()) {
        if rec.per_type() && (nothing || core::mem::replace(&mut seen, true)) {
            *total = 0;
        }
    }
}

/// Engine point (CR 702.41a, 205.3): wrong, affinity for a subtype counts
/// every permanent. Debug builds only.
#[cold]
fn subtype_all_point(rec: &Casting) -> bool {
    rec.per_type() && gx_state::mutant::on("affinity-subtype-counts-all")
}

/// The number the count ops `read` of the spell's routine give for `seat`
/// casting the card in `slot` (CR 601.2f).
#[inline(never)]
fn counted_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (card, face): (u16, u8),
    read: CountRead,
) -> Result<i32, StepError> {
    let spell = cx.env.derive.prog.spell(card, face);
    let at = cx.g.regions().slots.get(usize::from(slot));
    let (Some(spell), Some(incarnation)) = (spell, at.map(|s| s.incarnation)) else {
        return Ok(0);
    };
    let o = ObjRef { slot, incarnation };
    let n = read_count(cx, (o, seat), (false, &spell), read)?;
    Ok(i32::try_from(n).unwrap_or(i32::MAX))
}

/// The condition beside record `rec` of face `face` of `card`, if it has one
/// (`Program::cast_extra`; CR 601.2f). `rec` is a record of the program's own
/// list or a copy of one that no other record equals.
fn cond_of<'p>(prog: &'p dyn Program, card_face: (u16, u8), rec: &Casting) -> Option<&'p Cond> {
    let extra = extra_of(prog, card_face, rec)?;
    (extra.cond.kind != cond::NONE).then_some(&extra.cond)
}

/// What stands beside record `rec` (`Program::cast_extra`).
fn extra_of<'p>(
    prog: &'p dyn Program,
    (card, face): (u16, u8),
    rec: &Casting,
) -> Option<&'p CastExtra> {
    if prog.side_flags() & side::flag(side::CAST_EXTRA) == 0 {
        return None;
    }
    let records = prog.casting(card, face);
    let at = records
        .iter()
        .position(|r| core::ptr::eq(r, rec))
        .or_else(|| records.iter().position(|r| r == rec))?;
    prog.cast_extra(card, face, u8::try_from(at).ok()?)
}

/// Whether the condition beside record `rec` holds for `seat` casting the card
/// in `slot`, true for a record with none: read with the caster as "you", as
/// the spell is begun or its total cost determined (CR 601.2f, 601.3c).
pub(super) fn extra_holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    rec: &Casting,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(c) = cond_of(prog, card_face, rec) else {
        return Ok(true);
    };
    cx.pull(ViewId::Chars)?;
    let src = cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    let v = cx.d.view();
    Ok(crate::trigger::cond::holds_view(
        cx.g, &v, prog, c, seat, src,
    ))
}

/// Whether `rec` is a reduction with its condition beside it: no other reader
/// of the records may count it.
pub(super) fn conditioned(prog: &dyn Program, card_face: (u16, u8), rec: &Casting) -> bool {
    cond_of(prog, card_face, rec).is_some()
}

/// Adds to `red` the pips of the face's reductions whose condition, beside the
/// record, holds now (CR 601.2f, 118.7).
pub(super) fn add_conditional<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
    red: &mut Pips,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if prog.side_flags() & side::flag(side::CAST_EXTRA) == 0 {
        return Ok(());
    }
    for rec in chars::casting_active(prog, card, face).filter(|c| c.reduces()) {
        if conditioned(prog, (card, face), rec) && extra_holds(cx, (seat, slot), (card, face), rec)?
        {
            for (r, p) in red.iter_mut().zip(rec.pips) {
                *r = r.saturating_add(p);
            }
        }
    }
    Ok(())
}

/// Whether the condition of an alternative cost `rec` holds for `seat`
/// casting the card in `slot` (CR 118.9, 601.2b, 702.137a): the one beside
/// the record ([`extra_holds`]); else a battlefield
/// count (`flag::ALTERNATIVE | flag::AT_LEAST`) reaches `rec.at_least`, or a
/// this-turn tally (`flag::TALLY`, `rec.subtype` as tally id) reaches
/// `rec.at_least`. A record with no condition holds with no walk.
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    card_face: (u16, u8),
    rec: &Casting,
) -> Result<bool, StepError> {
    if gx_state::mutant::on("alt-cost-condition-ignored") {
        return Ok(true);
    }
    if !extra_holds(cx, (seat, slot), card_face, rec)? {
        return Ok(false);
    }
    if !rec.at_least() {
        return Ok(true);
    }
    if rec.tally() {
        gx_prog::spell::tally::assert_read(cx.env.derive.prog.tally_reads(), rec.subtype);
        return Ok(tally_holds(
            cx.g,
            cx.env.derive.prog,
            seat,
            rec.subtype,
            rec.at_least,
        ));
    }
    if rec.seat_counter() {
        return Ok(seat_counter_max(cx.g, seat, rec.subtype) >= i32::from(rec.at_least));
    }
    let mut total = [0i32; 1];
    count(cx, seat, slot, core::slice::from_ref(rec), &mut total)?;
    Ok(if rec.at_most() {
        total[0] <= i32::from(rec.at_least)
    } else {
        total[0] >= i32::from(rec.at_least)
    })
}

/// The greatest this-turn tally `id` (see [`tally_holds`] for the flags) of
/// `seat`, or of a living opponent when `ANY_OPPONENT` is set.
fn tally_max<G: GameStore>(g: &mut G, prog: &dyn Program, seat: u8, id: u16) -> i32 {
    let read = |g: &mut G, s: u8, id: u16| -> i32 {
        crate::exec::tally::read(g, usize::from(s), id).map_or(0, |n| n.min(255) as i32)
    };
    // Engine point: the tally of the caster's own seat alone, whichever
    // seats the condition names.
    if gx_state::mutant::on("reduction-tally-reads-caster") {
        return read(g, seat, id & 0xFF);
    }
    if id & gx_prog::spell::tally::ANY_OPPONENT == 0 {
        return read(g, seat, id);
    }
    let id = id & !gx_prog::spell::tally::ANY_OPPONENT;
    let n = crate::exec::seats(g).min(8) as u8;
    let mut best = 0i32;
    for s in 0..n {
        if s != seat && !crate::exec::tally::forgets(g, prog, s, id) {
            best = best.max(read(g, s, id));
        }
    }
    best
}

/// Whether this-turn tally `id` (`gx_prog::spell::tally`, with
/// [`gx_prog::spell::tally::ANY_OPPONENT`] for some opponent still in the game,
/// CR 102.2, 800.4a) is at least `at_least` for `seat` (CR 702.137a, 500.4).
fn tally_holds<G: GameStore>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
    id: u16,
    at_least: u8,
) -> bool {
    let need = u32::from(at_least);
    if id & gx_prog::spell::tally::ANY_OPPONENT == 0 {
        return crate::exec::tally::read(g, usize::from(seat), id).is_some_and(|n| n >= need);
    }
    let id = id & !gx_prog::spell::tally::ANY_OPPONENT;
    if gx_state::mutant::on("spectacle-history-reads-controller") {
        return crate::exec::tally::read(g, usize::from(seat), id).is_some_and(|n| n >= need);
    }
    let n = crate::exec::seats(g).min(8) as u8;
    (0..n).any(|s| {
        s != seat
            && !crate::exec::tally::forgets(g, prog, s, id)
            && crate::exec::tally::read(g, usize::from(s), id).is_some_and(|v| v >= need)
    })
}

/// Greatest seat-counter count of kind `id & !ANY_OPPONENT`
/// (`gx_state::event::counter`) across living opponents when `ANY_OPPONENT` is
/// set, or the caster's own count otherwise (CR 122.1f, 102.2, 800.4a).
fn seat_counter_max<G: GameStore>(g: &mut G, seat: u8, id: u16) -> i32 {
    let read = |g: &mut G, s: u8, kind: u8| -> i32 {
        let Some(st) = g.regions().seats.get(usize::from(s)) else {
            return 0;
        };
        match kind {
            gx_state::event::counter::POISON => i32::from(st.poison),
            gx_state::event::counter::RAD => i32::from(st.rad),
            gx_state::event::counter::ENERGY => i32::from(st.energy),
            _ => 0,
        }
    };
    let kind = (id & !gx_prog::spell::tally::ANY_OPPONENT) as u8;
    if id & gx_prog::spell::tally::ANY_OPPONENT == 0 {
        return read(g, seat, kind);
    }
    let n = crate::exec::seats(g).min(8) as u8;
    // CR 702.125a-b: undaunted counts the opponents still in the game.
    if u16::from(kind) == gx_prog::casting::LIVING_OPPONENTS {
        let counts_left = gx_state::mutant::on("undaunted-counts-departed");
        return (0..n)
            .filter(|&s| s != seat && (counts_left || !crate::exec::each::left(g, s)))
            .count() as i32;
    }
    let mut best = 0i32;
    for s in 0..n {
        if s != seat && !crate::exec::each::left(g, s) {
            best = best.max(read(g, s, kind));
        }
    }
    best
}

/// Adds to `totals[i]` the count of `records[i]` (CR 601.2f, 118.7a): its
/// matching phased-in permanents (the caster's, or every controller's), one
/// each or their power, or its matching cards in the caster's graveyard,
/// never the card in `slot`. Pulls `Chars` once and walks the battlefield
/// once.
fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    records: &[Casting],
    totals: &mut [i32],
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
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
        let types = chars::types(&e);
        for (rec, total) in records.iter().zip(totals.iter_mut()) {
            // A graveyard, hand or seat-counter record does not walk the battlefield.
            if rec.seat_counter()
                || rec.by_value()
                || (rec.reduces() && rec.tally())
                || rec.from_yard()
                || rec.from_hand()
                || (e.controller() != seat && !rec.any_controller())
            {
                continue;
            }
            let matches = if rec.filtered() {
                // CR 601.2f, 109.5: the filter's own "you" is the caster.
                let o = ObjRef {
                    slot: si,
                    incarnation: s.incarnation,
                };
                let fcx = FilterCx {
                    controller: seat,
                    ..FilterCx::EMPTY
                };
                let mut c = chars::candidate(prog, &e, o.to_u32(), &rec.alt.filter, Some(s));
                crate::facts::fill_turn_history(&mut c, &rec.alt.filter, &r, usize::from(si));
                pf::test(&rec.alt.filter, &c, &fcx)
                    || gx_state::mutant::on("filtered-count-ignores-filter")
            } else if rec.per_types != 0 {
                types & rec.per_types != 0
            } else if rec.subtype != 0 {
                chars::has_subtype(prog, &e, rec.subtype) || subtype_all_point(rec)
            } else {
                false
            };
            if matches {
                // A noncreature counts 0: it has no power (CR 208.3).
                let delta = if rec.per_power() {
                    chars::power(&v, usize::from(si)).map_or(0, i32::from)
                } else {
                    1
                };
                *total = total.saturating_add(delta);
            }
        }
    }
    // CR 601.2f, 118.7a: "for each card of a type in your graveyard"; the card
    // being cast is on the stack by then (CR 601.2a), so it is not counted,
    // even when the listing tests it where it lies in that graveyard.
    if records.iter().any(|r| r.from_yard()) {
        let ys = zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        );
        let counts_self = gx_state::mutant::on("yard-count-counts-itself");
        let yard = ys
            .iter()
            .filter(|&&si| si != slot || counts_self)
            .filter_map(|&si| chars::get(&v, usize::from(si)).map(|e| chars::types(&e)));
        add_yard(yard, records, totals);
    }
    // CR 601.2a, 601.2b, 601.2f: "no <type> cards in your hand"; the card
    // being cast is on the stack by then (CR 601.2a), so it is never counted,
    // even when the listing tests it where it sits in that hand.
    if records.iter().any(|r| r.from_hand()) {
        let hs = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let hand = hs
            .iter()
            .filter(|&&si| si != slot)
            .filter_map(|&si| chars::get(&v, usize::from(si)).map(|e| chars::types(&e)));
        add_hand(hand, records, totals);
    }
    Ok(())
}

/// Adds one to each hand-counting record's total per card of its types.
fn add_hand(hand: impl Iterator<Item = u16>, records: &[Casting], totals: &mut [i32]) {
    for types in hand {
        for (rec, total) in records.iter().zip(totals.iter_mut()) {
            if rec.from_hand() && types & rec.per_types != 0 {
                *total = total.saturating_add(1);
            }
        }
    }
}

/// Adds one to each graveyard-counting record's total per card of its types.
fn add_yard(yard: impl Iterator<Item = u16>, records: &[Casting], totals: &mut [i32]) {
    for types in yard {
        for (rec, total) in records.iter().zip(totals.iter_mut()) {
            if rec.from_yard() && types & rec.per_types != 0 {
                *total = total.saturating_add(1);
            }
        }
    }
}

/// The reduction each record gives for its counted total (CR 118.7a); a
/// conditional record's applies once when its total reaches the least count
/// (CR 601.2f: "if you control a Wizard"). Records carrying `flag::AND_NEXT`
/// conjoin their condition onto the following record in the chain.
fn pips_of(records: &[Casting], totals: &[i32]) -> Pips {
    let mut red: Pips = [0; 8];
    let mut chain_ok = true;
    for (rec, &total) in records.iter().zip(totals.iter()) {
        let mut count = u8::try_from(total.clamp(0, 255)).unwrap_or(0);
        if rec.at_least() {
            let cmp = if rec.at_most() {
                count <= rec.at_least
            } else {
                count >= rec.at_least
            };
            let holds = cmp || gx_state::mutant::on("cost-condition-ignored");
            count = u8::from(holds);
        }
        if rec.and_next() {
            chain_ok &= count != 0;
            continue;
        }
        let apply = chain_ok;
        chain_ok = true;
        if !apply || count == 0 {
            continue;
        }
        for (dst, &p) in red.iter_mut().zip(rec.pips.iter()) {
            *dst = dst.saturating_add(p.saturating_mul(count));
        }
    }
    red
}
