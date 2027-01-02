//! `gx-core::replace::milled`: which damage a staged mill stands for (CR 614.6, 615.5, 701.17a, 800.4a).
//!
//! Design: 07-replacement.md. When damage is prevented and each opponent mills that many cards instead
//! (`super::then_from`), or a player mills for the damage to that player (`super::then`), the mills of all the
//! damage wait together for the questions of the batch. A player who leaves meanwhile is dealt no damage, so nobody
//! mills for it. Until the batch is written, each such row therefore says in `b` whose damage it is for
//! ([`settle`]); [`super::rider::unlink`] takes it off.
//!
//! And how many cards a mill is of when an effect changes that ([`more`]; CR 614.1a).

use super::{Event, K, ReplEntry, ReplError, Rows, result, routine};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, ZoneKind};
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::qual;

/// The mark of a row that has a note, in the bits of `b` that a move into a graveyard has no use for. Below it: the
/// seat whose damage the row is for, a seat whose damage found the library too short, and how many cards it lacked.
/// A row without the mark, of another mill or from a save of an older engine, is for nobody in particular.
const MARK: u32 = 0xE000_0000;
const FOR: u32 = 24;
const SHORT: u32 = 20;
const LACK: u32 = 10;
const LACK_MOST: u32 = 0x3FF;
/// How many cards of the same mill wait for a further batch ([`cut`]).
const WAIT: u32 = 0x3FF;
/// In place of a seat: nobody.
const NOBODY: u32 = 0xF;

/// Whether `ev` is a staged mill with a note.
pub(super) fn noted(ev: &Event) -> bool {
    mills(ev) && ev.b & 0xF000_0000 == MARK
}

/// Whether `ev` mills a card (CR 701.17a).
pub(crate) fn mills(ev: &Event) -> bool {
    ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Mill as u8
}

/// The seat in the four bits of `ev`'s note at `at`.
fn seat(ev: &Event, at: u32) -> u32 {
    if noted(ev) { ev.b >> at & 0xF } else { NOBODY }
}

/// `ev` with seat `s` in the four bits of its note at `at`.
fn with_seat(ev: Event, at: u32, s: u32) -> Event {
    let b = if noted(&ev) {
        ev.b
    } else {
        MARK | NOBODY << FOR | NOBODY << SHORT
    };
    ev.with_b(b & !(0xF << at) | s << at)
}

/// How many cards the damage to the seat at [`SHORT`] still lacks.
const fn lack(ev: &Event) -> u32 {
    ev.b >> LACK & LACK_MOST
}

fn with_lack(ev: Event, n: u32) -> Event {
    ev.with_b(ev.b & !(LACK_MOST << LACK) | n.min(LACK_MOST) << LACK)
}

/// Rows `from..to` mill for damage to player `to_seat`, which wanted `lack` cards more than the library `lib` has.
pub(super) fn note<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (from, to): (usize, usize),
    (to_seat, lib, lack): (u8, u8, usize),
) {
    // Engine point (CR 614.6, 800.4a, wrong): the rows say nothing, as in a save of an older engine, and the cards
    // are milled though the player the damage was for has left.
    if gx_state::mutant::on("mill-for-damage-that-is-gone") {
        return;
    }
    let to_seat = u32::from(to_seat);
    for ev in rows.ev.get_mut(from..to).into_iter().flatten() {
        *ev = with_seat(*ev, FOR, to_seat);
    }
    if lack == 0 {
        return;
    }
    // A row whose note is of its own player's damage gives way when no other is free: that player took the
    // cards first, so no card of another's damage can go to it.
    for own in [false, true] {
        for ev in rows.ev.iter_mut().take(rows.n) {
            let s = seat(ev, SHORT);
            let free = if own {
                s == seat(ev, FOR)
            } else {
                [NOBODY, to_seat].contains(&s)
            };
            if free && depth(g, ev).is_some_and(|d| d.0 == lib) {
                let had = if s == to_seat { self::lack(ev) } else { 0 };
                *ev = with_lack(with_seat(*ev, SHORT, to_seat), had + lack as u32);
                return;
            }
        }
    }
}

