//! Bargain (CR 702.166a): an optional additional cost to cast the spell, the
//! sacrifice of one artifact, enchantment or token. The spell is "bargained"
//! when it was paid. One printed ability lowers to the cost record in the
//! kicker family's shape (`Casting::KickerCost`), whose bits "if this spell
//! was bargained" reads back as `Cond::Kicked` (`flow`). A face that prints a
//! kicker beside it shares those bits and refuses `engine:mechanic Bargain`.
//! The wrong compile (`cr_keywords_4`) takes any permanent for the cost.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};

/// Refuses a face that prints bargain, teamwork or an optional additional cost with no name beside
/// another keyword that holds kick bits, or two of them, so the bits never mean two things on one face.
pub fn check_face(abs: &[Value]) -> Result<(), Refusal> {
    let name = |a: &Value| {
        let mut a = a;
        while kind(a) == Some("WithPresentation") {
            a = args(a).get("ability")?;
        }
        let x = args(a);
        match kind(a)? {
            "Mechanic" => x.get("mechanic").and_then(Value::str).map(str::to_owned),
            "CostBranch" => x.get("keyword").and_then(Value::str).map(str::to_owned),
            "Casting" => (x.get("AdditionalCost"))
                .and_then(crate::lower::casting::optional_part)
                .or_else(|| crate::lower::casting::paid_less_once(a))
                .map(|_| "AdditionalCost".to_owned()),
            _ => None,
        }
    };
    let names: Vec<String> = abs.iter().filter_map(name).collect();
    let holds = |n: &String| {
        matches!(
            n.as_str(),
            "Kicker" | "Multikicker" | "Entwine" | "Buyback" | "Squad" | "Offspring" | "Casualty"
        )
    };
    let own = |n: &&String| matches!(n.as_str(), "Bargain" | "Teamwork" | "AdditionalCost");
    let mut mine = names.iter().filter(own);
    if let Some(first) = mine.next()
        && (mine.next().is_some() || names.iter().any(holds))
    {
        return Err(format!("engine:mechanic {first}"));
    }
    Ok(())
}

/// The ability a printed bargain ability `a` lowers to, or `None` when `a` is
/// not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Bargain") {
        return None;
    }
    Some(
        if null(x.get("amount")) && null(x.get("cost")) && null(x.get("filter")) {
            Ok(vec![Ability::Casting(Box::new(Casting::KickerCost(
                Box::new(Cost {
                    parts: vec![CostPart::Sacrifice {
                        set: ObjSet::Zone {
                            zone: Zone::Battlefield,
                            players: None,
                            filter: victim(),
                        },
                        count: 1,
                    }],
                }),
            )))])
        } else {
            Err("engine:mechanic Bargain".to_owned())
        },
    )
}

/// What the cost may sacrifice.
fn victim() -> Filter {
    if toggle::on("bargain-any-permanent") {
        return Filter::Permanent;
    }
    Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Enchantment),
        Filter::Token,
    ])
}

/// The intervening condition `k` of a triggered ability (CR 603.4): one that
/// asks "was bargained" is linked to the face's one bargain (CR 702.166c), so
/// the trigger exists only for a bargained permanent. The wrong compile
/// (`cr_keywords_4`) drops the test, so the trigger fires for any entry.
pub(crate) fn linked(k: gx_ir::flow::Cond) -> gx_ir::flow::Cond {
    if k == gx_ir::flow::Cond::Kicked && toggle::on("bargained-trigger-unlinked") {
        return gx_ir::flow::Cond::All(Vec::new());
    }
    k
}
