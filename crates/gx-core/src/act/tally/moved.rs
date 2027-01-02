//! `gx-core::act::tally::moved`: the watches of what moved a card or a permanent (CR 400.7):
//! `gx_prog::spell::tally::edge::DISCARDED`, `SACRIFICED`, `LEFT_BATTLEFIELD` and `DESTROYED_BY_OPPONENT`, an object put
//! from one zone into another (`edge::moved`), and `PUT_INTO_GRAVEYARD`, read once the batch is written ([`to_graveyard`]). One look at each
//! `ZoneMove` row of a batch. The caller asks first whether the program has any watch: one with none
//! never gets here.

use gx_state::event::{EmitStore, Event};
use gx_state::zone::{self, Cause, ZoneKind};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use super::{ActError, Pre, ReplError, edge, watch_hits};

/// The zone code of [`edge::moved`] for zone number `z` at `n` seats, `None` for a reserved zone.
fn code(z: u8, n: usize) -> Option<u8> {
    let k = zone::kind(z, n) as u8;
    (k < edge::ANY_ZONE).then_some(k)
}

const _: () = {
    use ZoneKind as Z;
    assert!(Z::Library as u8 == edge::LIBRARY && Z::Hand as u8 == edge::HAND);
    assert!(Z::Graveyard as u8 == edge::GRAVEYARD && Z::Battlefield as u8 == edge::BATTLEFIELD);
    assert!(Z::Stack as u8 == edge::STACK && Z::Exile as u8 == edge::EXILE);
    assert!(Z::Command as u8 == edge::COMMAND && edge::COMMAND < edge::ANY_ZONE);
    assert!(
        edge::EXTRA_TURN_BEGAN < edge::left_to(0) && edge::left_to(edge::ANY_ZONE) < edge::MOVED
    );
};

/// Counts batch row `i`, the move `ev` of slot `si` between two zones, in the watches of its edge:
/// now, or for a card that a graveyard gets once the batch is written. `leaves` is whether a
/// permanent's leaving is seen ([`super::leaves`]).
pub(super) fn watch<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (i, ev, si, from, to, leaves): (usize, &Event, usize, u8, u8, bool),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    debug_assert!(
        !pcx.prog.history_watches().is_empty(),
        "the caller asks for watches first"
    );
    scan(g, d, pcx, (ev, si, (from, to), leaves), pulled, pre)?;
    if ev.cause == Cause::Play as u8 {
        land_played(g, d, pcx, (ev, si, from), pulled, pre)?;
    }
    if to_graveyard(g, pcx.prog, (si, from, to)) {
        pre.read_after(i);
    }
    Ok(())
}

/// Counts the object in slot `si`, that `ev` moves, in each watch of the move's edge it passes,
/// as it is before the batch (CR 608.2h).
fn scan<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (ev, si, (from, to), leaves): (&Event, usize, (u8, u8), bool),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let (watches, seats) = (pcx.prog.history_watches(), g.regions().n);
    let by_cause = match Cause::from_u8(ev.cause) {
        Some(Cause::Discard) => Some(edge::DISCARDED),
        Some(Cause::Sacrifice) => Some(edge::SACRIFICED),
        Some(Cause::Destroy) => Some(edge::DESTROYED_BY_OPPONENT),
        _ => None,
    };
    let [exact, into] = between(g, si, (from, to), leaves);
    let cycled = ev.flags() & gx_state::event::emit::CYCLED != 0
        && matches!(by_cause, Some(edge::DISCARDED));
    // CR 603.6c, 702.29a: a sacrificed permanent left the battlefield as well, and a cycled card was discarded.
    let crossed = [
        by_cause,
        cycled.then_some(edge::CYCLED),
        leaves.then_some(edge::LEFT_BATTLEFIELD),
        code(to, seats).filter(|_| leaves).map(edge::left_to),
        exact,
        into,
    ];
    if !watches.iter().any(|w| crossed.contains(&Some(w.edge)))
        || gx_state::mutant::on("move-watch-counts-nothing")
    {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let active = g.regions().turn_plan.active;
    let Some(e) = chars::get(&d.view(), si) else {
        return Ok(());
    };
    let not = by_cause.filter(|&what| !by_opponent(g, &d.view(), what, e.controller()));
    let Some(slot) = g.regions().slots.get(si) else {
        return Ok(());
    };
    for what in (crossed.into_iter().flatten()).filter(|&what| Some(what) != not) {
        // CR 701.9a, 701.21a, 608.2h: a player discards a card of their own hand and sacrifices a
        // permanent they control; one that left was its last controller's.
        let by = if gx_state::mutant::on("move-watch-counts-for-the-active-player") {
            active
        } else if what == edge::DISCARDED
            || what == edge::CYCLED
            || what & edge::MOVED != 0 && !gx_state::mutant::on("moved-watch-reads-controller")
            || what == edge::SACRIFICED && gx_state::mutant::on("sacrifice-watch-reads-owner")
        {
            slot.owner()
        } else {
            e.controller()
        };
        // Engine point: a permanent of any kind counts as it leaves.
        let any = what == edge::LEFT_BATTLEFIELD
            && gx_state::mutant::on("left-watch-counts-any-permanent");
        for (k, _) in (watches.iter().enumerate()).filter(|(_, w)| any && w.edge == what) {
            pre.watched(by, k);
        }
        if !any {
            watch_hits(pcx.prog, watches, what, (&e, ev.a, Some(slot)), by, |k| {
                pre.watched(by, k);
            });
        }
    }
    Ok(())
}

