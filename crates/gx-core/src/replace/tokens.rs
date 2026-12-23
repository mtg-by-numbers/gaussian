//! Token creations under a count replacement (CR 614.1a, 111.1): "twice that
//! many tokens" is `routine::REPEAT` on a creation row. Each copy is a new
//! object, so it takes a free slot past every slot the batch already holds.
//! No free slot left is a capacity stall ([`ReplError::Staging`]), never a
//! wrong board.

use super::{ReplEntry, ReplError, Rows, affected_ok, controller_of, result, slot_of};
use gx_state::event::emit::{CREATE_EXTRA, CREATE_PATCH, CREATE_TOKEN, enter_face};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::free_scan;
use gx_state::zone::Cause;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, Bits, EMPTY, ReplIndex, flags, routine};

/// A copy of creation row `ev` with a slot of its own (the low half of `a`
/// is the slot, the high half the card).
pub(super) fn fresh_slot<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    ev: Event,
) -> Result<Event, ReplError> {
    let floor = rows
        .rows()
        .iter()
        .filter(|r| r.event_kind() == Some(K::ZoneMove) && r.cause == Cause::Create as u8)
        .map(|r| (r.a & 0xFFFF) as usize + 1)
        .max()
        .unwrap_or(0);
    let r = g.regions();
    let slot = free_scan::first_set_from(r.free, floor, r.slots.len()).ok_or(ReplError::Staging)?;
    Ok(ev.with_a((ev.a & 0xFFFF_0000) | slot as u32))
}

/// `routine::REPEAT` on row `at`: `arg` copies of the event in its place
/// (CR 614.1a). A token creation's copies each take a fresh slot.
pub(super) fn repeat<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    arg: u16,
) -> Result<u8, ReplError> {
    // A token rider adds or swaps a token in [`rider`], once the row is set.
    if arg & routine::TOKEN_MASK != 0 {
        return Ok(result::MODIFIED);
    }
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let create = ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Create as u8;
    // Engine point (CR 614.1a, 111.1, wrong): no copy of the creation is made.
    let copies = if gx_state::mutant::on("token-copy-not-made") && create {
        1
    } else {
        arg.max(1)
    };
    for _ in 1..copies {
        let mut copy = if create { fresh_slot(g, rows, ev)? } else { ev };
        // Engine point (CR 614.1a, 616.1, wrong): a doubled extra token loses
        // its extra-token mark so copy-only readers treat it as a copy.
        if create
            && copy.flags() & CREATE_EXTRA == CREATE_EXTRA
            && gx_state::mutant::on("token-repeat-drops-extra")
        {
            copy = copy.with_flags((copy.flags() & !CREATE_EXTRA) | CREATE_TOKEN);
        }
        rows.insert_child(at, copy)?;
    }
    Ok(result::INSTEAD)
}

