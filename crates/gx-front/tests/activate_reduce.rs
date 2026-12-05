//! Lowering an activated ability's "this ability costs {1} less to activate
//! for each ..." (`limits.modifiers`, CR 601.2f, 118.7) onto
//! `gx_ir::cost::CostPart::ReduceGenericEach`, through `lower::judge` (the
//! census path) over the pinned release's schema. The face JSON has the
//! release's shape for such a card; no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::{CostPart, ManaCost};
use gx_front::ir::filter::{CardType, Filter, ObjRef};
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The amount: each artifact the activator controls other than the source.
const ARTIFACT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
        {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// The same amount counted for an opponent.
const OPPONENT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

const MULTIPLY: &str = r#"{"kind":"Multiply","args":[{"kind":"Constant","args":2},{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}]}"#;

/// One modifier, with `amount` and `color`, and one or two reductions.
fn modifiers(amount: &str, color: &str, condition: &str, twice: bool) -> String {
    let one = format!(r#"{{"amount":{amount},"color":{color}}}"#);
    let reductions = if twice {
        format!("[{one},{one}]")
    } else {
        format!("[{one}]")
    };
    format!(
        r#"[{{"kind":"ActivationRule","args":{{"Cost":{{"condition":{condition},
            "modifier":{{"Reduce":{{"reductions":{reductions},"spill_into_generic":true}}}}}}}}}}]"#
    )
}

/// The `{5}{U},{T}: gain 1 life` face whose limits carry `mods`.
fn face(mods: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json(&format!(
            r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
                "mana_cost":[{{"Generic":2}},{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
              "name":"Test","schema_version":235,
              "abilities":[{{"kind":"Activated","args":{{"origin":"Ordinary",
                "announcement":{{"modes":null,"targets":[]}},
                "cost":{{"parts":[{{"Mana":[{{"Generic":5}},{{"Color":"Blue"}}]}},"TapSymbol"]}},
                "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
                "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},"result":4294967295}}}}]}}}}}}]}}"#
        )),
    }
}

/// What `judge` says about the face: its cost parts, or the refusal names;
/// `None` (a printed SKIP) with no release, as `default_dir` allows (it panics
/// instead when CI requires one).
fn judged(mods: &str) -> Option<Result<Vec<CostPart>, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(
        lower::judge(&schema, &face(mods)).map(|l| match &l.card.abilities[..] {
            [Ability::Activated { cost, .. }] => cost.parts.clone(),
            other => panic!("expected one activated ability, got {other:?}"),
        }),
    )
}

/// The release's modifier lowers to one `ReduceGenericEach` part, pushed after
/// the printed parts, with the controller leaf removed.
#[test]
fn a_reduction_modifier_lowers_to_a_reduce_generic_each_part() {
    let Some(got) = judged(&modifiers(ARTIFACT, "null", "null", false)) else {
        return;
    };
    let got = got.expect("lowers");
    let want = CostPart::ReduceGenericEach {
        per: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
    };
    assert_eq!(got.len(), 3, "mana, tap, and the reduction last");
    assert!(matches!(&got[0], CostPart::Mana(m) if *m == ManaCost {
        pips: [0, 1, 0, 0, 0, 0],
        generic: 5,
        ..ManaCost::default()
    }));
    assert_eq!(got[1], CostPart::Tap);
    assert_eq!(got[2], want);
}

/// A modifier with no controller leaf, another controller, a colour, two
/// reductions, or the multiply shape the release never writes for a reduction
/// refuses `shape:activation cost modifier`.
#[test]
fn an_unsupported_modifier_refuses() {
    let no_controller = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"CardType","args":"Artifact"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;
    for m in [
        modifiers(OPPONENT, "null", "null", false),
        modifiers(no_controller, "null", "null", false),
        modifiers(ARTIFACT, "\"Blue\"", "null", false),
        modifiers(ARTIFACT, "null", "null", true),
        modifiers(MULTIPLY, "null", "null", false),
    ] {
        let Some(got) = judged(&m) else { return };
        let got = got.expect_err("refuses");
        assert!(
            got.contains(&"shape:activation cost modifier".to_owned()),
            "{got:?}"
        );
    }
}

/// A modifier with a condition is a later round's shape and refuses by name.
#[test]
fn a_conditional_reduction_refuses_by_name() {
    let condition = r#"{"kind":"Compare","args":{}}"#;
    let Some(got) = judged(&modifiers(ARTIFACT, "null", condition, false)) else {
        return;
    };
    let got = got.expect_err("refuses");
    assert!(
        got.contains(&"shape:conditional activation reduction".to_owned()),
        "{got:?}"
    );
}
