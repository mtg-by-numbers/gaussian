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
    BIT_COUNT, EVERY_SEAT, KEPT_FROM, LANDS_PLAYED, MASKS, THIS_COMBAT, WATCH_FROM, edge,
    found_after_leaving, own_entry,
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
    if bits {
        return None;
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
    // What is kept of an earlier turn is found as the tally it was kept from is.
    let kept = (id.checked_sub(KEPT_FROM)).and_then(|k| prog.history_kept().get(usize::from(k)));
    let id = kept.map_or(id, |row| row.of);
    let Some(k) = id.checked_sub(WATCH_FROM) else {
        return forgets_fixed(g, s, id);
    };
    let w = prog.history_watches().get(usize::from(k));
    passes_over(g, s, w.is_some_and(|w| edge::of_the_player(w.edge)))
}

/// [`forgets`] of the fixed tally `id`.
pub(crate) fn forgets_fixed<G: EmitStore + ?Sized>(g: &mut G, s: u8, id: u16) -> bool {
    passes_over(g, s, found_after_leaving(id))
}

/// Whether seat `s` left and what is asked of it is not `found` any more. Engine point: it never is.
fn passes_over<G: EmitStore + ?Sized>(g: &mut G, s: u8, found: bool) -> bool {
    super::each::left(g, s) && (!found || gx_state::mutant::on("watch-forgets-a-player-who-left"))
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
