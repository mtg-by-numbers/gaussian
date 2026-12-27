//! `gx-front::lower::backup`: Backup N (CR 702.165a-d, 611.2a, 611.2c).
//!
//! `Backup { amount: N, abilities }` is one triggered ability of its source:
//! when it enters, put N +1/+1 counters on target creature; if that is
//! another creature, it gains the abilities printed below the keyword until
//! end of turn (CR 702.165a). The tail is one `Effect::Continuous` of
//! `Change::GrantKeyword` (a keyword) and `Change::GrantAbility` (a triggered
//! ability), in printed order; it fixes its one object when it is made
//! (CR 611.2c). An activated or a static ability below refuses by name.
//! The abilities below are also the card's own (CR 702.165d), lowered by the
//! card's own ability list.

use super::{Refusal, args, kind};
use crate::json::{Value, parse};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An enters trigger that puts N +1/+1 counters on a target creature, then
/// a rider if it is another creature: the grammar's own shape, so the event, the
/// target and the counters lower as any ability's do. `then` is one
/// placeholder instruction, replaced below.
fn template(n: u64) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{"per_turn":null,"total":null}},
        "event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}},
        "announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],
          "count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,
          "filter":{{"args":"Creature","kind":"CardType"}},
          "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
        "body":{{"instructions":[
          {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"PutCounters","args":{{"placements":[
            {{"amount":{{"args":{n},"kind":"Constant"}},"kind":{{"PowerToughness":[1,1]}},
              "recipients":{{"args":{{"args":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},"kind":"One"}},"kind":"Objects"}},
              "selection":null}}]}}}}}}}},
          {{"kind":"If","args":{{"condition":{{"kind":"ObjectMatches","args":{{
            "object":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},
            "filter":{{"kind":"Not","args":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}}}},
            "otherwise":{{"instructions":[]}},
            "then":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"GainLife","args":{{
              "amount":{{"args":1,"kind":"Constant"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}}}}}}}}]}}}}}}
        ]}}}}}}"#
    )
}

/// The changes one ability printed below the keyword gives (CR 702.165a): one for each event of a
/// trigger on any of several (CR 603.2).
fn changes(a: &Value) -> Result<Vec<Change>, Refusal> {
    if let Some(abs) = super::anyof::abilities(a) {
        let given = |x| Change::GrantAbility(Box::new(x));
        return abs.map(|abs| abs.into_iter().map(given).collect());
    }
    change(a).map(|c| vec![c])
}

/// The one change of any other ability.
fn change(a: &Value) -> Result<Change, Refusal> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    match kind(a) {
        Some("Keyword") => match super::ability::ability(a)? {
            Ability::Keyword(k) => super::statics::grantable(k).map(Change::GrantKeyword),
            _ => Err("Backup::Keyword".into()),
        },
        Some("Triggered") => super::ability::ability(a).map(|x| Change::GrantAbility(Box::new(x))),
        Some("Activated") => Err("engine:backup grants activated".into()),
        Some("Static") => Err("engine:backup grants static".into()),
        other => Err(format!("Backup::{}", other.unwrap_or("?"))),
    }
}

/// "This creature is on the battlefield": only the 702.165d wrong lowering
/// reads it.
fn on_battlefield() -> gx_ir::flow::Cond {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
    use gx_ir::value::{Cmp, Value as Num};
    gx_ir::flow::Cond::Compare(
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::SameObject(ObjRef::Source),
        })),
        Cmp::Ge,
        Num::Fixed(1),
    )
}

/// The `Backup` node's ability (`x` is its `args`).
pub(super) fn ability(x: &Value) -> Result<Ability, Refusal> {
    let n = field(x, "amount").uint().ok_or("Backup::amount")?;
    let changes = field(x, "abilities")
        .arr()
        .ok_or("Backup::abilities")?
        .iter()
        .map(changes)
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    let t = parse(template(n).as_bytes()).map_err(|_| "Backup::template".to_owned())?;
    let Ability::Triggered { event, mut body } = super::ability::ability(&t)? else {
        return Err("Backup::template".into());
    };
    match body.effects.as_mut_slice() {
        [_, Effect::If { then, .. }] => {
            let grant = Effect::Continuous(Continuous {
                duration: Duration::EndOfTurn,
                changes,
                on: Recipient::Target(0),
            });
            *then = vec![grant];
            // Scoped wrong lowering (CR 702.165a): no grant is made.
            if crate::toggle::on("backup-grant-dropped") {
                then.clear();
            }
            // Scoped wrong lowering (CR 702.165): the grant has no end.
            if crate::toggle::on("backup-grant-lasts")
                && let Some(Effect::Continuous(c)) = then.first_mut()
            {
                c.duration = Duration::Indefinite;
            }
            // Scoped wrong lowering (CR 702.165d): the grant is decided on
            // resolution and needs the backup creature still there.
            if crate::toggle::on("backup-grant-needs-source") {
                *then = vec![Effect::If {
                    cond: on_battlefield(),
                    then: std::mem::take(then),
                    otherwise: Vec::new(),
                }];
            }
        }
        _ => return Err("Backup::template".into()),
    }
    Ok(Ability::Triggered { event, body })
}
