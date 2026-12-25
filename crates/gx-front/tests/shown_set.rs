//! `gx_front::lower::lanes::shown_set` over a zone (CR 608.2c, 608.2i): a filter on what an
//! object is counts the objects of the zone, and one on what happened keeps its refusal, for
//! the objects that left the zone since are meant too. Hand-written samples in the parser's
//! shape.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::json::{self, Value};
use gx_front::lower::{Refusal, ability};

/// Not white.
const NOT_WHITE: &str = r#"{"kind":"Not","args":{"kind":"Color","args":"White"}}"#;
/// Attacked this turn.
const ATTACKED: &str = r#"{"kind":"Condition","args":{"kind":"Compare","args":{
    "left":{"kind":"EventHistory","args":{"event":{"Object":{"event":"Attacks",
        "objects":{"kind":"SameObject","args":{"kind":"Candidate"}}}},
        "measure":"Occurrences","window":"ThisTurn"}},
    "test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}}"#;

/// "You gain life equal to the number of creatures on the battlefield that pass `f`."
fn gain_for_each(f: &str) -> Result<Ability, Refusal> {
    let text = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{}},"body":{{"instructions":[{{"kind":"Effect","args":{{
            "result":4294967295,"operation":{{"kind":"GainLife","args":{{
                "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
                "amount":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{f},
                    "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"CardType","args":"Creature"}},
                        "kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}}}}}}}}}}}}}]}}}}}}"#
    );
    let v: Value = json::parse(text.as_bytes()).expect("sample JSON parses");
    ability::ability(&v)
}

/// CR 608.2c: what an object is, alone or in a list.
#[test]
fn a_filter_on_what_an_object_is_lowers() {
    let list = format!(r#"{{"kind":"AllOf","args":[{NOT_WHITE},{{"kind":"Subtype","args":"Elf"}}]}}"#);
    for f in [NOT_WHITE, list.as_str()] {
        let got = gain_for_each(f);
        assert!(got.is_ok(), "{f}: {got:?}");
    }
}

/// CR 508.1a, 608.2i: creatures that attacked and are gone attacked all the same.
#[test]
fn a_filter_on_what_happened_keeps_its_refusal() {
    let list = format!(r#"{{"kind":"AllOf","args":[{NOT_WHITE},{ATTACKED}]}}"#);
    let not = format!(r#"{{"kind":"Not","args":{ATTACKED}}}"#);
    for f in [ATTACKED, list.as_str(), not.as_str()] {
        let got = gain_for_each(f);
        assert!(got.is_err(), "{f}: {got:?}");
    }
}