/// The library the card of mill row `ev` is in, and how deep: 0 is the top.
fn depth<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<(u8, usize)> {
    if !mills(ev) {
        return None;
    }
    let slot = ObjRef::from_u32(ev.a).slot;
    let r = g.regions();
    let z = r.slots.get(usize::from(slot))?.zone;
    if zone::kind(z, r.n) != ZoneKind::Library {
        return None;
    }
    let mut lib = zone::cards(r.order, r.zones, r.index, r.slots, (z, r.n));
    Some((z, lib.position(|s| s == slot)?))
}

/// Whether row `ev` mills for damage to a player who is not among the seats `live`.
pub(super) fn void(ev: &Event, live: u8) -> bool {
    let s = seat(ev, FOR);
    s != NOBODY && u32::from(live) >> s & 1 == 0
}

/// Players have left, `live` are the seats still in the game. What the rest mill are the top cards of each library
/// (CR 701.17a), so of its rows those of the deepest cards become the [`void`] ones, which go. A library
/// that was too short for all the damage has cards for the damage that found none.
pub(crate) fn settle<G: EmitStore + ?Sized>(g: &mut G, rows: &mut Rows<'_>, live: u8) {
    if rows.result & result::PREVENTED != 0 && rows.rows().iter().any(|r| void(r, live)) {
        settle_marked(g, rows, live);
    }
}

#[cold]
#[inline(never)]
fn settle_marked<G: EmitStore + ?Sized>(g: &mut G, rows: &mut Rows<'_>, live: u8) {
    for i in 0..rows.n {
        while let Some((short, at)) = waits(g, rows, i, live) {
            if let Some(r) = rows.ev.get_mut(i) {
                *r = with_lack(*r, lack(r) - 1);
            }
            if let Some(r) = rows.ev.get_mut(at) {
                *r = with_seat(*r, FOR, short);
            }
        }
    }
    // Engine point (CR 701.17a, wrong): the cards between those of the others are left out.
    if gx_state::mutant::on("mills-leave-a-gap") {
        return;
    }
    for z in 0..g.regions().n {
        let lib = zone::library(z);
        while let (Some((top, a)), Some((low, b))) = (
            edge(g, rows, lib, |r| void(r, live), false),
            edge(g, rows, lib, |r| !void(r, live), true),
        ) {
            if a >= b {
                break;
            }
            let [x, y] = [top, low].map(|k| rows.ev.get(k).map_or(0, |r| r.b));
            for (k, b) in [(top, y), (low, x)] {
                if let Some(r) = rows.ev.get_mut(k) {
                    *r = r.with_b(b);
                }
            }
        }
    }
}

/// The player whose damage still lacks a card by the note of row `i`, and the row of a card nobody mills now.
fn waits<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    i: usize,
    live: u8,
) -> Option<(u32, usize)> {
    let ev = rows.rows().get(i)?;
    let short = seat(ev, SHORT);
    if short == NOBODY || u32::from(live) >> short & 1 == 0 || lack(ev) == 0 {
        return None;
    }
    let (lib, _) = depth(g, ev)?;
    Some((short, edge(g, rows, lib, |r| void(r, live), false)?.0))
}

/// The mill row of library `lib` with the card nearest to the top, or the `deepest`, among those `which` takes, and
/// how deep that card is.
fn edge<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    lib: u8,
    which: impl Fn(&Event) -> bool,
    deepest: bool,
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (i, ev) in rows.rows().iter().enumerate().filter(|(_, r)| which(r)) {
        let Some((_, d)) = depth(g, ev).filter(|d| d.0 == lib) else {
            continue;
        };
        if best.is_none_or(|(_, b)| (d > b) == deepest) {
            best = Some((i, d));
        }
    }
    best
}

/// Whether entry `e` changes an event of several rows, a mill or a creation ([`super::tokens::once_for_event`]), at
/// its row `ev` of `staged`: once for the event (CR 614.5).
#[inline(always)]
pub(super) fn once_for_event<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (e, ev): (&ReplEntry, &Event),
    staged: &[Event],
) -> bool {
    (e.qualifier != qual::MILLED || first_met(g, prog, ch, (e, ev), staged))
        && super::tokens::once_for_event(e, ev, staged, |r| {
            super::affected_ok(g, prog, ch, e, (r, staged))
        })
}