/// Whether the edge `what` is crossed by a permanent of `seat`: a destruction only when a spell or ability that an
/// opponent of `seat` controls causes it now (CR 608.2, 102.2), never a state-based action (CR 701.8b).
fn by_opponent<G: EmitStore>(g: &mut G, v: &View<'_>, what: u8, seat: u8) -> bool {
    what != edge::DESTROYED_BY_OPPONENT
        // Engine point (CR 701.8a): wrong, whoever controls the spell or ability is an opponent.
        || crate::control::cause::now(g, v)
            .is_some_and(|c| c.seat != seat || gx_state::mutant::on("destroyed-by-anyone"))
}

/// Counts the land in slot `si` that `ev` is the play of, from zone `from`, for whoever played it, of any
/// player's card (CR 305.1). A land put onto the battlefield is not played (CR 305.4).
#[cold]
fn land_played<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (ev, si, from): (&Event, usize, u8),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    if !watches.iter().any(|w| w.edge == edge::LAND_PLAYED) {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let seats = g.regions().n;
    let (Some(slot), Some(e)) = (g.regions().slots.get(si), chars::get(&d.view(), si)) else {
        return Ok(());
    };
    // Engine point (CR 305.1): wrong, every land was played from a hand.
    let from = if gx_state::mutant::on("land-played-zone-is-hand") {
        Some(edge::HAND)
    } else {
        code(from, seats)
    };
    let (by, of) = (ev.seat(), (&e, ev.a, Some(slot), 0, from));
    super::watch_hits_of(pcx.prog, watches, edge::LAND_PLAYED, of, by, |k| {
        pre.watched(by, k);
    });
    Ok(())
}

/// The edges of a move from zone `from` to `to` of the object in slot `si` (CR 400.7): from that zone,
/// and from any. A move within one zone is none, nor is a phased-out permanent's (`leaves`, CR
/// 702.26k), nor that of a copy of a spell or card, which is no card (CR 707.10a).
fn between<G: EmitStore>(
    g: &mut G,
    si: usize,
    (from, to): (u8, u8),
    leaves: bool,
) -> [Option<u8>; 2] {
    let r = g.regions();
    let (n, permanent) = (r.n, from == zone::battlefield(r.n));
    let copy = r
        .slots
        .get(si)
        .is_none_or(|s| s.status & zone::status::COPY != 0);
    let (Some(f), Some(t)) = (code(from, n), code(to, n)) else {
        return [None; 2];
    };
    if from == to || permanent && !leaves || copy && !permanent {
        return [None; 2];
    }
    // Engine point: a move from any other zone counts as well.
    let any = gx_state::mutant::on("moved-watch-forgets-the-zone-it-left");
    let f = if any { edge::ANY_ZONE } else { f };
    [
        (!any).then_some(edge::moved(f, t)),
        Some(edge::moved(edge::ANY_ZONE, t)),
    ]
}

/// CR 404.1, 111.7, 707.10: whether row `ev` moves the card in slot `si` from zone `from` into a
/// graveyard `to` and a watch asks for one, so that [`super::write_watches`] reads it there.
fn to_graveyard<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (si, from, to): (usize, u8, u8),
) -> bool {
    let n = g.regions().n;
    if from == to
        || zone::kind(to, n) != ZoneKind::Graveyard
        || !prog
            .history_watches()
            .iter()
            .any(|w| w.edge == edge::PUT_INTO_GRAVEYARD)
        || gx_state::mutant::on("graveyard-watch-reads-deaths-only") && from != zone::battlefield(n)
    {
        return false;
    }
    let not_card = zone::status::TOKEN | zone::status::COPY;
    g.regions().slots.get(si).is_some_and(|s| {
        s.status & not_card == 0 || gx_state::mutant::on("graveyard-watch-counts-tokens")
    })
}
