//! `gx-front::lower::mana::among`: "for each colour among" some objects one mana of it, and one mana
//! "of any colour among" them (CR 105.2, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use super::super::{Refusal, act_cond, args, kind, shape};
use super::{FIVE, could, field};
use crate::json::Value;
use gx_ir::ability::ActCond;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};

/// One mana of any colour among `set`, gated on a matching card or permanent of
/// that colour (CR 105.2, 106.1, 605.1a).
pub(in crate::lower) fn one_of(set: ObjSet) -> Result<Effect, Refusal> {
    could::gate(objects(set)?)?;
    Ok(Effect::AddManaChoice {
        colours: FIVE.to_vec(),
        amount: 1,
        identity: false,
    })
}

/// The effect of the production `m` when it names the colours among some objects; `None` for any other. A choice
/// of one of them is a choice of the five, each offered while it is there ([`ActCond::ColourAmong`]).
pub(super) fn colours(m: &Value) -> Option<Result<Effect, Refusal>> {
    let c = m.get("ColorsAmong")?;
    let objects_of = exiled_card(field(c, "objects")).unwrap_or(field(c, "objects"));
    let set = crate::lower::filter::set(objects_of);
    Some(set.and_then(|set| match c.get("each") {
        Some(Value::Bool(true)) => Ok(Effect::AddManaEachColour(set)),
        Some(Value::Bool(false)) => one_of(set),
        _ => Err(shape("mana colours among")),
    }))
}

/// The set that "the exiled card" is the only one of (CR 607.2a).
fn exiled_card(objects: &Value) -> Option<&Value> {
    let one = (kind(objects) == Some("One")).then(|| args(objects))?;
    let first = (kind(one) == Some("Query")).then(|| args(one))?;
    (first.get("index").and_then(Value::int) == Some(0))
        .then(|| first.get("objects"))
        .flatten()
}

/// The objects as an activation reads them.
fn objects(set: ObjSet) -> Result<ActCond, Refusal> {
    let (zone, filter) = match set {
        ObjSet::One(ObjRef::Source) => (Zone::Battlefield, Filter::SameObject(ObjRef::Source)),
        ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        } => (Zone::Battlefield, act_cond::yours(set)?),
        // CR 607.2a: "the exiled card", "the exiled cards".
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: f @ Filter::ExiledWith { .. },
        } => (Zone::Exile, f),
        set => match act_cond::own_cards(set)? {
            (Zone::Graveyard, Filter::Any) => (Zone::Graveyard, Filter::Any),
            (Zone::Graveyard, f) => (Zone::Graveyard, act_cond::counted(f)?),
            _ => return Err(shape("mana colours among")),
        },
    };
    Ok(ActCond::ColourAmong { zone, filter })
}