/// Whether `ev` is the row of `staged` that takes the change of entry `e` to a mill: a player's mill is one event of
/// as many rows as cards (CR 701.17a), and the first of them that meets the affected filter of `e` takes it.
#[cold]
#[inline(never)]
fn first_met<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (e, ev): (&ReplEntry, &Event),
    staged: &[Event],
) -> bool {
    let of = super::owner_of(g, ev.a);
    let first = staged.iter().find(|r| {
        mills(r)
            && !(mills(ev) && super::owner_of(g, r.a) != of)
            && super::affected_ok(g, prog, ch, e, (r, staged))
    });
    first.is_none_or(|first| first.a == ev.a)
}

/// A batch ends inside the library `lib`: the mills of its cards in `rows` say how many more, in the set register at
/// frame byte `reg`, go in a further batch (`gx-core::exec::sets`).
#[cold]
#[inline(never)]
pub(crate) fn cut<G: EmitStore + ?Sized>(g: &mut G, rows: &mut [Event], lib: u8, reg: usize) {
    let r = g.regions();
    let of = |ev: &Event| {
        let s = r.slots.get(usize::from(ObjRef::from_u32(ev.a).slot));
        mills(ev) && ev.b == 0 && s.is_some_and(|s| s.zone == lib)
    };
    let here = rows.iter().filter(|e| of(e)).count();
    // Engine point (CR 614.5, wrong): no mill says that it goes on.
    if here == 0 || gx_state::mutant::on("large-mill-raised-before-its-end") {
        return;
    }
    let bit = |s: &u16| {
        let byte = r.frames.get(reg + usize::from(*s) / 8);
        byte.is_some_and(|b| b >> (s % 8) & 1 != 0)
    };
    let all = zone::cards(r.order, r.zones, r.index, r.slots, (lib, r.n));
    let wait = all.filter(bit).count().saturating_sub(here) as u32;
    for ev in rows.iter_mut().filter(|e| of(e)) {
        *ev = ev.with_b(MARK | NOBODY << FOR | NOBODY << SHORT | wait.min(WAIT));
    }
}

/// The mill that begins at row `at` is of another number of cards, as routine `id` says (CR 614.1a, 701.17a):
/// the next cards of that library go too, as many as there are (CR 701.17b). What applied to the mill
/// applied to all its cards (CR 614.5). Cards of it that wait for a further batch are not among the next ones, and a
/// number is added to the last batch alone.
#[cold]
#[inline(never)]
pub(super) fn more<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    id: u16,
) -> Result<u8, ReplError> {
    let first = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let seat = super::owner_of(g, first.a).ok_or(ReplError::Staging)?;
    let done = rows.applied_of(at);
    let (mut last, mut n) = (at, 0u32);
    for i in at..rows.n {
        let Some(ev) = rows.ev.get(i).copied() else {
            break;
        };
        if mills(&ev) && super::owner_of(g, ev.a) == Some(seat) {
            (last, n) = (i, n + 1);
            let mut all = rows.applied_of(i);
            all.iter_mut().zip(&done).for_each(|(a, d)| *a |= *d);
            rows.set_applied(i, all)?;
        }
    }
    // The library's lack was noted for the cards the effect found (`note`), and is the same.
    let next = if noted(&first) {
        with_lack(with_seat(first, SHORT, NOBODY), 0)
    } else {
        first
    };
    let arg = u32::from(routine::arg(id));
    let wait = if noted(&first) { first.b & WAIT } else { 0 };
    // Engine point (CR 614.1a, wrong): one card more, whatever the effect says.
    let by = match routine::form(id) {
        _ if gx_state::mutant::on("milled-one-more") => 1,
        routine::MULTIPLY => n.saturating_mul(arg.saturating_sub(1)),
        _ if wait != 0 => 0,
        _ => arg,
    };
    for _ in 0..by {
        let Some(obj) = super::zone_redirect::next_mill_card(g, rows, (seat, wait)) else {
            break;
        };
        rows.insert_child(last, next.with_a(obj))?;
        last += 1;
    }
    Ok(result::MODIFIED)
}
