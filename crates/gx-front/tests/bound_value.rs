//! Lowering for `Operation::BindValue` and `Expr::BoundValue` (CR 608.2h):
//! a computed number is bound once when its instruction runs and read by later
//! effects in the same body.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, filter};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn bind_value_and_bound_value_lower() {
    let body = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":0,"operation":{"kind":"BindValue","args":{
                "value":{"kind":"CountObjects","args":{"kind":"Zone","args":{
                    "kind":"Permanent","scope":{"Shared":"Battlefield"},
                    "filter":{"kind":"AllOf","args":[
                        {"kind":"Subtype","args":"Swamp"},
                        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
                    ]}
                }}}
            }}}},
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{
                "amount":{"kind":"BoundValue","args":0},
                "players":{"kind":"One","args":{"kind":"AbilityController"}}
            }}}},
            {"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"LoseLife","args":{
                "amount":{"kind":"BoundValue","args":0},
                "players":{"kind":"One","args":{"kind":"AbilityController"}}
            }}}}
        ]}"#,
    );
    let b = ability::body(Some(&body), Vec::new()).expect("BindValue body lowers");
    let swamps = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Subtype("Swamp".into()),
                Filter::Controller(Relation::You),
            ]),
        ]),
    };
    assert_eq!(
        b.effects,
        vec![
            Effect::BindValue(0, Num::Count(Box::new(swamps))),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Bound(0)),
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), Num::Bound(0)),
        ]
    );
    assert_eq!(
        filter::number(&json(r#"{"kind":"BoundValue","args":0}"#)),
        Ok(Num::Bound(0))
    );
    assert_eq!(
        filter::number(&json(r#"{"kind":"BoundValue","args":-1}"#)),
        Err("shape:bound value id".into())
    );
}
