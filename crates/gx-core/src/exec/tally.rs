//! The this-turn tally reads (CR 500.4): `GET_TALLY`'s and the trigger row
//! [`gx_prog::spell::cond::TURN_HISTORY`]'s, one reader for both, so a
//! condition tests the same number when its event occurs and again as the
//! ability resolves (CR 603.4).
//!
//! An id is a seat's `history` row index; with
//! [`gx_prog::spell::tally::EVERY_SEAT`] the row is summed over every seat of
//! the game, a seat that left included ("a creature died this turn" counts a
//! creature whatever its owner did since, CR 700.4, 800.4a).

use gx_prog::spell::tally::{
    BIT_COUNT, EVERY_SEAT, LANDS_PLAYED, MASKS, THIS_COMBAT, WATCH_FROM, damage_sum_parts, edge,
    found_after_leaving, found_of_one_who_left, own_entry, sum_of,
};
use gx_state::event::{EmitStore, tally};

/// Tally `id` for seat `s` (or every seat's sum, saturating), `None` for an
/// id the row does not hold or a seat out of range.
pub(crate) fn read<G: EmitStore + ?Sized>(g: &mut G, s: usize, id: u16) -> Option<u32> {
    let every = id & EVERY_SEAT != 0;
    let bits = id & BIT_COUNT != 0;
    // CR 702.121a: the seats the seat to move attacked in this step's declaration,
    // whose rows outlive an attacker that has gone.
    if id & THIS_COMBAT != 0 {
        let step = g.regions().turn_plan.step_no;
        let hit =
            |g: &mut G, o: usize| o != s && crate::marks::attacked_in_step(g, o as u8, Some(step));
        return Some((0..super::seats(g)).filter(|&o| hit(g, o)).count() as u32);
    }
    let i = usize::from(id & !(EVERY_SEAT | BIT_COUNT));
    // CR 305.1: lands played is the seat record's own count, not a history row.
    if i == usize::from(LANDS_PLAYED) {
        return land_plays(g, s, every, bits);
    }
    if i >= tally::COUNT {
        return None;
    }
    // A mask of seats (`OPPONENTS_ATTACKED`) is read for its bits and only
    // for them: as a plain tally it is no number, and no sum of masks is one.
    if (MASKS >> i) & 1 != 0 {
        return (bits && !every)
            .then(|| g.regions().history.get(s)?.get(i).copied())
            .flatten()
            .map(|v| v.count_ones());
    }
    // What a watch keeps a bit each of (`edge::CAST_TYPES`) is one player's: no sum of masks is one.
    if bits {
        let watch = !every && id & 0xFF >= WATCH_FROM;
        let row = watch.then(|| g.regions().history.get(s)?.get(i).copied());
        return row.flatten().map(|v| v.count_ones());
    }
    let n = super::seats(g);
    let rows = &g.regions().history;
    // Engine point: the every-seat sum read as the named seat's row alone
    // ("a creature died" counted for one owner only).
    if !every || gx_state::mutant::on("turn-history-one-seat") {
        return rows
            .get(s)
            .and_then(|row| row.get(i))
            .map(|&v| u32::from(v));
    }
    Some(
        rows.iter()
            .take(n)
            .filter_map(|row| row.get(i))
            .fold(0u32, |a, &v| a.saturating_add(u32::from(v))),
    )
}

/// [`read`] for the object `source` that asks: a watch that counts "another" permanent's entry
/// (`edge::ANOTHER_ENTERED`) leaves out the source's own, which its `marks::link::OWN_ENTRY` row
/// tells (CR 400.7: a source that left and came back is a new object, with a row of its own).
pub(crate) fn read_for<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (s, id): (usize, u16),
    source: u32,
) -> Option<u32> {
    if let Some(k) = sum_of(prog.history_watches(), id) {
        let w = usize::from((id & 0xFF).saturating_sub(WATCH_FROM));
        let to = |w: &gx_prog::spell::tally::Watch| w.edge == edge::DEALT_TO;
        return Some(if prog.history_watches().get(w).is_some_and(to) {
            // Of a condition's row, which names no object, by the sources of every seat.
            let of = if id & EVERY_SEAT != 0 {
                source
            } else {
                s as u32
            };
            dealt_to(g, of, k, source)
        } else {
            dealt_by(g, s as u32, k, id & BIT_COUNT != 0)
        });
    }
    let n = read(g, s, id)?;
    let k = usize::from((id & 0xFF).saturating_sub(WATCH_FROM));
    let another = |w: &gx_prog::spell::tally::Watch| w.edge == edge::ANOTHER_ENTERED;
    if id & 0xFF < WATCH_FROM || !prog.history_watches().get(k).is_some_and(another) {
        return Some(n);
    }
    let mark = crate::marks::link_value(g, source, crate::marks::link::OWN_ENTRY);
    let own = own_entry(prog.history_watches(), id, s as u8, mark);
    Some(n.saturating_sub(u32::from(own)))
}

