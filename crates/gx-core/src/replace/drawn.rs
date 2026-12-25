//! `gx-core::replace::drawn`: a draw that becomes a win, or more draws with a loss
//! of life (CR 104.2b, 121.6, 614.11; `gx_view::repl_index::drawn`), and what the
//! draws staged before a draw have done to a hand and a library.
//!
//! Draws that take the place of one draw are made one after another (CR 121.2), so
//! an effect that asks how many cards are in a hand or a library asks it anew for
//! each: [`counted`].

use super::{Event, K, Rows, owner_of, result, slot_of};
use gx_prog::spell::{Cond, cond};
use gx_state::event::EmitStore;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::zone_bit;
use gx_view::repl_index::drawn;

/// The rows a candidate for `ev` at `cursor` is asked with: every row of the batch,
/// and for a draw those before it alone, which are done first (CR 121.2).
#[inline(always)]
pub(super) fn staged<'r>(rows: &'r Rows<'_>, cursor: usize, ev: &Event) -> &'r [Event] {
    let all = rows.rows();
    if ev.kind == K::Draw as u8 {
        return all.get(..cursor).unwrap_or(all);
    }
    all
}

/// Applies argument `arg` of a `GAIN_INSTEAD` to the draw `ev` at row `at`.
pub(super) fn apply(rows: &mut Rows<'_>, at: usize, ev: &Event, arg: u16) -> Option<u8> {
    if arg == drawn::WIN {
        // CR 104.2b: the winner mask is that player alone.
        let won = 1u32.checked_shl(ev.seat().into())?;
        *rows.ev.get_mut(at)? = Event::new(K::GameOver, ev.batch).with_b(won);
        // Engine point (CR 101.2, 121.2): wrong, a win that may still be forbidden
        // ends the draws after it.
        if gx_state::mutant::on("forbidden-win-ends-the-draws") {
            ends(rows, at);
        }
        return Some(result::INSTEAD);
    }
    let (cards, life) = drawn::and_lose(arg)?;
    let lose = Event::lose_life(ev.batch, ev.seat(), u32::from(life), 0);
    rows.insert_child(at, lose).ok()?;
    for _ in 1..cards {
        rows.insert_child(at, *ev).ok()?;
    }
    Some(result::INSTEAD)
}

/// Final row `at` ends the game: the rows after it, which would be done one after
/// another (CR 121.2), never happen (CR 104.1), whoever they are about. A win that an
/// effect forbids is gone before it is final, and the rows after it go on (CR 101.2).
#[cold]
#[inline(never)]
pub(super) fn ends(rows: &mut Rows<'_>, at: usize) {
    rows.n = rows.n.min(at + 1);
}

/// `c`, asked for a draw with the rows `before` it staged and not done yet: a count
/// of the cards in `you`'s hand or library is compared as those rows leave it (CR
/// 121.2, 614.11a). Any other condition is unchanged.
#[cold]
#[inline(never)]
pub(super) fn counted<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    you: u8,
    before: &[Event],
) -> Cond {
    let of = if c.kind != cond::COUNT {
        return *c;
    } else if c.filter.only_zone(zone_bit::HAND) {
        ZoneKind::Hand
    } else if c.filter.only_zone(zone_bit::LIBRARY) {
        ZoneKind::Library
    } else {
        return *c;
    };
    // Engine point (CR 614.11a): every draw is asked as the first one.
    if gx_state::mutant::on("later-draw-asked-as-first") {
        return *c;
    }
    let n = g.regions().n;
    let (mut left, mut hand) = (library(g, you), 0i16);
    let all = left;
    for r in before {
        match r.event_kind() {
            Some(K::Draw) if r.seat() == you && left > 0 => {
                left -= 1;
                hand += 1;
            }
            Some(K::ZoneMove) if owner_of(g, r.a) == Some(you) => {
                let from = slot_of(g, r.a)
                    .and_then(|si| g.regions().slots.get(si).map(|s| zone::kind(s.zone, n)));
                let to = zone::kind(zone::unpack_dest(r.c()).0, n);
                left += i16::from(to == ZoneKind::Library);
                left -= i16::from(from == Some(ZoneKind::Library));
                hand += i16::from(to == ZoneKind::Hand);
                hand -= i16::from(from == Some(ZoneKind::Hand));
            }
            _ => {}
        }
    }
    let more = if of == ZoneKind::Hand {
        hand
    } else {
        left - all
    };
    Cond {
        value: c.value.saturating_sub(more),
        ..*c
    }
}

/// The cards in `you`'s library.
fn library<G: EmitStore + ?Sized>(g: &mut G, you: u8) -> i16 {
    let r = g.regions();
    let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(you)));
    i16::try_from(lib.len()).unwrap_or(i16::MAX)
}
