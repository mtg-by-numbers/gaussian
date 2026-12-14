//! The imprint creature's conditional static (CR 607.2a, 611.3a, 613.4b,
//! 613.1d): "as long as a card exiled with this is a creature card" with the
//! power, toughness and creature types of the last creature card exiled with
//! it lowers to `LinkedCreatureCard(0)` + `SetPtFromLinked(0)` +
//! `AddTypesFromLinked(0)`; any other arrangement of it refuses by name.
//! Invented stand-in body; no card text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::statics::{Scope, StaticCond};

const LINKED: &str = r#"{"kind":"LastLinkedExile","args":{"filter":{"kind":"CardType","args":"Creature"},"source":{"kind":"Source"}}}"#;

fn prop(name: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","object":{LINKED},"property":"{name}"}}}}"#
    )
}

/// The conditional static with its power change, toughness change and the
/// types change spelled `types`.
fn conditional(types: &str) -> String {
    let (p, t) = (prop("Power"), prop("Toughness"));
    format!(
        r#"{{"kind":"Conditional","args":{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ExiledWith","args":{{"kind":"Source"}}}}]}},"kind":"Card","scope":{{"Shared":"Exile"}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"Greater","value":{{"kind":"Constant","args":0}}}}}}}}}},"otherwise":[],"then":[{{"kind":"Static","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{{"kind":"SetBasePowerToughness","args":{{"power":{p},"toughness":null}}}},{{"kind":"SetBasePowerToughness","args":{{"power":null,"toughness":{t}}}}},{types}],"kind":"Ordinary"}}}}]}}}}"#
    )
}

fn types(mode: &str, object: &str) -> String {
    format!(r#"{{"kind":"CreatureTypesOf","args":{{"mode":"{mode}","object":{object}}}}}"#)
}

fn face(ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Artifact","Creature"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":6}}],"power_toughness":[2,4]}},"abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Mimic".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

#[test]
fn the_imprint_static_lowers_to_the_linked_changes() {
    let card = lower::lower(&face(&conditional(&types("Add", LINKED)))).expect("lowers");
    let Ability::Static(s) = &card.abilities[0] else {
        panic!("expected a static: {:?}", card.abilities);
    };
    assert_eq!(s.scope, Scope::This);
    assert_eq!(s.cond, Some(StaticCond::LinkedCreatureCard(0)));
    assert_eq!(
        s.changes,
        vec![Change::SetPtFromLinked(0), Change::AddTypesFromLinked(0)]
    );
}

#[test]
fn another_mode_refuses() {
    let r = lower::lower(&face(&conditional(&types("Remove", LINKED)))).expect_err("refuses");
    assert_eq!(r, "shape:linked creature static");
}

#[test]
fn another_earlier_object_refuses() {
    let other = r#"{"kind":"LastLinkedExile","args":{"filter":{"kind":"CardType","args":"Land"},"source":{"kind":"Source"}}}"#;
    let r = lower::lower(&face(&conditional(&types("Add", other)))).expect_err("refuses");
    assert_eq!(r, "shape:linked creature static");
}

/// The kinds are exempt only inside the one ability: a card with the types
/// change outside it keeps the refusal.
#[test]
fn the_kind_is_not_lowered_elsewhere() {
    let loose = format!(
        r#"{{"kind":"Static","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{}],"kind":"Ordinary"}}}}"#,
        types("Add", LINKED)
    );
    assert!(lower::lower(&face(&loose)).is_err());
}
