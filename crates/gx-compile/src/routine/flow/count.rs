//! `gx-compile::routine::flow::count`: the counted set of an intervening
//! "if" (CR 603.4): a battlefield count ([`cond::COUNT`]) or a count of what
//! the event's player owns ([`cond::EVENT_COUNT`], "if that player has two
//! or fewer cards in hand", CR 108.3).

use super::super::guards::{DynCompare, ZoneSet};
use super::super::{set_filter, set_filter_owner};
use super::cmps::{code, swap};
use crate::filter::{self, Refusal, Site, Subtypes};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Relation};
use gx_ir::value::Cmp;
use gx_prog::spell::{Cond, On, cond};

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

/// Whether the set names the event's player as the controller.
fn names_event(z: &ZoneSet) -> bool {
    matches!(
        z.guards.as_slice(),
        [DynCompare::Controller(Relation::EventSubject)]
    )
}

/// Whether the set is a plain zone set: no event group, owner or exclusion.
fn plain(z: &ZoneSet) -> bool {
    !z.event_group && z.owner.is_none() && z.excluded.is_empty()
}

/// The row test of a count of the event player's objects set against the
/// controller's count of the same kind ("if that player controls more
/// creatures than you", CR 603.4, 603.2): [`cond::COUNT_VS_EVENT`], the
/// filter the controller's (it carries "you"), `cmp` the event player's count
/// against it. Either side may come first; any other pair of sets (another
/// kind, an excluded object, a zone of another player) refuses
/// `engine:intervening if Compare`.
pub(super) fn versus(
    a: &ObjSet,
    op: Cmp,
    b: &ObjSet,
    on: Option<On>,
    st: &Subtypes,
) -> Result<Cond, Refusal> {
    let refused = || Refusal::from("engine:intervening if Compare");
    let (za, zb) = (set_filter_owner(a)?, set_filter_owner(b)?);
    let (theirs, op, mine) = if names_event(&za) {
        (za, op, zb)
    } else {
        (zb, swap(op), za)
    };
    if on.is_none() || !names_event(&theirs) || !mine.guards.is_empty() {
        return Err(refused());
    }
    if !plain(&theirs) || !plain(&mine) {
        return Err(refused());
    }
    // The controller's set is the event player's with "you control" added.
    let (Filter::AllOf(mut yours), Filter::AllOf(others)) = (mine.filter, theirs.filter) else {
        return Err(refused());
    };
    let Some(at) = yours
        .iter()
        .position(|f| *f == Filter::Controller(Relation::You))
    else {
        return Err(refused());
    };
    let kept = yours.remove(at);
    if yours != others {
        return Err(refused());
    }
    yours.push(kept);
    Ok(Cond {
        kind: cond::COUNT_VS_EVENT,
        filter: filter::compile(&Filter::AllOf(yours), Site::Other, st)?,
        cmp: code(op),
        value: 0,
    })
}
