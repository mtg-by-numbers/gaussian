//! Lowering "activate only if you control N or more <permanents> with the
//! same name" (`LargestSharedGroup` over `Names`, CR 602.5b, 201.2) onto
//! `ActCond::SharedName`, and the refusals; and the same shape through the
//! census path (`lower::judge`), whose kind walk must count the lane's kinds
//! as lowered. The samples are written by hand in the parser's shape: no card
//! text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, ActCond};
use gx_front::ir::filter::{CardType, Filter};
use gx_front::json::{Value as J, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// The activated ability with `condition` as its activation limit.
fn activated(condition: &str) -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    )
}

fn lower(condition: &str) -> Result<Option<ActCond>, String> {
    let s = activated(condition);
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

/// Any other property, comparison or count refuses by name.
#[test]
fn another_property_or_count_refuses() {
    for (c, why) in [
        (shared("Types", "GreaterOrEqual", 3), "shape:largest shared group"),
        (shared("Names", "Equal", 3), "shape:activation limits"),
        (shared("Names", "GreaterOrEqual", 0), "shape:activation limits"),
        (shared("Names", "GreaterOrEqual", 300), "shape:activation limits"),
    ] {
        assert_eq!(lower(&c), Err(why.to_owned()), "{c}");
    }
}

/// The census verdict of an artifact face holding `ability`, or `None` with
/// no release.
fn judge(ability: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("shared_name: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let card = format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    );
    let f = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Atlas".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(card.as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &f))
}

/// CR 602.5b, 201.2: the census path lowers the shared-name limit too; its
/// kind walk counts `Expr::LargestSharedGroup` and `DistinctProperty::Names`
/// as lowered, so the face is not refused by those kind names.
#[test]
fn the_census_lowers_a_shared_name_limit() {
    let Some(r) = judge(&activated(&shared("Names", "GreaterOrEqual", 3))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let Ability::Activated { limits, .. } = &l.card.abilities[0] else {
        panic!("not an activated ability: {:?}", l.card.abilities[0]);
    };
    assert!(matches!(
        limits.cond,
        Some(ActCond::SharedName { n: 3, .. })
    ));
}

/// Another property keeps the lane's own refusal on the census path.
#[test]
fn the_census_keeps_another_propertys_refusal() {
    let Some(r) = judge(&activated(&shared("Types", "GreaterOrEqual", 3))) else {
        return;
    };
    let e = r.expect_err("another property must refuse");
    assert!(
        e.iter()
            .any(|k| k.contains("activation limits") || k.starts_with("DistinctProperty::")),
        "{e:?}"
    );
}
