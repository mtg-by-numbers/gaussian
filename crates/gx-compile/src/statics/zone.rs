//! `gx-compile::statics::zone`: a static whose scope is the stack, a graveyard or a hand
//! (CR 611.3a, 113.6), a program filter that names its zone.

use super::{Scope, Subtypes, atom, program_scope};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// The scope over `zone`'s objects that pass `filter`: the stack, or graveyards or hands
/// (every one, or its controller's). The walk tests the zone
/// the filter names; any other zone refuses.
pub(super) fn scope(set: &ObjSet, st: &Subtypes, rules_only: bool) -> Result<Scope, Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        // A union of zones is not a scope the walk reads.
        return Err(atom("zone"));
    };
    let (zone, players) = (*zone, players.as_ref());
    let own = matches!(players, Some(PlayerSet::One(PlayerRef::You)));
    // "In graveyards" (every ability of the cards there, CR 613.1f) stays refused by name: the listing of
    // casts from there reads what a card prints (`gx-core::control::cast::origin`).
    let every = players.is_none() || zone == Zone::Hand && players == Some(&PlayerSet::All);
    if !matches!(zone, Zone::Stack | Zone::Graveyard | Zone::Hand) || !(every || own) {
        return Err(atom("zone"));
    }
    let mut all = vec![Filter::Zone(zone), filter.clone()];
    if own {
        all.push(Filter::Owner(Relation::You));
    }
    program_scope(&Filter::AllOf(all), st, rules_only)
}
