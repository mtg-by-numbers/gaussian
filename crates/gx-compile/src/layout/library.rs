//! The subject filter of a zone-change row that names the zone its object left.

use gx_ir::filter::{Filter, Zone};
use gx_prog::spell::On;

/// The zone the object of `ev` left, where the row's event does not say it: the graveyard bucket hears a
/// card from anywhere, and an enter row an object from anywhere (CR 603.6a, 603.10a).
pub(super) fn left(ev: &gx_ir::ability::TriggerEvent) -> Option<Zone> {
    use gx_ir::ability::TriggerEvent as T;
    match *ev {
        T::ZoneChange {
            from: Some(Zone::Library),
            ..
        } => Some(Zone::Library),
        T::ZoneChange {
            from,
            to: Zone::Battlefield,
            ..
        } => from,
        _ => None,
    }
}

/// Whether `ev` is an entry from anywhere but a zone its filter names (CR 603.6a), which the engine reads
/// from the move too.
pub(super) fn excepts(ev: &gx_ir::ability::TriggerEvent) -> bool {
    use gx_ir::ability::TriggerEvent as T;
    let zone = |f: &Filter| matches!(f, Filter::Not(x) if matches!(**x, Filter::Zone(_)));
    matches!(ev, T::ZoneChange { from: None, to: Zone::Battlefield, objects: Filter::AllOf(v) } if v.iter().any(zone))
}

/// The subject filter `rest` with the zone the object of `ev` left ([`left`]), which the engine reads from
/// the move.
pub(super) fn from_zone(ev: &gx_ir::ability::TriggerEvent, rest: Filter) -> Filter {
    match left(ev) {
        None => rest,
        Some(z) if rest == Filter::Any => Filter::Zone(z),
        Some(z) => Filter::AllOf(vec![Filter::Zone(z), rest]),
    }
}

/// The event of a move into exile out of `from`, or out of the zones `objects` names (CR 406.1, 603.10a).
pub(super) fn exiled(from: Option<Zone>, objects: &Filter) -> Result<On, super::Refusal> {
    use gx_prog::static_cond::zone_bit;
    let zones = match from {
        Some(z) => bit(z),
        None => named(objects).unwrap_or(zone_bit::ALL),
    };
    // A card in exile that is exiled is not put there (CR 406.1).
    if zones != zone_bit::ALL && zones & zone_bit::EXILE != 0 {
        return Err("engine:zone change trigger".into());
    }
    Ok(On::ToExile(zones))
}

/// The zones `f` holds an object to, or `None` for any.
fn named(f: &Filter) -> Option<u8> {
    match f {
        Filter::Zone(z) => Some(bit(*z)),
        Filter::AllOf(v) => v.iter().filter_map(named).reduce(|a, b| a & b),
        Filter::AnyOf(v) => v.iter().map(named).try_fold(0, |a, b| Some(a | b?)),
        _ => None,
    }
}

/// The bit of zone `z` in a zone mask.
fn bit(z: Zone) -> u8 {
    1 << crate::filter::zone_code(z)
}

/// Whether a filter of an enter event holds the object to one that is attacking (CR 508.4).
pub(super) fn attacking(f: &Filter) -> bool {
    match f {
        Filter::Attacking => true,
        Filter::AllOf(v) => v.iter().any(attacking),
        _ => false,
    }
}

/// Whether a clause of `f` asks if an object is attacking.
pub(super) fn asks_attacking(f: &gx_prog::filter::Filter) -> bool {
    use gx_prog::filter::{sig, status};
    const ATTACKING: u128 = 1 << (sig::STATUS + status::ATTACKING);
    (f.clauses.iter())
        .take(usize::from(f.n))
        .any(|c| c.mask & ATTACKING != 0)
}

/// Refuses "when this enters, if it's attacking" (CR 508.4, 603.4): a creature put onto the battlefield
/// attacking joins the attack one event after it entered, so the trigger, which asks as it enters, would
/// find it not attacking.
pub(super) fn entered(
    (ev, this): (&gx_ir::ability::TriggerEvent, u8),
    cond: gx_prog::spell::Cond,
) -> Result<gx_prog::spell::Cond, super::Refusal> {
    use gx_ir::ability::TriggerEvent as T;
    use gx_prog::spell::this::{RELATION_MASK, SOURCE};
    let enters = matches!(
        ev,
        T::ZoneChange {
            to: Zone::Battlefield,
            ..
        }
    );
    let own = enters && this & RELATION_MASK == SOURCE;
    let asks = cond.kind == gx_prog::spell::cond::SOURCE && asks_attacking(&cond.filter);
    if own && asks {
        return Err("engine:attacking as it enters".into());
    }
    Ok(cond)
}
