//! Whether a token that left was attacking (CR 603.10a, 608.2h, 508.4): a
//! leaves-the-battlefield trigger of creature tokens its controller controls
//! whose body asks whether the object was attacking lowers to
//! `Cond::EventSubjectIs(Filter::Attacking)`, read from the object as the event
//! names it; the shape is the release's own JSON of Oracle id 0f93d88c. A
//! test of the source on the same look-back trigger keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;
use gx_ir::flow::Cond;

const LEAVES: &str = r#"{"Object":{"event":"LeavesBattlefield","objects":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"kind":"Token"}],"kind":"AllOf"}}}"#;

const DRAW: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}"#;

const DRAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"LoseLife"},"result":4294967294},"kind":"Effect"}"#;

/// "If it was attacking" over the event's object, or over the source.
fn cond(object: &str) -> String {
    format!(
        r#"{{"args":{{"filter":{{"kind":"Attacking"}},"object":{{"kind":"{object}"}}}},"kind":"ObjectMatches"}}"#
    )
}

fn creature(object: &str) -> String {
    let body = format!(
        r#"{{"args":{{"condition":{},"otherwise":{{"instructions":[{DRAIN}]}},"then":{{"instructions":[{DRAW}]}}}},"kind":"If"}}"#,
        cond(object)
    );
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}},"event":{LEAVES},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":[3,3],"subtypes":["Orc"],"supertypes":[]}}}}"#
    )
}

fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("departed_attacker: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let f = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Warband Chief".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &f))
}

/// CR 603.10a, 608.2h: the trigger lowers to a draw if the event's object was
/// attacking, else each opponent loses 1 life.
#[test]
fn a_leaving_token_trigger_tests_the_event_object_attacking() {
    let Some(r) = judge(&creature("EventSubject")) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    let [Effect::If { cond, then, otherwise }] = body.effects.as_slice() else {
        panic!("one conditional: {:?}", body.effects);
    };
    assert_eq!(*cond, Cond::EventSubjectIs(Filter::Attacking));
    assert!(matches!(then.as_slice(), [Effect::Draw(..)]), "{then:?}");
    assert!(matches!(otherwise.as_slice(), [Effect::LoseLife(..)]), "{otherwise:?}");
}

/// CR 608.2h: the same question over the source is asked in the body, of the source as it last existed.
#[test]
fn the_source_attacking_on_a_leaves_trigger_is_asked_in_the_body() {
    let Some(r) = judge(&creature("Source")) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    let [Effect::If { cond, .. }] = body.effects.as_slice() else {
        panic!("one conditional: {:?}", body.effects);
    };
    assert_eq!(*cond, Cond::Is(gx_ir::filter::ObjRef::Source, Filter::Attacking));
}