/// The damage of the turn that sum `k` keeps (`edge::DEALT_TO`; CR 120.3, 608.2h): of the permanent
/// `of`, there still or gone, from every player's sources; or, `of` being a seat, of `source` from
/// that player's.
#[cold]
#[inline(never)]
fn dealt_to<G: EmitStore + ?Sized>(g: &mut G, of: u32, k: usize, source: u32) -> u32 {
    let seat = (of < super::SEAT_LIMIT).then_some(of);
    let to = if seat.is_some() { source } else { of };
    // Engine point (CR 109.4): every player's sources, where one's are asked.
    let seat = seat.filter(|_| !gx_state::mutant::on("damage-sum-of-every-controller"));
    let link = crate::marks::link::DAMAGE_SUM + k as u16;
    let r = g.regions();
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|l| l.owner == to && l.link == link)
        .map(|l| damage_sum_parts(l.value))
        .filter(|&(s, _)| seat.is_none_or(|x| x == u32::from(s)))
        .fold(0, |n, (_, points)| n.saturating_add(u32::from(points)))
}

/// What sum `k`, kept on the sources of damage (`edge::DEALT_BY`; CR 120.4, 608.2h), says of the ones
/// the player `seat` controlled as they dealt it: with `number` how many there are, a source that
/// came back being another one (CR 400.7), else the most points one of them dealt.
#[cold]
#[inline(never)]
fn dealt_by<G: EmitStore + ?Sized>(g: &mut G, seat: u32, k: usize, number: bool) -> u32 {
    // Engine points: every player's sources (CR 109.5), and all their points as one source's.
    let every = gx_state::mutant::on("source-sum-of-every-controller");
    let total = gx_state::mutant::on("source-sum-is-the-total");
    let link = crate::marks::link::DAMAGE_SUM + k as u16;
    let r = g.regions();
    let points = crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|l| l.link == link)
        .map(|l| damage_sum_parts(l.value))
        .filter(|&(s, _)| every || seat == u32::from(s))
        .map(|(_, points)| u32::from(points));
    match (number, total) {
        (true, _) => points.count() as u32,
        (false, true) => points.sum(),
        (false, false) => points.max().unwrap_or(0),
    }
}

/// [`read_for`] the permanent in `slot`, whose own ability asks.
pub(crate) fn read_own<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    of: (usize, u16),
    slot: u16,
) -> Option<u32> {
    let incarnation = g.regions().slots.get(usize::from(slot))?.incarnation;
    let source = gx_state::store::ObjRef { slot, incarnation };
    read_for(g, prog, of, source.to_u32())
}

/// Whether "an opponent did it this turn", the tally `id`, passes over seat `s` that left the game.
/// This turn's history of a player is still found after they leave (CR 800.4i): what they did, the
/// life they lost and the damage they were dealt. Such a tally or watch asks every opponent there
/// was, as what its ability reads on resolution does
/// ([`gx_prog::filter::seats::EVERY_OPPONENT`]). The other counts ask the opponents still in the game.
pub(crate) fn forgets<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    s: u8,
    id: u16,
) -> bool {
    let found = found_of_one_who_left(id, prog.history_watches(), prog.history_kept());
    passes_over(g, s, found)
}

/// [`forgets`] of the fixed tally `id`.
pub(crate) fn forgets_fixed<G: EmitStore + ?Sized>(g: &mut G, s: u8, id: u16) -> bool {
    passes_over(g, s, found_after_leaving(id))
}

/// Whether seat `s` left and what is asked of it is not `found` any more. Engine point: it never is.
fn passes_over<G: EmitStore + ?Sized>(g: &mut G, s: u8, found: bool) -> bool {
    super::each::left(g, s) && (!found || super::each::forgets_who_left())
}

/// The lands seat `s` played this turn (CR 305.1, 500.4), or every seat's sum.
/// Engine point (`lands-played-every-seat`): the sum, where one seat's was asked.
fn land_plays<G: EmitStore + ?Sized>(g: &mut G, s: usize, every: bool, bits: bool) -> Option<u32> {
    if bits {
        return None;
    }
    let n = super::seats(g);
    let seats = &g.regions().seats;
    if every || gx_state::mutant::on("lands-played-every-seat") {
        return Some(
            seats
                .iter()
                .take(n)
                .fold(0u32, |a, x| a.saturating_add(u32::from(x.lands_played))),
        );
    }
    seats.get(s).map(|x| u32::from(x.lands_played))
}
