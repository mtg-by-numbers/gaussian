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
pub(super) fn names_player(on: Option<On>) -> bool {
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

/// The row kind of a set whose only guard names its controller: the event's
/// player ([`cond::COUNT_VS_EVENT`]) or the source's defending player
/// ([`cond::COUNT_VS_DEFENDING`]); `None` for any other set.
fn named_seat(z: &ZoneSet) -> Option<u8> {
    match z.guards.as_slice() {
        [DynCompare::Controller(Relation::EventSubject)] => Some(cond::COUNT_VS_EVENT),
        [DynCompare::Controller(Relation::DefendingPlayerOfSource)] => {
            Some(cond::COUNT_VS_DEFENDING)
        }
        _ => None,
    }
}

/// Whether the set is a plain zone set: no event group, owner or exclusion.
fn plain(z: &ZoneSet) -> bool {
    !z.event_group && z.owner.is_none() && z.excluded.is_empty()
}

/// The row test of a count of the event player's (or the source's defending
/// player's) objects set against the controller's count of the same kind
/// ("if that player controls more creatures than you", CR 603.4, 603.2; "if
/// defending player controls more lands than you", 506.2):
/// [`cond::COUNT_VS_EVENT`] or [`cond::COUNT_VS_DEFENDING`], the filter the
/// controller's (it carries "you"), `cmp` the named player's count against
/// it. Either side may come first; any other pair of sets (another kind, an
/// excluded object, a zone of another player) refuses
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
    let (theirs, op, mine) = if named_seat(&za).is_some() {
        (za, op, zb)
    } else {
        (zb, swap(op), za)
    };
    let Some(kind) = named_seat(&theirs) else {
        return Err(refused());
    };
    if on.is_none() || !mine.guards.is_empty() {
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
        kind,
        filter: filter::compile(&Filter::AllOf(yours), Site::Other, st)?,
        cmp: code(op),
        value: 0,
    })
}

/// The row test of a count of objects against the counters of one kind on the
/// source ("if the number of attacking creatures is greater than the number of
/// quest counters on it", CR 603.4, 122.1): [`cond::COUNT_VS_COUNTERS`], the
/// counter's id in `value`. An excluded object in the set refuses
/// `engine:intervening if Compare`.
pub(super) fn versus_counters(
    s: &ObjSet,
    op: Cmp,
    kind: gx_ir::effect::Counter,
    st: &Subtypes,
) -> Result<Cond, Refusal> {
    let (f, excluded) = set_filter(s)?;
    if !excluded.is_empty() {
        return Err("engine:intervening if Compare".into());
    }
    Ok(Cond {
        kind: cond::COUNT_VS_COUNTERS,
        filter: filter::compile(&f, Site::Other, st)?,
        cmp: code(op),
        value: i16::from(crate::routine::counter::of(kind, st)?),
    })
}
