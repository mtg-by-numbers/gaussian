//! `PutCountersEach` of an object's own number lowers (CR 122.1, 608.2f): power,
//! toughness, mana value or colour count of the affected object is
//! `Effect::AddCountersEach`; any other amount or an `up_to` refuses by shape.
//! What a target was before an earlier instruction moved it to a hand is the
//! target itself for a card in a graveyard, and refuses for any other origin
//! (CR 400.7, 608.2c, 608.2h).

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect, OwnNumber};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// A sorcery with two targets whose only instruction puts `+1/+1` counters on each
/// target, as many as `amount` and with `up_to`.
fn spell(amount: &str, up_to: bool) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":1}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[
        {{"chooser":null,"constraints":[],"count":{{"UpTo":{{"args":2,"kind":"Constant"}}}},
        "distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":
        {{"kind":"PutCountersEach","args":{{"amount":{amount},"kind":{{"PowerToughness":[1,1]}},
        "objects":{{"args":0,"kind":"Targets"}},"up_to":{up_to}}}}}}}}}]}}}}}}]}}"#
    )
}

fn own(property: &str) -> String {
    format!(
        r#"{{"args":{{"information":"CurrentOrLastKnown","object":{{"kind":"Affected"}},"property":"{property}"}},"kind":"ObjectProperty"}}"#
    )
}

fn effects(sample: &str) -> Vec<Effect> {
    let card = lower::lower(&face_rec(sample)).expect("the sample lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell: {:?}", card.abilities);
    };
    body.effects.clone()
}

/// CR 122.1, 608.2f: each of the four properties lowers.
#[test]
fn each_property_lowers() {
    for (name, prop) in [
        ("Power", Prop::Power),
        ("Toughness", Prop::Toughness),
        ("ManaValue", Prop::ManaValue),
        ("ColorCount", Prop::ColorCount),
    ] {
        let got = effects(&spell(&own(name), false));
        let [Effect::AddCountersEach { on, counter, count }] = got.as_slice() else {
            panic!("one AddCountersEach for {name}");
        };
        assert_eq!(*on, ObjSet::Union(vec![ObjSet::One(ObjRef::Target(0)), ObjSet::One(ObjRef::Target(1))]));
        assert_eq!((*counter, *count), (Counter::PlusOne, OwnNumber::Prop(prop)), "{name}");
    }
}

/// Any other amount, and "up to", stay refused by name.
#[test]
fn other_amounts_refuse() {
    let constant = r#"{"kind":"Constant","args":2}"#;
    assert_eq!(
        lower::lower(&face_rec(&spell(constant, false))).unwrap_err(),
        "shape:counters each amount"
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&own("Power"), true))).unwrap_err(),
        "shape:counters each amount"
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&own("Loyalty"), false))).unwrap_err(),
        "shape:counters each amount"
    );
}

/// A sorcery that moves its one target, of `object` kind in `zone`, to its
/// owner's hand, then draws a card if it had five colours before it moved.
fn returned(object: &str, zones: &str) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":1}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[
        {{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
        "distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},
        "kind":{{"Object":{{"kind":"{object}","zones":{zones}}}}},"players":null,"slot":0}}]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":0,"operation":
        {{"kind":"Move","args":{{"destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},
        "objects":{{"args":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},"kind":"One"}},
        "qualifiers":[]}}}}}}}},
        {{"kind":"If","args":{{"condition":{{"kind":"ObjectMatches","args":{{
        "filter":{{"args":{{"property":"ColorCount","test":{{"args":{{"comparison":"Equal",
        "value":{{"args":5,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Property"}},
        "object":{{"args":{{"index":0,"phase":"Before","result":0}},"kind":"Result"}}}}}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{{"kind":"Effect","args":{{
        "result":4294967295,"operation":{{"kind":"Draw","args":{{
        "amount":{{"args":1,"kind":"Constant"}},
        "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}}}}}}}}]}}}}}}]}}}}}}]}}"#
    )
}

/// CR 608.2c: a card keeps its characteristics from a graveyard to a hand, so
/// the five-colour test reads the target itself.
#[test]
fn a_card_returned_from_a_graveyard_is_read_as_the_target() {
    let got = effects(&returned("Card", r#"["Graveyard"]"#));
    let of_target = Num::Expr(Box::new(Expr::Of(Prop::ColorCount, ObjRef::Target(0))));
    let Some(Effect::If { cond: Cond::Compare(n, cmp, five), .. }) = got.get(1) else {
        panic!("a move and a test: {got:?}");
    };
    assert_eq!((n, *cmp, five), (&of_target, Cmp::Eq, &Num::Fixed(5)));
}

/// CR 400.7, 608.2h: a permanent may have had other colours than its card, so a
/// target in any zone but a graveyard is asked by a filter, which tests it as it last existed there
/// (`scenarios/608/a-real-destroyed-creature-that-was-white-no-more-costs-nobody`), and is never counted
/// as the card it is now.
#[test]
fn an_object_returned_from_elsewhere_is_tested_as_it_last_existed() {
    for (object, zones) in [
        ("Permanent", r#"["Battlefield"]"#),
        ("Card", r#"["Exile"]"#),
    ] {
        let got = effects(&returned(object, zones));
        let Some(Effect::If { cond: Cond::Is(ObjRef::Target(0), Filter::AllOf(five)), .. }) = got.get(1)
        else {
            panic!("a move and a test of all five colours: {got:?}");
        };
        assert!(five.len() == 5 && five.iter().all(|f| matches!(f, Filter::Colour(_))), "{zones}: {five:?}");
    }
}
