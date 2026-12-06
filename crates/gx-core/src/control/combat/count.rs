//! `gx-core::control::combat::count`: the count of creatures blocking an
//! attacker, and the `Act(BLOCKERS_DECLARED)` row that reports a change of it
//! (CR 509.3e: "Effects that add or remove blockers can also cause such
//! abilities to trigger").
//!
//! An effect that moves a blocker (`ENTER_BLOCKING`, `REMOVE_FROM_COMBAT`)
//! stages its own row. A blocker that leaves the battlefield, phases out or
//! stops being a creature leaves no row of its own: [`Counts`] reads the
//! counts before an `act` batch writes and [`Counts::changes`] names each
//! attacker whose count fell by the end of it.
//!
//! Cost: [`Counts::take`] runs only for a batch the combat check runs for,
//! and reads nothing while no block pair exists.

use gx_state::event::emit::{act_kind, combat_role};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;

use super::{BLOCKERS_CHANGED, n_pairs, n_rows};

/// `Act(BLOCKERS_DECLARED)` flags bit 0: the attacker is marked blocked.
const BLOCKED_MARK: u8 = 1;
/// The attackers one batch's snapshot holds.
pub const CAP: usize = 16;

/// The `Act(BLOCKERS_DECLARED)` row an effect stages when it changes the
/// blockers of attacker `atk` from `before` to `after` creatures (CR 509.3e).
/// `b` carries the count before and flags bit 1 marks the row as a change, so
/// a count condition fires when the change makes it true, not at every
/// change; flags bit 0 is the blocked mark (CR 509.1h): the attacker is
/// blocked, even when its blockers have all left.
pub fn blockers_changed(atk: u32, before: u32, after: u32, seat: u8) -> Event {
    Event::new(K::Act, 0)
        .with_a(atk)
        .with_b(before)
        .with_c(after)
        .with_seat(seat)
        .with_cause(act_kind::BLOCKERS_DECLARED)
        .with_flags(BLOCKED_MARK | BLOCKERS_CHANGED)
}

/// Creatures blocking attacker row `arow` now (CR 509.3e): block pairs of the
/// row whose blocker row is a live blocking creature.
pub fn live_blocker_count<G: EmitStore>(g: &mut G, arow: usize) -> u32 {
    let (nr, np) = (n_rows(g), n_pairs(g));
    let r = g.regions();
    let Some((rows, pairs)) = r.combatants.get(..nr).zip(r.block_pairs.get(..np)) else {
        return 0;
    };
    let live = pairs
        .iter()
        .filter(|p| usize::from(p.attacker) == arow)
        .filter_map(|p| rows.get(usize::from(p.blocker)))
        .filter(|b| {
            matches!(
                b.flags & combat_role::MASK,
                combat_role::BLOCKER | combat_role::ATTACKED
            ) && gx_state::store::resolve(r.slots, ObjRef::from_u32(b.obj)).is_some()
        });
    live.count() as u32
}

/// The blocked attackers' blocker counts before a batch writes.
pub struct Counts {
    n: usize,
    at: [(u32, u32); CAP],
}

impl Counts {
    /// No attacker is blocked.
    pub const NONE: Counts = Counts {
        n: 0,
        at: [(0, 0); CAP],
    };

    /// Each live attacker with a blocker now and its blocker count; the first
    /// [`CAP`] of them (a batch with more blocked attackers than that reports
    /// the rest by their own rows only).
    pub fn take<G: EmitStore>(g: &mut G) -> Counts {
        let mut out = Counts::NONE;
        if n_pairs(g) == 0 {
            return out;
        }
        for i in 0..n_rows(g) {
            let Some(c) = g.regions().combatants.get(i).copied() else {
                break;
            };
            if c.obj == 0 || c.flags & combat_role::MASK != combat_role::ATTACKER {
                continue;
            }
            let n = live_blocker_count(g, i);
            if let Some(slot) = out.at.get_mut(out.n).filter(|_| n > 0) {
                *slot = (c.obj, n);
                out.n += 1;
            }
        }
        out
    }

    /// The count rows for the attackers whose blocker count fell since
    /// [`Counts::take`] (CR 509.3e), into `out`; `staged` are the batch's own
    /// rows, whose attackers already have one. Returns the rows written.
    pub fn changes<G: EmitStore>(
        &self,
        g: &mut G,
        staged: &[Event],
        seat: u8,
        out: &mut [Event; CAP],
    ) -> usize {
        let mut k = 0;
        for &(atk, before) in self.at.iter().take(self.n) {
            let named = |e: &Event| {
                e.kind == K::Act as u8 && e.cause == act_kind::BLOCKERS_DECLARED && e.a == atk
            };
            if staged.iter().any(named) {
                continue;
            }
            let nr = n_rows(g);
            let row = g
                .regions()
                .combatants
                .get(..nr)
                .and_then(|cs| cs.iter().position(|c| c.obj == atk));
            let Some(row) = row else { continue };
            let after = live_blocker_count(g, row);
            if let Some(slot) = out.get_mut(k).filter(|_| after < before) {
                *slot = blockers_changed(atk, before, after, seat);
                k += 1;
            }
        }
        k
    }
}
