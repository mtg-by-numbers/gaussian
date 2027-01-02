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
//! `pips * total` (saturating) across active records. A record whose number the
//! spell's own routine counts ([`counted_amount`]) takes that number: a condition
//! ("costs {1} less if you control a Wizard", CR 601.2f) is 1 while it holds, else
//! 0, and any other record under one counts only while it is not 0 ([`holds`],
//! CR 118.9, 601.3).
//!
//! A number is counted with the card on the stack ([`on_the_stack`]), for the listing too.
//!
//! Cost: zero reads past one flag test when the face has no `counted()` record;
//! otherwise one `Chars` pull and one battlefield walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::side;
use gx_prog::spell::tally::ANY_OPPONENT;
use gx_prog::spell::{CountRead, Pips};
use gx_state::event::chars_field::{CHARS_PT, FieldMask};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::on_stack;
use crate::control::trigger::count::read_count;
use crate::control::{Ctx, GameStore, StepError};

/// The total cost reduction from every active `counted()` casting record on
/// `(card, face)` for `seat` (CR 601.2f, 118.7a, 702.41a, 702.41b), the card
/// in `slot` being the one cast.
#[inline]
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_casting() {
        return Ok([0; 8]);
    }
    let counts = chars::casting_active(prog, card, face).filter(|c| own_count(c));
    let Some(reads) = counts.map(reads).reduce(|a, b| a | b) else {
        return Ok([0; 8]);
    };
    on_the_stack(cx, (slot, seat, face), reads, |cx| {
        count_reduction(cx, seat, slot, (card, face))
    })
}

/// The characteristics that the count of `c` reads: any for a number or a total power, else no size
/// that its filter does not ask for.
const fn reads(c: &Casting) -> FieldMask {
    if c.by_value() || c.per_power() {
        FieldMask::MAX
    } else if c.tally() {
        0
    } else {
        !CHARS_PT | c.alt.filter.chars_reads
    }
}

/// What `read` counts, which reads `fields` of objects, for the spell that `seat` casts with face `face` of
/// the card in `slot`: with the card on the stack, as it is when its cost is determined (CR 601.2a,
/// 601.2f). Before that, a graveyard, exile or a size on the board can still count it where it lies.
pub(super) fn on_the_stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat, face): (u16, u8, u8),
    fields: FieldMask,
    read: impl Fn(&mut Ctx<'_, '_, J, L, G, C>) -> Result<R, StepError>,
) -> Result<R, StepError> {
    let n = cx.layout_seats();
    let at = cx.g.regions().slots.get(usize::from(slot));
    let from = at.map_or(ZoneKind::Stack, |s| zone::kind(s.zone, n));
    let hand = at.is_some_and(|s| s.zone == zone::hand(usize::from(seat)));
    // Engine point (CR 601.2a, wrong): the card is counted where it lies.
    let stays = gx_state::mutant::on("cost-counts-the-card-where-it-lies");
    let counted = match from {
        ZoneKind::Stack => false,
        _ if stays || fields == 0 => false,
        _ if hand || matches!(from, ZoneKind::Command) => fields & on_stack::writes(cx, seat)? != 0,
        _ => true,
    };
    if counted && let Some(said) = on_stack::with(cx, (slot, seat, face), &read)? {
        return said;
    }
    read(cx)
}

