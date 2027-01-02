//! `gx-core::trigger::cond::some_player`: the conditions of "a player ..."
//! (CR 102.1, 102.3, 119.1, 603.4, 800.4a): [`cond::LOWEST_LIFE`], the lowest
//! life total among the seats still in the game, and the this-turn tally a
//! row reads for the controller alone, for every seat's sum, or for some
//! opponent. A seat that left the game is no player and has no life total.

use gx_prog::spell::{Cond, tally};
use gx_state::event::EmitStore;

/// Whether the lowest life total among the seats still in the game compares
/// with the row's number (CR 119.1, 800.4a): a seat that left is skipped, and
/// with none in the game the condition fails.
#[cold]
#[inline(never)]
pub(super) fn lowest_life<G: EmitStore + ?Sized>(g: &mut G, c: &Cond) -> bool {
    let n = crate::exec::seats(g).min(8);
    let mut lowest: Option<i32> = None;
    for s in 0..n {
        // Engine point: a seat that left still has the life it had (wrong,
        // CR 800.4a).
        if crate::exec::each::left(g, s as u8)
            && !gx_state::mutant::on("lowest-life-counts-the-departed")
        {
            continue;
        }
        let life = g.regions().seats.get(s).map(|x| x.life);
        if let Some(l) = life {
            lowest = Some(lowest.map_or(l, |m| m.min(l)));
        }
    }
    lowest.is_some_and(|l| super::compare(l, c.cmp, c.value))
}

/// Evaluates a [`cond::TURN_HISTORY`] row with `tally::assert_read` (CR 603.4, 500.4).
pub(super) fn row_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::derive::Program,
    c: &Cond,
    (ctl, source): (u8, u32),
    ev: Option<&gx_state::event::Event>,
) -> bool {
    c.tally_id().is_some_and(|id| {
        tally::assert_read(prog.tally_reads(), id);
        let actor = (id & tally::EVENT_SEAT != 0)
            .then(|| super::event_seat(g, v, ev))
            .flatten();
        turn_history(g, prog, c, (ctl, source), actor, id)
    })
}

/// Whether tally `id` compares as `c` says (CR 603.4, 500.4): the
/// controller's, every seat's sum, or with [`tally::ANY_OPPONENT`] some
/// opponent's (CR 102.2, [`crate::exec::tally::forgets`]); the same read
/// `GET_TALLY` makes as the ability resolves.
pub(super) fn turn_history<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    c: &Cond,
    (ctl, source): (u8, u32),
    actor: Option<u8>,
    id: u16,
) -> bool {
    let test = |n: u32| super::compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value);
    if id & tally::EVENT_SEAT != 0 {
        let raw = id & !tally::EVENT_SEAT;
        return actor.is_some_and(|s| {
            crate::exec::tally::read(g, usize::from(s), raw).is_some_and(|n| {
                let is_def = raw >= tally::WATCH_FROM
                    && prog
                        .history_watches()
                        .get(usize::from(raw - tally::WATCH_FROM))
                        .is_some_and(|w| w.edge == tally::edge::ATTACKED_DEFENDERS);
                if is_def {
                    // Engine point (CR 508.1): wrong, attacking any player counts as attacking this one.
                    let any = gx_state::mutant::on("attacked-defenders-bans-any-attacker");
                    if any { n != 0 } else { (n >> ctl) & 1 != 0 }
                } else {
                    test(n)
                }
            })
        });
    }
    if id & tally::ANY_OPPONENT == 0 {
        // Engine point: "a player" tests only the opponents, so the
        // controller's own life lost is never read (wrong, CR 102.1).
        if id == tally::LIFE_LOST && gx_state::mutant::on("some-player-is-an-opponent-only") {
            return false;
        }
        return crate::exec::tally::read_for(g, prog, (usize::from(ctl), id), source)
            .is_some_and(test);
    }
    let id = id & !tally::ANY_OPPONENT;
    // Engine point: "some player" reads the table's sum, two players who lost
    // 2 each are one who lost 4 (wrong, CR 102.1).
    if gx_state::mutant::on("some-player-sums-the-table") {
        let n = crate::exec::seats(g).min(8) as u8;
        let sum: u32 = (0..n)
            .filter_map(|s| {
                (!crate::exec::each::left(g, s))
                    .then(|| crate::exec::tally::read(g, usize::from(s), id))
                    .flatten()
            })
            .sum();
        return test(sum);
    }
    // Engine point: the controller's own tally read in place of each opponent's.
    if gx_state::mutant::on("opponent-history-reads-controller") {
        return crate::exec::tally::read(g, usize::from(ctl), id).is_some_and(test);
    }
    let n = crate::exec::seats(g).min(8) as u8;
    (0..n).any(|s| {
        s != ctl
            && !crate::exec::tally::forgets(g, prog, s, id)
            && crate::exec::tally::read(g, usize::from(s), id).is_some_and(test)
    })
}

/// Whether some opponent of `ctl` still in the game has a number of poison counters that passes
/// the row's test (CR 122.1f, 102.2, 800.4a). Engine point: the controller's own are read.
#[cold]
#[inline(never)]
pub(super) fn opponent_poison<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8) -> bool {
    let own = gx_state::mutant::on("opponent-poison-if-reads-you");
    let n = crate::exec::seats(g).min(8) as u8;
    (0..n).any(|s| {
        (s == ctl) == own
            && !crate::exec::each::left(g, s)
            && g.regions()
                .seats
                .get(usize::from(s))
                .is_some_and(|x| super::compare(i32::from(x.poison), c.cmp, c.value))
    })
}
