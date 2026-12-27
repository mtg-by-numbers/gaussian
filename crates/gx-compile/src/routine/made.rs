//! `gx-compile::routine::made`: a replacement or prevention effect a resolving spell or
//! ability makes ([`Effect::MakeReplacement`](gx_ir::effect::Effect::MakeReplacement);
//! CR 611.2, 614.1, 615.1), as one body shield row of the routine.
//!
//! The row keeps one object or player: the recipient the effect names, else the damage
//! source it names; the definition calls it [`filter::SELF`]. Everything the effect
//! describes is a filter row (side table `SHIELD_ROW`), read as the damage would be
//! dealt (CR 611.2c) with the row's own controller as "you" (CR 109.5). With nobody
//! named the row keeps no one, so that no departure ends it (CR 800.4a).

use super::m1p::dmgrepl_any;
use super::shield::{SHIELD_ALL, next_amount, to_each};
use super::{Compiled, Text};
use crate::filter::Refusal;
use crate::replace::{ProgFilters, ReplDef, filter, flags, routine};
use gx_ir::ability::DamageClass;
use gx_ir::continuous::Duration;
use gx_ir::effect::Recipient;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::shield::{MadeChange, MadeEvent, MadeReplacement, MadeTo, RiderThen};
use gx_prog::op::{SHIELD_BODY_COUNTED, SHIELD_BODY_ONCE, SHIELD_NO_RECIPIENT};

/// Compiles `x`: its definition and the `SHIELD` op that stages the row.
pub(super) fn line(x: &MadeReplacement, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let MadeEvent::Damage { kind, sources, to } = &x.event;
    let named = match sources {
        // The maker is a filter row: the shield row keeps it as its source.
        Filter::SameObject(o @ ObjRef::Target(_)) => Some(Recipient::Objects(ObjSet::One(*o))),
        Filter::SameObject(ObjRef::Source) => None,
        // The row keeps no property of a chosen source to check again (CR 609.7b, 615.9).
        Filter::SameObject(_) => return Err("engine:replacement chosen source".into()),
        _ => None,
    };
    let mut pf = c.made_filters(t.st);
    let source = match named {
        Some(_) => filter::SELF,
        None => pf.made_source(sources, *kind == DamageClass::Combat)?,
    };
    let (keeps, affected) = match (to, named) {
        (MadeTo::Named(to), None) => (Some(to.clone()), filter::SELF),
        (MadeTo::Described { objects, players }, named) => (
            named,
            described(objects.as_ref(), players.as_ref(), &mut pf)?,
        ),
        (MadeTo::Named(_), Some(_)) => return Err("engine:replacement names two objects".into()),
    };
    let (flags, routine) = rewrite(x)?;
    let idx = c.push_shield(ReplDef {
        affected,
        source,
        ..dmgrepl_any::template(*kind, flags, routine)
    })?;
    let left = match &x.amount {
        Some(n) => next_amount(n, false, c, t)?,
        None => format!("#{SHIELD_ALL}"),
    };
    let mut form = u16::from(idx) | ends(&x.until)?;
    if x.once {
        form |= SHIELD_BODY_ONCE;
    }
    if x.amount.is_some() {
        form |= SHIELD_BODY_COUNTED;
    }
    let op = |o: &str| format!("SHIELD {o}, {left}, #{form}");
    match keeps {
        Some(to) => to_each(&to, c, t, op),
        None => {
            t.lines.push(op(&format!("#{SHIELD_NO_RECIPIENT}")));
            Ok(())
        }
    }
}

/// The one code of the objects and players an effect describes: one row, as one
/// amount may be shared by all of them (CR 615.7).
fn described(
    objects: Option<&Filter>,
    players: Option<&PlayerSet>,
    pf: &mut ProgFilters<'_>,
) -> Result<u16, Refusal> {
    let codes = dmgrepl_any::recipients(objects, players, |f| pf.made_affected(f))?;
    match codes[..] {
        [one] => Ok(one),
        _ => Err("engine:replacement recipients".into()),
    }
}

/// The definition's flags and routine for the change `x` makes.
fn rewrite(x: &MadeReplacement) -> Result<(u8, u16), Refusal> {
    let MadeChange::Prevent(then) = x.change;
    let routine = match then {
        None => routine::code(routine::SHIELD, 0),
        Some(RiderThen::GainLife) => routine::code(routine::SHIELD_GAIN, 0),
        // The counters are put by the static rewrite, which spends no shield.
        Some(RiderThen::PutCounters) if x.amount.is_none() && !x.once => {
            routine::code(routine::PREVENT, routine::ALL_PUT_COUNTERS)
        }
        Some(RiderThen::PutCounters) => {
            return Err("engine:replacement rewrite counters for some of the damage".into());
        }
    };
    Ok((flags::PREVENTION, routine))
}

/// The duration in the `SHIELD` form.
fn ends(until: &Duration) -> Result<u16, Refusal> {
    match until {
        Duration::EndOfTurn => Ok(0),
        _ => Err("engine:replacement duration".into()),
    }
}