/// Whether the reduction `c` is counted from the game.
const fn own_count(c: &Casting) -> bool {
    c.counted() || c.tally() || c.by_value()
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
    for &c in chars::casting_active(prog, card, face).filter(|c| own_count(c)) {
        if let Some(slot) = records.get_mut(n) {
            *slot = c;
            n += 1;
        }
    }
    let mut totals = [0i32; MAX_PER_FACE];
    let slice = records.get(..n).unwrap_or(&[]);
    for (rec, total) in slice.iter().zip(totals.iter_mut()) {
        if rec.tally() {
            gx_prog::spell::tally::assert_read(prog.tally_reads(), rec.subtype);
            *total = tally(cx.g, seat, rec.subtype);
        }
    }
    if slice.iter().any(|r| r.by_value()) {
        value_totals(cx, (seat, slot), (card, face), slice, &mut totals)?;
    }
    if slice.iter().any(|r| r.counted()) {
        count(cx, seat, slice, &mut totals)?;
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
        if let Some(r) = number_of(prog, card_face, rec) {
            let n = counted_amount(cx, (seat, slot), card_face, r)?;
            // Engine point: wrong, a reduction applies whether its condition holds or not.
            *total = n.max(i32::from(gx_state::mutant::on("cost-condition-ignored")));
            read = true;
        }
    }
    cx.pull(ViewId::Chars)?;
    let (f, v) = (cx.g.facts(), cx.d.view());
    for (rec, total) in records.iter().zip(totals.iter_mut()) {
        if read && number_of(prog, card_face, rec).is_some() {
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

/// The number the spell's routine counts for record `rec` of face `face` of `card`, if it has one
/// (`Program::cast_extra`; CR 601.2f). `rec` is a record of the program's own list or a copy of one
/// that no other record equals.
fn number_of(prog: &dyn Program, (card, face): (u16, u8), rec: &Casting) -> Option<CountRead> {
    if prog.side_flags() & side::flag(side::CAST_EXTRA) == 0 {
        return None;
    }
    let records = prog.casting(card, face);
    let at = records
        .iter()
        .position(|r| core::ptr::eq(r, rec))
        .or_else(|| records.iter().position(|r| r == rec))?;
    let extra = prog.cast_extra(card, face, u8::try_from(at).ok()?)?;
    extra.number
}

/// The record of face `face` of `card` whose number is read as the spell becomes cast (CR 601.2i), if it has one:
/// an optional cost's, or one that is there for the note alone.
pub(super) fn noted(prog: &dyn Program, card_face: (u16, u8)) -> Option<&Casting> {
    if prog.side_flags() & side::flag(side::CAST_EXTRA) == 0 {
        return None;
    }
    let mut records = prog.casting(card_face.0, card_face.1).iter();
    records.find(|r| r.noted() && number_of(prog, card_face, r).is_some())
}

/// [`holds`] with the card on the stack, where an alternative cost is chosen (CR 118.9, 601.2a, 601.2b).
pub(super) fn holds_there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    rec: &Casting,
) -> Result<bool, StepError> {
    let number = number_of(cx.env.derive.prog, card_face, rec);
    let fields = number.map_or(0, |_| FieldMask::MAX);
    on_the_stack(cx, (slot, seat, card_face.1), fields, |cx| {
        holds(cx, (seat, slot), card_face, rec)
    })
}

/// Whether the number beside record `rec`, a condition's, is not 0 for `seat` casting the card in
/// `slot`; true for a record with none. Read with the caster as "you", as the spell is begun or its
/// total cost determined (CR 601.2b, 601.2f, 601.3c, 118.9).
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    card_face: (u16, u8),
    rec: &Casting,
) -> Result<bool, StepError> {
    let Some(read) = number_of(cx.env.derive.prog, card_face, rec) else {
        return Ok(true);
    };
    Ok(counted_amount(cx, (seat, slot), card_face, read)? != 0)
}

/// This-turn tally `id` of `seat` (`gx_prog::spell::tally`, with `EVERY_SEAT` for every seat's sum,
/// or `ANY_OPPONENT` for the sum over the other seats, CR 102.3).
fn tally<G: GameStore>(g: &mut G, seat: u8, id: u16) -> i32 {
    // Engine point: the tally of the caster's own seat alone, whichever
    // seats the reduction names.
    let own = gx_state::mutant::on("reduction-tally-reads-caster");
    if !own && id & ANY_OPPONENT != 0 {
        return super::costmods::typed::tally_of(g, seat, id).min(255);
    }
    let n = if own {
        crate::exec::tally::read(g, usize::from(seat), id & 0xFF)
    } else {
        crate::exec::tally::read(g, usize::from(seat), id)
    };
    n.map_or(0, |n| n.min(255) as i32)
}

/// Adds to `totals[i]` the count of `records[i]` (CR 601.2f, 118.7a): its
/// matching phased-in permanents (the caster's, or every controller's), one
/// each or their power, or its matching cards in the caster's graveyard.
/// Pulls `Chars` once and walks the battlefield once.
fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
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
            // A tally, value or graveyard record does not walk the battlefield.
            if rec.by_value()
                || rec.tally()
                || rec.from_yard()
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
    // CR 601.2f, 118.7a: "for each card of a type in your graveyard".
    if records.iter().any(|r| r.from_yard()) {
        let ys = zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        );
        let yard = ys
            .iter()
            .filter(|&&si| is_card(r.slots, si, r.n))
            .filter_map(|&si| chars::get(&v, usize::from(si)).map(|e| chars::types(&e)));
        add_yard(yard, records, totals);
    }
    Ok(())
}

/// Whether `si` holds a real card (CR 108.2).
fn is_card(slots: &[gx_state::store::d01_store_identity_zones::Slot], si: u16, n: usize) -> bool {
    slots
        .get(usize::from(si))
        .is_some_and(|s| !zone::no_card(s, n))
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

/// The reduction each record gives for its counted total (CR 118.7a).
fn pips_of(records: &[Casting], totals: &[i32]) -> Pips {
    let mut red: Pips = [0; 8];
    for (rec, &total) in records.iter().zip(totals.iter()) {
        let count = u8::try_from(total.clamp(0, 255)).unwrap_or(0);
        for (dst, &p) in red.iter_mut().zip(rec.pips.iter()) {
            *dst = dst.saturating_add(p.saturating_mul(count));
        }
    }
    red
}