/// After a [`routine::REPEAT`] token rider (`TOKEN_PLUS` or `TOKEN_SWAP`)
/// applied to creation row `at` (CR 614.1a, 111.1): "plus an additional token"
/// stages one token of the rider's face for the replacement's controller as a
/// child of the row, in a slot of its own, part of the same modified event, so
/// it enters tapped when the row does (CR 614.6; the attack of the effect that
/// makes the row collects it with the others, 508.4); "that many ... instead"
/// gives the row that face, its count, slot and flags kept.
pub(super) fn rider<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    at: usize,
    e: &ReplEntry,
) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    if ev.event_kind() != Some(K::ZoneMove) || ev.cause != Cause::Create as u8 {
        return Ok(());
    }
    let arg = routine::arg(e.routine);
    let (Some(src), Some(seat)) = (slot_of(g, e.source), controller_of(g, ch, e.source)) else {
        return Ok(());
    };
    let card = g.regions().slots.get(src).map_or(0, |s| s.card);
    let token = prog.repl_token(card, arg & routine::TOKEN_INDEX);
    if token == 0 || crate::exec::each::left(g, seat) {
        return Ok(());
    }
    // Engine point (CR 614.1a, wrong): the rider's token is never made.
    if gx_state::mutant::on("token-rider-dropped") {
        return Ok(());
    }
    if arg & routine::TOKEN_MASK == routine::TOKEN_SWAP {
        return swap(g, (prog, ch, e, token, seat), (idx, rows), at);
    }
    // "That many": one more token for each creation row the entry meets (CR
    // 614.1a); the rows are the event's, read before any extra joins them.
    let many = if arg & routine::TOKEN_THAT_MANY != 0 {
        let met = rows.rows();
        let n = met
            .iter()
            .filter(|r| is_create(r) && affected_ok(g, prog, ch, e, (r, met)))
            .count();
        // Engine point (CR 614.1a, wrong): one token however many the event makes.
        if gx_state::mutant::on("token-that-many-is-one") {
            1
        } else {
            n.max(1)
        }
    } else {
        1
    };
    // The event's flag is read as the effect's own word only while nothing else
    // has tapped the row: another's "enters tapped" may not meet the added
    // token, and the made token's own affects that token alone (CR 614.1d,
    // 614.6, 614.12). An effect that says "tapped" of a token that could tap
    // itself is noted as the batch is staged ([`result::EFFECT_TAPS`]).
    let tapping = tapping(idx, rows.applied_of(at));
    let replaced = if own_tap(prog, &ev) {
        rows.result & result::EFFECT_TAPS == 0
    } else {
        // Engine point (CR 614.6, wrong): a replacement's "enters tapped" is
        // read as the effect's.
        tapping != EMPTY && !gx_state::mutant::on("added-token-takes-replaced-tapped")
    };
    // Engine point (CR 614.6, wrong): the added token is never tapped.
    let tapped = if replaced || gx_state::mutant::on("added-token-untapped") {
        0
    } else {
        ev.flags() & enter_face::CREATE_TAPPED
    };
    for _ in 0..many {
        let slot = fresh_slot(g, rows, ev)?.a & 0xFFFF;
        let make = Event::zone_move(
            ev.batch,
            slot | u32::from(token) << 16,
            ev.c(),
            Cause::Create,
        )
        .with_b(u32::from(token) | u32::from(seat) << 24)
        .with_flags(CREATE_EXTRA | tapped);
        rows.insert_child(at, make)?;
        // Each of those meets the added token itself, a new object (CR
        // 614.12): what taps the row may or may not tap it.
        // Engine point (CR 614.12, wrong): what met the row does not meet the
        // added token.
        if gx_state::mutant::on("added-token-not-met-by-tapping") {
            continue;
        }
        let mut open = rows.applied_of(at + 1);
        open.iter_mut()
            .zip(tapping.iter())
            .for_each(|(w, t)| *w &= !*t);
        rows.set_applied(at + 1, open)?;
    }
    Ok(())
}

/// The routine of an "enters tapped" replacement.
const TAP: u16 = zone_repl(super::zone_redirect::TAPPED);

const fn zone_repl(arg: u16) -> u16 {
    (routine::ZONE_REPL as u16) << 12 | arg
}

/// Whether the token of creation row `ev` may be tapped by its own "enters
/// tapped" (CR 614.1d), which the row's flag does not tell from the effect's.
fn own_tap(prog: &dyn Program, ev: &Event) -> bool {
    // Engine point (CR 614.12, wrong): the token's own "enters tapped" is read
    // as the effect's.
    !gx_state::mutant::on("added-token-takes-own-tapped")
        && crate::act::entering::may_tap_itself(prog, ev)
}

/// The candidates `cand` of creation row `ev`, whose tapped flag is set. When
/// the effect set it, an "enters tapped" replacement changes nothing on the
/// token and is no choice (CR 614.6, 616.1), so [`rider`] still reads the flag
/// as the effect's word. All candidates stay in two cases: the token may tap
/// itself ([`own_tap`]), where the flag is not the effect's word and an added
/// token may still be tapped by the replacement (CR 614.1d, 614.12); and an
/// "enters untapped" one is among them, where the order decides (CR 616.1f).
#[cold]
#[inline(never)]
pub(super) fn tapped_already(
    idx: &ReplIndex<'_>,
    prog: &dyn Program,
    ev: &Event,
    cand: Bits,
) -> Bits {
    // Engine point (CR 614.6, wrong): it applies to a token already tapped.
    if !is_create(ev) || own_tap(prog, ev) || gx_state::mutant::on("tapping-meets-tapped-token") {
        return cand;
    }
    let (mut rest, mut out) = (cand, EMPTY);
    while let Some(j) = repl_index::first(&rest) {
        repl_index::remove(&mut rest, j);
        let id = idx.entry(j).routine;
        // Engine point (CR 616.1, wrong): the order is not asked.
        if id == zone_repl(super::zone_redirect::UNTAPPED)
            && !gx_state::mutant::on("tapping-skipped-beside-untapping")
        {
            return cand;
        }
        if id != TAP {
            repl_index::insert(&mut out, j);
        }
    }
    out
}

