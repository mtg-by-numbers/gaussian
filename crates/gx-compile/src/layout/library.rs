//! The subject filter of a zone-change row that names the zone its object left.

use gx_ir::filter::{Filter, Zone};
use gx_prog::spell::On;

/// The zone the object of `ev` left, where the row's event does not say it: the graveyard bucket hears a
/// card from anywhere, and an enter row an object from anywhere (CR 603.6a, 603.10a).
pub(super) fn left(ev: &gx_ir::ability::TriggerEvent) -> Option<Zone> {
    use gx_ir::ability::TriggerEvent as T;
    match *ev {
        T::ZoneChange {
            from: Some(z @ (Zone::Library | Zone::Stack)),
            ..
        } => Some(z),
        T::ZoneChange {
            from,
            to: Zone::Battlefield,
            ..
        } => from,
        _ => None,
    }
}

/// Whether `f` names the zone an object entered from ([`Filter::EnteredFrom`]) anywhere in its
/// alternatives.
fn names_entered_from(f: &Filter) -> bool {
    match f {
        Filter::EnteredFrom(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(names_entered_from),
        _ => false,
    }
}

/// Whether `ev` is an entry from any zone whose objects filter asks the zone it entered from
/// (CR 603.6a), which the engine reads from the move too.
pub(super) fn entered_froms(ev: &gx_ir::ability::TriggerEvent) -> bool {
    use gx_ir::ability::TriggerEvent as T;
    matches!(
        ev,
        T::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects,
        } if names_entered_from(objects)
    )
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

/// The event of a move into exile, a hand, or a library out of `from`, or out of the zones `objects`
/// names (CR 406.1, 603.6c, 603.10a). A move into exile may leave any zone other than exile; a move into
/// a hand compiles here when it leaves a graveyard (battlefield-to-hand is [`On::LeaveToHand`]); a move
/// into a library compiles here when it is from anywhere (`ALL`).
pub(super) fn into_zone(
    from: Option<Zone>,
    to: Zone,
    objects: &Filter,
) -> Result<On, super::Refusal> {
    use gx_prog::static_cond::zone_bit;
    let zones = match from {
        Some(z) => bit(z),
        None => named(objects).unwrap_or(zone_bit::ALL),
    };
    match to {
        // A card in exile that is exiled is not put there (CR 406.1).
        Zone::Exile if zones == zone_bit::ALL || zones & zone_bit::EXILE == 0 => {
            Ok(On::ToExile(zones))
        }
        // CR 603.10a: a card put into a hand from a graveyard looks back to the graveyard.
        Zone::Hand if zones == zone_bit::GRAVEYARD => Ok(On::ToHand(zones)),
        // CR 603.6c: a card put into a library from anywhere.
        Zone::Library if zones == zone_bit::ALL => Ok(On::ToLibrary(zones)),
        _ => Err("engine:zone change trigger".into()),
    }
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

/// Refuses "when this enters, if it's attacking" outside an entry from a hand (CR 508.4, 603.4):
/// entries from a hand (ninjutsu, put-attacking) join combat in the entry batch (`gx-core::act::joins`)
/// before `On::Enter` triggers are matched; other zones stay refused.
pub(super) fn entered(
    (ev, this): (&gx_ir::ability::TriggerEvent, u8),
    cond: gx_prog::spell::Cond,
) -> Result<gx_prog::spell::Cond, super::Refusal> {
    use gx_ir::ability::TriggerEvent as T;
    use gx_prog::spell::this::{RELATION_MASK, SOURCE};
    let enters = matches!(
        ev,
        T::ZoneChange {
            from,
            to: Zone::Battlefield,
            ..
        } if *from != Some(Zone::Hand)
    );
    let own = enters && this & RELATION_MASK == SOURCE;
    let asks = cond.kind == gx_prog::spell::cond::SOURCE && asks_attacking(&cond.filter);
    if own && asks {
        return Err("engine:attacking as it enters".into());
    }
    Ok(cond)
}
