//! [`cond::OBJ_TURN_NTH`](gx_prog::spell::cond::OBJ_TURN_NTH): a per-object
//! this-turn count stored in the links pool under a per-turn link id
//! (`marks::link::PER_TURN`), compared by `cmp` with `value`, read after the
//! event (CR 603.2, 514.2, 400.7). And
//! [`cond::ACTIVE_TURNS`](gx_prog::spell::cond::ACTIVE_TURNS): the turns begun
//! of the player whose turn it is (CR 500.1, 503.1).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event};

/// Whether the event's object's per-turn count under the link id in `c`'s
/// filter slot compares by `c.cmp` with `c.value` (0 when no record exists for
/// that incarnation and link). Returns false when there is no event, no event
/// object, or no link id in `c`.
pub(super) fn obj_turn_nth<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    seen: Option<(&Event, &[Event])>,
) -> bool {
    let Some((e, _)) = seen else {
        return false;
    };
    let Some(link) = c.link_id() else {
        return false;
    };
    let obj = super::super::event_object(e);
    if obj == 0 {
        return false;
    }
    let count = crate::marks::link_value(g, obj, link);
    super::compare(i32::from(count), c.cmp, c.value)
}

/// Whether the turns begun of the player whose turn it is compare by `c.cmp`
/// with `c.value` (CR 500.1, 503.1, 603.2): "at the beginning of your first
/// upkeep" is `EQ 1` on an upkeep row. The seat fact grows as the turn begins,
/// before its first step. Engine point: it reads the turns all the seats have
/// begun together, so only the starting player has a first upkeep.
pub(super) fn active_turns<G: EmitStore + ?Sized>(g: &mut G, c: &Cond) -> bool {
    let r = g.regions();
    let turns = |f: &gx_state::store::d01_store_identity_zones::SeatFacts| i32::from(f.turns_taken);
    let n = if gx_state::mutant::on("first-upkeep-reads-the-game-turn") {
        r.seat_facts.iter().map(turns).sum()
    } else {
        r.seat_facts
            .get(usize::from(r.turn_plan.active))
            .map_or(0, turns)
    };
    super::compare(n, c.cmp, c.value)
}
