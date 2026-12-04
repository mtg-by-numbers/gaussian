//! `gx-compile::routine::flow::count`: the counted set of an intervening
//! "if" (CR 603.4): a battlefield count ([`cond::COUNT`]) or a count of what
//! the event's player owns ([`cond::EVENT_COUNT`], "if that player has two
//! or fewer cards in hand", CR 108.3).

use super::super::{set_filter, set_filter_owner};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Relation};
use gx_prog::spell::{On, cond};

/// Whether a trigger on `on` names a player in its own event row (a step's
/// active player, the player who drew, gained or lost life): the seat
/// `cond::EVENT_COUNT` reads (CR 603.2).
fn names_player(on: Option<On>) -> bool {
    matches!(
        on,
        Some(On::Step(_) | On::Draw | On::GainLife | On::LoseLife)
    )
}

/// A counted set's filter, its excluded objects and the condition kind that
/// counts it: [`cond::COUNT`], or [`cond::EVENT_COUNT`] for a set in the zone
/// of the player the event names ("if that player has two or fewer cards in
/// hand", CR 603.4), its "you" that player (`Owner(You)`).
pub(super) fn count_set(s: &ObjSet, on: Option<On>) -> Result<(Filter, Vec<ObjRef>, u8), Refusal> {
    let zs = set_filter_owner(s)?;
    match zs.owner {
        Some((PlayerRef::EventSubject, true))
            if names_player(on) && !zs.event_group && zs.guards.is_empty() =>
        {
            let f = Filter::AllOf(vec![zs.filter, Filter::Owner(Relation::You)]);
            Ok((f, zs.excluded, cond::EVENT_COUNT))
        }
        _ => {
            let (f, ex) = set_filter(s)?;
            Ok((f, ex, cond::COUNT))
        }
    }
}