/// The "enters tapped" replacements among the entries `applied`.
fn tapping(idx: &ReplIndex<'_>, mut applied: Bits) -> Bits {
    let mut out = EMPTY;
    while let Some(j) = repl_index::first(&applied) {
        repl_index::remove(&mut applied, j);
        if idx.entry(j).routine == TAP {
            repl_index::insert(&mut out, j);
        }
    }
    out
}

/// The other optional swap faces of entry `e`'s source: one replacement
/// applies once to the event, so taking a face uses them up (CR 614.5).
fn sibling_faces(idx: &ReplIndex<'_>, e: &ReplEntry) -> Bits {
    let mut faces = EMPTY;
    // Engine point (CR 614.5, wrong): the other faces stay open to be taken.
    if gx_state::mutant::on("token-may-faces-not-used") {
        return faces;
    }
    let mut live = idx.live();
    while let Some(j) = repl_index::first(&live) {
        repl_index::remove(&mut live, j);
        let o = idx.entry(j);
        if o.source == e.source
            && o.flags() & flags::OPTIONAL != 0
            && routine::is_token_rider(o.routine)
            && routine::arg(o.routine) & routine::TOKEN_MASK == routine::TOKEN_SWAP
        {
            repl_index::insert(&mut faces, j);
        }
    }
    faces
}

/// A swap rider: row `at` becomes the rider's `token`, its count, slot and
/// flags kept but a size or copy patch, which was the old token's. An
/// optional swap is one choice for the event: every creation row the entry
/// meets becomes the token, not only the one it was asked at, and the
/// replacement's other faces are used up with it (CR 614.1a, 614.5, 616.1).
fn swap<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch, e, token, seat): (&dyn Program, &View<'_>, &ReplEntry, u16, u8),
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    at: usize,
) -> Result<(), ReplError> {
    let may = e.flags() & flags::OPTIONAL != 0;
    // Engine point (CR 614.1a, wrong): the swap changes only the row asked.
    let only = may && gx_state::mutant::on("token-may-swaps-one-row");
    let faces = if may { sibling_faces(idx, e) } else { EMPTY };
    for i in 0..rows.n {
        let Some(row) = rows.ev.get(i).copied() else {
            break;
        };
        let met = may && is_create(&row) && affected_ok(g, prog, ch, e, (&row, rows.rows()));
        if i != at && (!met || only) {
            continue;
        }
        let swapped = row
            .with_a((row.a & 0xFFFF) | u32::from(token) << 16)
            .with_b(u32::from(token) | u32::from(seat) << 24)
            .with_flags(row.flags() & !CREATE_PATCH);
        if let Some(r) = rows.ev.get_mut(i) {
            *r = swapped;
        }
        if let Some(a) = rows.applied.get_mut(i) {
            a.iter_mut().zip(faces.iter()).for_each(|(w, f)| *w |= *f);
        }
    }
    Ok(())
}

fn is_create(r: &Event) -> bool {
    r.event_kind() == Some(K::ZoneMove) && r.cause == Cause::Create as u8
}

/// Whether entry `e` meets creation row `ev` of the batch `staged`: an "plus an
/// additional token" rider is one change to the creation event, so only the
/// first creation row the entry meets (`meets`) takes it, not each token the
/// effect makes (CR 614.1a, 614.5, 111.1).
pub(super) fn once_for_event(
    e: &ReplEntry,
    ev: &Event,
    staged: &[Event],
    mut meets: impl FnMut(&Event) -> bool,
) -> bool {
    if e.routine >> 12 != u16::from(routine::REPEAT) {
        return true;
    }
    // An optional swap is asked once for the event too, at the first row it
    // meets (CR 614.1a, 616.1).
    let mode = routine::arg(e.routine) & routine::TOKEN_MASK;
    let once = mode == routine::TOKEN_PLUS
        || (mode == routine::TOKEN_SWAP
            && e.flags() & flags::OPTIONAL != 0
            && !gx_state::mutant::on("token-may-asked-for-each-row"));
    if !once || gx_state::mutant::on("token-plus-for-each-row") {
        return true;
    }
    staged
        .iter()
        .find(|r| is_create(r) && meets(r))
        .is_none_or(|first| first.a & 0xFFFF == ev.a & 0xFFFF)
}
