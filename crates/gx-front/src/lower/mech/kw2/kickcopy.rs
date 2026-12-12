//! The token-copy keywords that read back an optional additional cost: squad
//! (CR 702.157a), and offspring (CR 702.175a) once the program serves a compiled
//! card's copy exceptions (offspring's copy is 1/1; it stays refused
//! `engine:mechanic Offspring` until then). Each prints "[keyword] [cost]": "You
//! may pay an additional [cost] as you cast this spell", and "When this
//! permanent enters, if its [keyword] cost was paid, create [N] token copies of
//! it". One printed ability lowers to the optional cost, in the kicker family's
//! shape, and one enters trigger whose intervening "if" reads the permanent's
//! own kick bits (CR 607.2: the trigger is linked to the cost paid for that
//! spell). A token copy, or a permanent put onto the battlefield without being
//! cast, was never cast, so it reads zero and makes nothing.
//!
//! These records share kicker's bits (`cast_flags` 0 to 9, CR 702.33d), but a
//! spell that paid one is not a kicked spell: a face that prints one of them
//! beside kicker, multikicker, entwine, buyback or the other one is refused
//! ([`check_face`]), so the bits never mean two things on one face. Only a
//! mana cost lowers; any other cost, an amount or a filter refuses
//! `engine:mechanic <name>`.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::casting::Casting;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::tokens::{CopyExcept, CopyTokens};
use gx_ir::value::Value as Num;

/// The printed keyword at the head of the ability `a` (through its
/// presentation wrapper): a mechanic's name, or a cost branch's keyword.
fn name(a: &Value) -> Option<&str> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    match kind(a)? {
        "Mechanic" => x.get("mechanic").and_then(Value::str),
        "CostBranch" => x.get("keyword").and_then(Value::str),
        _ => None,
    }
}

/// CR 702.175a, 702.157a, 702.33d: refuses a face that prints offspring or
/// squad beside any other keyword that holds kick bits, or both of them.
pub fn check_face(abs: &[Value]) -> Result<(), Refusal> {
    let names: Vec<&str> = abs.iter().filter_map(name).collect();
    let own = |n: &str| matches!(n, "Offspring" | "Squad");
    let Some(&first) = names.iter().find(|n| own(n)) else {
        return Ok(());
    };
    let holds_kicks = |n: &str| matches!(n, "Kicker" | "Multikicker" | "Entwine" | "Buyback");
    let owns = names.iter().filter(|n| own(n)).count();
    if owns > 1 || names.iter().any(|n| holds_kicks(n)) {
        return Err(format!("engine:mechanic {first}"));
    }
    Ok(())
}

/// The abilities of the printed mechanic `a` named `keyword`: the casting
/// record of its cost (`multi` for squad's repeatable one) and the enters
/// trigger that makes `count` token copies of the source with `except`, or
/// `None` when `a` is not that mechanic.
pub fn abilities(
    a: &Value,
    keyword: &str,
    multi: bool,
    count: Num,
    except: CopyExcept,
) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some(keyword) {
        return None;
    }
    let refused = || format!("engine:mechanic {keyword}");
    if !null(x.get("amount")) || !null(x.get("filter")) || null(x.get("cost")) {
        return Some(Err(refused()));
    }
    Some(match crate::lower::kicker_branch::kicker(x) {
        Ok(Casting::Kicker(p)) => {
            let cost = if multi {
                Casting::Multikicker(p)
            } else {
                Casting::Kicker(p)
            };
            Ok(vec![
                Ability::Casting(Box::new(cost)),
                enters(count, except),
            ])
        }
        _ => Err(refused()),
    })
}

/// "When this permanent enters, if its cost was paid, create `count` token
/// copies of it" (CR 603.4, 707.2).
fn enters(count: Num, except: CopyExcept) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::Intervening(Cond::Kicked),
                Effect::CreateTokenCopies(Box::new(CopyTokens {
                    count,
                    who: PlayerRef::You,
                    of: ObjRef::Source,
                    except,
                    tapped: false,
                })),
            ],
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mech(name: &str) -> String {
        format!(
            r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","amount":null,"filter":null,"cost":null}}}}"#
        )
    }

    fn face(names: &[&str]) -> Vec<Value> {
        let list = names.iter().map(|n| mech(n)).collect::<Vec<_>>().join(",");
        let v = crate::json::parse(format!("[{list}]").as_bytes()).expect("json");
        v.arr().expect("array").to_vec()
    }

    /// CR 702.33d: squad beside kicker, multikicker, buyback, entwine or a
    /// second squad is refused; alone, or beside other keywords, it is not.
    #[test]
    fn a_squad_face_with_another_kick_keyword_refuses() {
        assert!(check_face(&face(&["Squad", "Flying"])).is_ok());
        assert!(check_face(&face(&["Flying"])).is_ok());
        for other in ["Kicker", "Multikicker", "Buyback", "Entwine", "Squad"] {
            let e = check_face(&face(&[other, "Squad"])).expect_err(other);
            assert_eq!(e, "engine:mechanic Squad");
        }
    }
}
