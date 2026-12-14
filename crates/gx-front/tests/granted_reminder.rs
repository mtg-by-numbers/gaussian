//! A granted keyword carrying reminder text lowers like the bare keyword
//! (CR 702.1, 613.1f): `judge` never passes a face that `lower` then refuses.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::keyword::Keyword;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const SCHEMA: &[u8] = br#"{"schema":{"types":{
    "Ability":{"Enum":{"adjacent":true,"variants":[
        ["Static",{"Named":[
            ["kind",{"Named":"StaticKind"}],
            ["affected",{"Named":"EffectSubjects"}],
            ["changes",{"Vec":{"Named":"Change"}}]]}]]}},
    "StaticKind":{"Enum":{"adjacent":false,"variants":[["Ordinary","Unit"]]}},
    "EffectSubjects":{"Enum":{"adjacent":false,"variants":[
        ["Objects",{"Tuple":[{"Named":"ObjectSet"}]}]]}},
    "ObjectSet":{"Enum":{"adjacent":true,"variants":[
        ["One",{"Tuple":[{"Named":"ObjectRef"}]}]]}},
    "ObjectRef":{"Enum":{"adjacent":true,"variants":[["Source","Unit"]]}},
    "Change":{"Enum":{"adjacent":true,"variants":[
        ["GrantKeyword",{"Tuple":[{"Named":"Keyword"}]}]]}},
    "Keyword":{"Enum":{"adjacent":true,"variants":[
        ["Flying","Unit"],
        ["WithReminder",{"Named":[["keyword",{"Named":"Keyword"}]]}]]}}
}}}"#;

fn face(grant: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":["Aura"],"mana_cost":[{{"Color":"Green"}}]}},
        "abilities":[{{"kind":"Static","args":{{"kind":"Ordinary",
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"GrantKeyword","args":{grant}}}]}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("card json"),
    }
}

fn grants(grant: &str) -> Vec<Change> {
    let raw = json::parse(SCHEMA).expect("schema parses");
    let schema = Schema::new(&raw).expect("schema");
    let f = face(grant);
    let lowered = lower::judge(&schema, &f).expect("judge passes and lower succeeds");
    let card = lowered.card;
    assert_eq!(lower::lower(&f).expect("lower"), card);
    match &card.abilities[..] {
        [Ability::Static(s)] => s.changes.clone(),
        other => panic!("expected one static, got {other:?}"),
    }
}

#[test]
fn a_granted_keyword_with_reminder_lowers_to_the_keyword() {
    let bare = grants(r#"{"kind":"Flying"}"#);
    let with = grants(r#"{"kind":"WithReminder","args":{"keyword":{"kind":"Flying"}}}"#);
    assert_eq!(bare, vec![Change::GrantKeyword(Keyword::Flying)]);
    assert_eq!(with, bare);
}
