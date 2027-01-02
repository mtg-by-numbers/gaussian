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
use gx_view::ce::part::{Program, copy_val};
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
/// `REPEAT` [`routine::TOKEN_UNDER_YOU`]: changes the creator/controller of an opponent's
/// created token to the replacement's controller instead (CR 614.1a, 111.2, 616.1b).
pub(super) fn under_you<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    // Engine point (CR 614.1a, 111.2, wrong): created token controller change is ignored.
    if gx_state::mutant::on("token-under-you-ignored") {
        return Ok(0);
    }
    let Some(ctl) = super::filters::doer_of(g, ch, e) else {
        return Ok(0);
    };
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    if ev.event_kind() != Some(K::ZoneMove) || ev.cause != Cause::Create as u8 {
        return Ok(0);
    }
    let patched = ev.flags() & CREATE_PATCH != 0;
    let ev = ev.with_seat(ctl);
    let ev = if patched {
        ev
    } else {
        ev.with_b((ev.b & 0x00FF_FFFF) | (u32::from(ctl) << 24))
    };
    if let Some(r) = rows.ev.get_mut(at) {
        *r = ev;
    }
    Ok(result::MODIFIED)
}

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
        if create {
            enters_too(g, rows, at, &copy)?;
        }
        rows.insert_child(at, copy)?;
    }
    Ok(result::INSTEAD)
}

/// One more of the tokens of creation row `at`, made by `copy`, enters attached and with the counters as that
/// token does, or with its own question of what it enchants: the effect makes twice that many of those tokens (CR 614.1a, 303.4f, 301.5e, 122.6). The
/// counters behind the creation are the effect's: what else changes how a token enters comes when no effect
/// on the creation is left (CR 616.1g), but in a batch staged with every entry ([`Rows::ALL`],
/// or a token an older engine staged so).
fn enters_too<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    copy: &Event,
) -> Result<(), ReplError> {
    // The effect stages both behind the creation, so a batch of one row has none.
    if rows.n <= at + 1 {
        return Ok(());
    }
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let made =
        |g: &mut G, r: &Event| crate::act::entering::made_ref_of(g, r, usize::from(r.a as u16));
    let me = made(g, &ev);
    let whole = rows.entered == Rows::ALL || crate::act::entering::late::with_batch(rows, &ev);
    let (it, own) = (made(g, copy), !whole);
    let same = |r: &Event| match r.event_kind() {
        _ if r.a != me => false,
        // A host still to be chosen is a question of its own for each Aura (CR 303.4f).
        Some(K::Attach) if crate::act::entering::aura::host_pending(r) => {
            !gx_state::mutant::on("doubled-aura-token-asks-no-host")
        }
        Some(K::Attach) => !gx_state::mutant::on("doubled-token-not-attached"),
        Some(K::AddCounters) => own && !gx_state::mutant::on("doubled-token-without-counters"),
        _ => false,
    };
    // From the last row, so a row that goes in before it moves none that is still to be looked at.
    let mut i = rows.n;
    let mut left = rows.n - at - 1;
    while left > 0 {
        i -= 1;
        left -= 1;
        let Some(row) = rows.rows().get(i).copied().filter(same) else {
            continue;
        };
        rows.insert_child(at, row.with_a(it))?;
        i += 1;
    }
    Ok(())
}

/// After a [`routine::REPEAT`] token rider (`TOKEN_PLUS` or `TOKEN_SWAP`)
/// applied to creation row `at` (CR 614.1a, 111.1): "plus an additional token"
/// stages one token of the rider's face for the replacement's controller as a
/// child of the row, in a slot of its own, part of the same modified event, so
/// it enters tapped when the row does (CR 614.6; the attack of the effect that
/// makes the row collects it with the others, 508.4); "plus that many" stages one for each
/// creation row the entry meets, a child of that row; "that many ... instead"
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
    if arg == routine::TOKEN_UNDER_YOU {
        return Ok(());
    }
    let (Some(src), Some(seat)) = (slot_of(g, e.source), controller_of(g, ch, e.source)) else {
        return Ok(());
    };
    // The copiable values the token has: a face of the program, or the host's.
    let made = if routine::copies_host(e.routine) {
        super::copy_host::value(g, prog, ch, rows, src)?
    } else {
        super::rider::token_of(g, prog, ch, (e, src), arg & routine::TOKEN_INDEX).into()
    };
    // A face-down host has no card, only the values of what lies face down (CR 708.2a).
    let token = copy_val::card(made);
    if made == 0 || crate::exec::each::left(g, seat) {
        return Ok(());
    }
    // Engine point (CR 614.1a, wrong): the rider's token is never made.
    if gx_state::mutant::on("token-rider-dropped") {
        return Ok(());
    }
    if arg & routine::TOKEN_MASK == routine::TOKEN_SWAP {
        return swap(g, (prog, ch, e, made, seat), (idx, rows), at);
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
    // Engine point (CR 614.6, wrong): the added token is never tapped.
    let untapped = gx_state::mutant::on("added-token-untapped");
    let mut from = at;
    for _ in 0..many {
        // One token for each the effect makes, each like its own: it stands right behind that row, so
        // it enters attacking whom that one attacks (CR 508.4, 614.1a) and is made in place of the
        // same event (614.6).
        // Engine point (CR 508.4, 614.1a, wrong): all of them are like the first.
        let next = if many > 1 && !gx_state::mutant::on("added-tokens-all-like-the-first") {
            let met = rows.rows();
            let meets = |&i: &usize| {
                let r = met.get(i);
                r.is_some_and(|r| is_create(r) && affected_ok(g, prog, ch, e, (r, met)))
            };
            (from..rows.n).find(meets).unwrap_or(at)
        } else {
            at
        };
        let of = *rows.ev.get(next).ok_or(ReplError::Staging)?;
        // The row is tapped only when the effect's own words say so: another effect's "enters tapped"
        // meets the row and the added token later, each by itself (CR 616.1g, 614.12).
        let tapped = if untapped {
            0
        } else {
            of.flags() & enter_face::CREATE_TAPPED
        };
        let slot = fresh_slot(g, rows, of)?.a & 0xFFFF;
        let make = Event::zone_move(
            of.batch,
            slot | u32::from(token) << 16,
            of.c(),
            Cause::Create,
        )
        .with_b(u32::from(token) | u32::from(seat) << 24)
        .with_flags(CREATE_EXTRA | tapped);
        rows.insert_child(next, super::rider::for_move_of(make, &of))?;
        // Past the row and the token just added to it.
        from = next + 2;
    }
    Ok(())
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

/// A swap rider: row `at` becomes a token with the values `made`, its count, slot and
/// flags kept but a size or copy patch, which was the old token's. An
/// optional swap is one choice for the event: every creation row the entry
/// meets becomes the token, not only the one it was asked at, and the
/// replacement's other faces are used up with it (CR 614.1a, 614.5, 616.1).
fn swap<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch, e, made, seat): (&dyn Program, &View<'_>, &ReplEntry, u32, u8),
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
        let flags = row.flags() & !CREATE_PATCH;
        let swapped = row.with_a((row.a & 0xFFFF) | (made & 0xFFFF) << 16);
        // As `exec::faces` lays a creation out: a patch stands in the owner's place.
        let swapped = if copy_val::patch(made) == 0 {
            (swapped.with_b(made | u32::from(seat) << 24)).with_flags(flags)
        } else {
            (swapped.with_b(made).with_seat(seat)).with_flags(flags | CREATE_PATCH)
        };
        if let Some(r) = rows.ev.get_mut(i) {
            *r = super::rider::for_move_of(swapped, &row);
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
