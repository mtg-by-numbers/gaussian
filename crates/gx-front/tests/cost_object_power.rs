//! The object an activated ability's cost sacrificed, as the ability's X
//! (CR 400.7j, 608.2h): "{B}, {T}, sacrifice another creature: create X 2/2
//! black Zombie creature tokens, where X is the sacrificed creature's power"
//! lowers its `ObjectProperty` `CurrentOrLastKnown` `Power` of
//! `Query{index: 0, objects: CostObjects{component: [2], payment: Activation,
//! phase: Before, view: Inputs}}` to `Expr::Of(Prop::Power, ObjRef::Paid(2))`,
//! and its cost to a mana pip, `{T}`, then the sacrifice.
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, arith, families, filter};
use gx_ir::arith::Expr;
use gx_ir::cost::CostPart;
use gx_ir::filter::{ObjRef, Prop};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

/// The cost part index is the sacrifice's: part 0 is the mana, part 1 the tap.
const SACRIFICE: u8 = 2;

/// The "sacrifice another creature" filter: creatures not the source.
const ANOTHER_CREATURE: &str = r#"{"args":{"filter":{"args":[
    {"args":"Creature","kind":"CardType"},
    {"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}
],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;

/// "The object that paid cost part `k` of this activated ability", as the
/// release writes it. `phase` and `k` vary.
fn paid_object(k: i32, phase: &str) -> String {
    format!(
        r#"{{"kind":"Query","args":{{"index":0,"objects":{{"kind":"CostObjects","args":{{
            "component":[{k}],"payment":"Activation","phase":"{phase}","view":"Inputs"}}}}}}}}"#
    )
}

/// The `CreateTokens` amount: the sacrificed creature's power.
fn token_count(k: i32, phase: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","property":"Power","object":{}}}}}"#,
        paid_object(k, phase)
    )
}

/// "{B}, {T}, sacrifice another creature".
fn cost() -> String {
    format!(
        r#"{{"parts":[{{"Mana":[{{"Color":"Black"}}]}},"TapSymbol",
        {{"Sacrifice":{{"choose":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"objects":{ANOTHER_CREATURE}}}}}]}}"#
    )
}

/// CR 400.7j: the query over the activation's cost parts is a paid object.
#[test]
fn the_arith_family_registers_the_cost_object_query() {
    for k in [
        "ObjectSet::CostObjects",
        "CostObjectView::Inputs",
        "PaymentRef::Activation",
        "ObjectPhase::Before",
    ] {
        assert!(arith::KINDS.contains(&k), "{k}");
        assert!(families::lowered(k), "{k}");
    }
}

/// CR 400.7j, 608.2h: the sacrificed creature's power is the ability's X, read
/// from the object cost part 2 moved.
#[test]
fn the_sacrificed_creatures_power_lowers() {
    assert_eq!(
        filter::number(&json(&token_count(2, "Before"))),
        Ok(Num::Expr(Box::new(Expr::Of(
            Prop::Power,
            ObjRef::Paid(SACRIFICE)
        ))))
    );
}

/// CR 118.3, 602.2b: the cost is the mana pip, `{T}`, then one sacrifice.
#[test]
fn the_cost_is_mana_tap_then_the_sacrifice() {
    let cost = ability::cost(&json(&cost())).expect("the cost lowers");
    assert_eq!(cost.parts.len(), 3);
    assert!(
        matches!(cost.parts[0], CostPart::Mana(_)),
        "{:?}",
        cost.parts
    );
    assert_eq!(cost.parts[1], CostPart::Tap);
    match &cost.parts[2] {
        CostPart::Sacrifice { count, .. } => assert_eq!(*count, 1),
        other => panic!("not the sacrifice: {other:?}"),
    }
}

/// CR 400.7j: only "before" the cost is paid names what it moved; a query
/// over the parts after payment keeps today's refusal.
#[test]
fn a_query_over_the_parts_after_payment_keeps_its_refusal() {
    assert_eq!(
        refusal(filter::number(&json(&token_count(2, "After")))),
        "Expr::ObjectProperty"
    );
}

/// CR 400.7j: any other `CostObjects` view keeps today's refusal.
#[test]
fn another_cost_object_view_keeps_its_refusal() {
    let paid = r#"{"kind":"Query","args":{"index":0,"objects":{"kind":"CostObjects","args":{"component":[2],"payment":"Activation","phase":"Before","view":"After"}}}}"#;
    assert_eq!(refusal(filter::obj_ref(&json(paid))), "ObjectRef::Query");
}

