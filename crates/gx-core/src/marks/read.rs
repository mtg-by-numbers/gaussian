//! `gx-core::marks` readers: the queries over the links pool's rows that the
//! registry's ids name (moved from `marks.rs` unchanged, to keep that file
//! under the line cap; the ids stay in `marks.rs`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#linked-ability-record).

use gx_state::facts::{self, ARRIVED, arrived};
use gx_state::store::ObjRef;

use super::link;

/// The seat mask `source` dealt combat damage to this turn (CR 510.2, 120.3a;
/// D-M1S-1), read from its [`link::DAMAGE_SEAT`] run. Zero when it dealt none
/// or has no such row — every game before the record existed, and any game
/// whose turn has swept it. One pass over the pool's used rows, no allocation;
/// a game with no live link row pays a bitmap word test only.
#[inline]
pub fn damage_seats<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    for i in used_rows(r.links_free, r.links.len()) {
        if let Some(rec) = r.links.get(i)
            && rec.owner == source
            && rec.link == link::DAMAGE_SEAT
        {
            return rec.value;
        }
    }
    0
}

/// [`damage_seats`] for a reader: what the filter `f` asks of `source`, 0 with the store untouched
/// when no atom of it asks ([`Filter::reads_combat_seats`](gx_prog::filter::Filter::reads_combat_seats)),
/// as the row is then not written for it.
#[inline]
pub(crate) fn combat_seats<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &gx_prog::filter::Filter,
    source: u32,
) -> u16 {
    if f.reads_combat_seats() {
        damage_seats(g, source)
    } else {
        0
    }
}

/// Whether the card `o` in a graveyard was discarded this turn (CR 702.187b, 701.9a): the code of
/// its arrival (`gx_state::facts::ARRIVED`), gone with the turn or once it leaves the graveyard. A
/// hand holds only its owner's cards (CR 400.3), so who discarded it is its owner.
pub fn discarded<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, o: u32) -> bool {
    let r = g.regions();
    let o = ObjRef::from_u32(o);
    let si = usize::from(o.slot);
    (r.slots.get(si)).is_some_and(|s| s.incarnation == o.incarnation)
        && (r.facts.get(si)).is_some_and(|&w| facts::get(w, ARRIVED) as u8 == arrived::DISCARDED)
}

/// Whether `seat` was declared as a player against by an attacker of the step
/// whose turn plan `step_no` is `step` (any step for `None`; CR 508.1, 508.6), from the rows of
/// [`link::ATTACKED_SEATS`]: matched by id and value, never by owner, so an
/// attacker that has left the battlefield still counts. One bitmap test when
/// the pool holds no row.
pub fn attacked_in_step<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    step: Option<u8>,
) -> bool {
    let r = g.regions();
    if seat > 7 || crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| {
            rec.link == link::ATTACKED_SEATS
                && step.is_none_or(|t| rec.value >> 8 == u16::from(t))
                && rec.value & (1 << seat) != 0
        })
}

/// The seats `source` was declared as an attacker against as players this turn (CR 508.1b, 508.6), a bit each, from
/// its [`link::ATTACKED_PLAYERS`] row.
pub fn attacked_players<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32) -> u16 {
    link_value(g, source, link::ATTACKED_PLAYERS)
}

/// The link id holding the modes a modal trigger with mode memory `hist`
/// (`gx_prog::spell::mode_history`) has chosen for its source, `None` for a
/// trigger with no memory (CR 700.2b, 603.3c).
pub const fn modes_link(hist: u8) -> Option<u16> {
    use gx_prog::spell::mode_history as h;
    match hist {
        h::THIS_TURN => Some(link::MODES_TURN),
        h::THIS_GAME => Some(link::MODES_GAME),
        _ => None,
    }
}

/// Whether the action "you may do it, but only once each turn" of the ability
/// at index `idx` of the face of `source` was taken this turn by `seat`
/// (CR 603.2h, 109.5): a live row of `once_taken_id(idx, seat)` holding the tag
/// of `source`. The owner is not asked (it was the ability on the stack, long
/// gone), so a source that left and came back is another object with no row
/// (CR 400.7), and a new controller in the same turn has its own row. One
/// bitmap test when the pool holds no row at all, else one pass over the used
/// rows.
pub fn once_taken<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    source: u32,
    idx: u8,
    seat: u8,
) -> bool {
    if idx >= link::ONCE_TAKEN_N || seat >= link::ONCE_TAKEN_SEATS {
        return false;
    }
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    let (id, want) = (
        link::once_taken_id(idx, seat),
        crate::trigger::link::tag(source),
    );
    // Wrong on purpose under mutants: copies share one limit, or a new
    // controller inherits the prior controller's mark.
    let any_copy = gx_state::mutant::on("do-once-shared-by-copies");
    let any_seat = gx_state::mutant::on("do-once-ignores-controller");
    let lo = link::once_taken_id(idx, 0);
    let hi = lo + u16::from(link::ONCE_TAKEN_SEATS) - 1;
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| {
            let link_ok = if any_seat {
                rec.link >= lo && rec.link <= hi
            } else {
                rec.link == id
            };
            link_ok && (any_copy || rec.value == want)
        })
}

/// The value of `source`'s live link row `id`, zero when it has none (one
/// pass over the pool's used rows; one bitmap test when the pool is empty).
pub fn link_value<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32, id: u16) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|rec| rec.owner == source && rec.link == id)
        .map_or(0, |rec| rec.value)
}

/// The value of the row `id` of `obj` ([`link::LINK_ORIGIN`] or [`link::RESOLVED_ORIGIN`]) with bit 16
/// set, or 0 for none: a tag may be 0.
pub(crate) fn origin<B: ?Sized>(
    r: &gx_state::event::emit::Regions<'_, B>,
    obj: u32,
    id: u16,
) -> u32 {
    gx_view::ce::linked::origin_row((r.links, r.links_free), obj, id)
}

/// Whether any live link row carries `id` (one bitmap test when the pool holds
/// no row at all, else one pass over the used rows).
pub fn any_mark<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, id: u16) -> bool {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    used_rows(r.links_free, r.links.len()).any(|i| r.links.get(i).is_some_and(|rec| rec.link == id))
}

/// The rows of a pool free mask that are in use, lowest first (05, 01: a pool
/// finder walks the used rows, never every row). `rows` is the pool's row
/// count; a mask that stops short of it leaves the rest unused.
#[inline]
pub fn used_rows(free: &[u32], rows: usize) -> impl Iterator<Item = usize> + '_ {
    let words = rows.div_ceil(32).min(free.len());
    let mut rest = free.get(..words).unwrap_or(&[]);
    // `live` is the used rows left of the word that starts at row `at - 32`.
    let (mut live, mut at) = (0u32, 0usize);
    core::iter::from_fn(move || {
        while live == 0 {
            let (&w, tail) = rest.split_first()?;
            (live, rest) = (!w, tail);
            at += 32;
        }
        let i = at - 32 + live.trailing_zeros() as usize;
        live &= live - 1;
        // The last word may name rows past the pool's count.
        (i < rows).then_some(i)
    })
}
