//! Lowering "activate only if you control N or more <permanents> with the
//! same name" (`LargestSharedGroup` over `Names`, CR 602.5b, 201.2) onto
//! `ActCond::SharedName`, and the refusals. The samples are written by hand
//! in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond};
use gx_front::ir::filter::{CardType, Filter};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

fn lower(condition: &str) -> Result<Option<ActCond>, String> {
    let s = format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    );
    let j: J = parse(s.as_bytes()).expect("sample JSON parses");
    match ability::ability(&j)? {
        Ability::Activated { limits, .. } => Ok(limits.cond),
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

/// The release's shape, with `prop` and `cmp` and `n` as parameters.
fn shared(prop: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"LargestSharedGroup","args":{{"objects":{{"kind":"Zone","args":{{
        "filter":{{"kind":"AllOf","args":[
            {{"kind":"CardType","args":"Land"}},
            {{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}
        ]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}},"property":"{prop}"}}}},
        "test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// Three or more lands with one name: a `SharedName` with the controller leaf
/// removed and the one-element `AllOf` unwrapped.
#[test]
fn a_shared_name_condition_lowers_to_its_count_and_filter() {
    let want = ActCond::SharedName {
        n: 3,
        filter: Filter::Type(CardType::Land),
    };
    assert_eq!(lower(&shared("Names", "GreaterOrEqual", 3)), Ok(Some(want)));
}

/// Any other property, comparison or count refuses `shape:activation limits`.
#[test]
fn another_property_or_count_refuses() {
    for c in [
        shared("Types", "GreaterOrEqual", 3),
        shared("Names", "Equal", 3),
        shared("Names", "GreaterOrEqual", 0),
        shared("Names", "GreaterOrEqual", 300),
    ] {
        assert_eq!(lower(&c), Err("shape:activation limits".to_owned()), "{c}");
    }
}