/// CR 400.7j: `PaymentRef::Casting` and `paid_cast` performed filter test lower.
#[test]
fn casting_paid_object_property_and_performed_filter_lower() {
    use gx_front::lower::{flow, lanes};
    use gx_ir::filter::{CardType, Filter};
    use gx_ir::flow::Cond;
    assert!(
        arith::KINDS.contains(&"PaymentRef::Casting") && families::lowered("PaymentRef::Casting")
    );
    let mv = r#"{"kind":"ObjectProperty","args":{"information":"CurrentOrLastKnown","property":"ManaValue","object":{"kind":"Query","args":{"index":0,"objects":{"kind":"CostObjects","args":{"component":[0],"payment":{"Casting":{"ability":0}},"phase":"Before","view":"Inputs"}}}}}}"#;
    assert_eq!(
        filter::number(&json(mv)),
        Ok(Num::Expr(Box::new(Expr::Of(
            Prop::ManaValue,
            ObjRef::Paid(0)
        ))))
    );
    for (cmp, rhs) in [("Greater", 0), ("GreaterOrEqual", 1)] {
        let cj = format!(
            r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{{"kind":"Not","args":{{"kind":"CardType","args":"Land"}}}},"objects":{{"kind":"CostObjects","args":{{"component":[0],"payment":{{"Casting":{{"ability":0}}}},"phase":"Before","view":"Performed"}}}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{rhs}}}}}}}}}}}"#
        );
        assert_eq!(
            flow::condition(&json(&cj)),
            Ok(Cond::Is(
                ObjRef::Paid(0),
                Filter::Not(Box::new(Filter::Type(CardType::Land)))
            ))
        );
        let sp = format!(
            r#"{{"kind":"Spell","args":{{"body":{{"instructions":[{{"kind":"If","args":{{"condition":{cj},"then":{{"instructions":[]}},"otherwise":{{"instructions":[]}}}}}}]}}}}}}"#
        );
        assert!(lanes::exempt(&json(&sp), "CostObjectView::Performed"));
    }
    let bad = r#"{"kind":"Spell","args":{"body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"amount":{"kind":"CountObjects","args":{"kind":"CostObjects","args":{"component":[0],"payment":{"Casting":{"ability":0}},"phase":"Before","view":"Performed"}}}}}}}]}}}"#;
    assert!(!lanes::exempt(&json(bad), "CostObjectView::Performed"));
}

/// CR 400.7j, 707.2, 707.9b: a token copy of the single card an activation
/// cost exiled (`CostObjects { Activation, After, Performed, [k] }`) lowers to
/// `ObjRef::Paid(k)` and exempts `CostObjectView::Performed`, while a multi-card
/// move or non-copy `Performed` stays refused.
#[test]
fn token_copy_of_performed_paid_object_lowers_and_exempts() {
    use gx_front::lower::lanes;
    use gx_ir::ability::Ability;
    use gx_ir::effect::Effect;
    use gx_ir::filter::{CardType, PlayerRef};

    let performed = r#"{"kind":"Query","args":{"index":0,"objects":{"kind":"CostObjects","args":{"component":[1],"payment":"Activation","phase":"After","view":"Performed"}}}}"#;
    assert_eq!(filter::obj_ref(&json(performed)), Ok(ObjRef::Paid(1)));

    let ability_json = |count: u8, part: u8| {
        format!(
            r#"{{"kind":"Activated","args":{{
                "announcement":{{"modes":null,"targets":[]}},
                "cost":{{"parts":["TapSymbol",{{"Move":{{"destination":{{"Exile":{{"arrival":{{"counters":[],"states":[]}},"visibility":"FaceUp"}}}},"selections":[{{"choose":{{"Exactly":{{"args":{count},"kind":"Constant"}}}},"objects":{{"args":{{"filter":{{"args":"Creature","kind":"CardType"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"zone":"Graveyard"}}}}}},"kind":"Zone"}}}}]}}}}]}},
                "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"tokens":[{{"amount":{{"args":1,"kind":"Constant"}},"recipe":{{"Copy":{{"exceptions":[{{"args":["Artifact"],"kind":"AddCardTypes"}}],"object":{{"kind":"Query","args":{{"index":0,"objects":{{"kind":"CostObjects","args":{{"component":[{part}],"payment":"Activation","phase":"After","view":"Performed"}}}}}}}}}}}},"words":"CreatingEffect"}}]}}}},"result":4294967295}}}}]}},
                "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":true}},
                "origin":"Ordinary"
            }}}}"#
        )
    };

    let ok_ab = json(&ability_json(1, 1));
    assert!(lanes::exempt(&ok_ab, "CostObjectView::Performed"));
    let Ability::Activated { body, .. } =
        ability::ability(&ok_ab).expect("activated copy ability lowers")
    else {
        panic!("expected activated ability");
    };
    let [Effect::CreateTokenCopies(copy)] = body.effects.as_slice() else {
        panic!("expected CreateTokenCopies: {:?}", body.effects);
    };
    assert_eq!(copy.of, ObjRef::Paid(1));
    assert_eq!(copy.who, PlayerRef::You);
    assert_eq!(copy.count, Num::Fixed(1));
    assert_eq!(copy.except.add_types, vec![CardType::Artifact]);

    // Exiling two cards or pointing at the non-move tap part stays refused.
    assert!(!lanes::exempt(
        &json(&ability_json(2, 1)),
        "CostObjectView::Performed"
    ));
    assert!(!lanes::exempt(
        &json(&ability_json(1, 0)),
        "CostObjectView::Performed"
    ));
}
