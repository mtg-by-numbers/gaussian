//! `ObjectSet::Union` in an operation's objects or recipients: one IR effect
//! per arm of the union (CR 608.2c), for [`super::effects_of`].

use super::*;

/// One `Operation` whose object set may be a union, as one effect per arm;
/// any other operation goes to [`super::effects`].
pub(super) fn expand(op: &Value) -> Result<Vec<Effect>, Refusal> {
    let a = args(op);
    let is_union = |v: &Value| kind(v) == Some("Union");
    match kind(op) {
        Some("CreateContinuousEffect")
            if a.get("affected")
                .and_then(|x| x.get("Objects"))
                .is_some_and(is_union) =>
        {
            super::super::effects::effects_of(a)
        }
        Some("Destroy") if is_union(field(a, "objects")) => {
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(sets.into_iter().map(Effect::Destroy).collect())
        }
        Some("SetTapped") if is_union(field(a, "objects")) => {
            let tapped = match a.get("tapped") {
                Some(Value::Bool(b)) => *b,
                _ => return Err(shape("tapped")),
            };
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(sets
                .into_iter()
                .map(|s| {
                    if tapped {
                        Effect::Tap(s)
                    } else {
                        Effect::Untap(s)
                    }
                })
                .collect())
        }
        Some("Move")
            if is_union(field(a, "objects"))
                && empty(a.get("qualifiers"))
                && super::super::library::effect("Move", a).is_none() =>
        {
            let dest = destination(field(a, "destination"))?;
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(sets.into_iter().map(|s| Effect::Move(s, dest)).collect())
        }
        Some("DealDamage")
            if kind(field(a, "recipients")) == Some("Objects")
                && is_union(args(field(a, "recipients"))) =>
        {
            if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
                return Err(shape("damage source"));
            }
            let amount = number(field(a, "amount"))?;
            let mut sets = Vec::new();
            super::super::filter::set_list(args(field(a, "recipients")), &mut sets)?;
            Ok(sets
                .into_iter()
                .map(|s| Effect::Damage {
                    to: Recipient::Objects(s),
                    amount: amount.clone(),
                })
                .collect())
        }
        Some("PutCounters")
            if field(a, "placements")
                .arr()
                .and_then(|xs| xs.first())
                .filter(|_| field(a, "placements").arr().is_some_and(|xs| xs.len() == 1))
                .is_some_and(|p| {
                    let r = field(p, "recipients");
                    kind(r) == Some("Objects") && is_union(args(r))
                }) =>
        {
            let p = &field(a, "placements").arr().unwrap()[0];
            if !null(p.get("selection")) {
                return Err(shape("counter selection"));
            }
            let counter = counter(field(p, "kind"))?;
            let count = number(field(p, "amount"))?;
            let mut sets = Vec::new();
            super::super::filter::set_list(args(field(p, "recipients")), &mut sets)?;
            Ok(sets
                .into_iter()
                .map(|on| Effect::AddCounters {
                    on,
                    counter,
                    count: count.clone(),
                })
                .collect())
        }
        _ => effects(op),
    }
}
