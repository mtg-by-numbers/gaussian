//! A trigger's event object tested against a filter in its body (CR 603.2,
//! 608.2h): `ObjectMatches { object: EventSubject, filter }` lowers to
//! `Cond::EventSubjectIs(filter)` inside a landfall-shaped trigger, through
//! `lower::judge` (the census path the probe and bench take). The shape is
//! the release's own JSON for Oracle id 473da1b6; any other place the
//! reference appears keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;
use gx_ir::flow::Cond;

/// The landfall event: a land its controller controls enters.
const LANDFALL: &str = r#"{"Player":{"event":"EntersUnderControl","objects":{"args":[{"args":"Land","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"players":{"kind":"All"}}}"#;

/// The release's condition: the event's object is a Plains.
const IS_PLAINS: &str = r#"{"args":{"filter":{"args":"Plains","kind":"Subtype"},"object":{"kind":"EventSubject"}},"kind":"ObjectMatches"}"#;

const MOVE_TO_HAND: &str = r#"{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"}"#;

const MOVE_TO_FIELD: &str = r#"{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"}"#;

const TARGET: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":[{"args":"Artifact","kind":"CardType"},{"args":"Creature","kind":"CardType"}],"kind":"AnyOf"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}"#;

fn effect(op: &str, result: u32) -> String {
    format!(r#"{{"args":{{"operation":{op},"result":{result}}},"kind":"Effect"}}"#)
}

fn optional(inner: &str) -> String {
    format!(
        r#"{{"args":{{"body":{{"instructions":[{inner}]}},"decider":{{"kind":"AbilityController"}}}},"kind":"Optional"}}"#
    )
}

/// The release's body: if the event's object is a Plains, choose hand or
/// battlefield; else may return to hand.
fn body(cond: &str) -> String {
    let choose = format!(
        r#"{{"args":{{"decider":{{"kind":"AbilityController"}},"offered":null,"options":[{{"instructions":[{}]}},{{"instructions":[{}]}}]}},"kind":"ChooseOne"}}"#,
        effect(MOVE_TO_HAND, 4294967295),
        effect(MOVE_TO_FIELD, 4294967294)
    );
    format!(
        r#"{{"args":{{"condition":{cond},"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        optional(&effect(MOVE_TO_HAND, 4294967293)),
        optional(&choose)
    )
}

fn triggered(body: &str) -> String {
    format!(
        r#"{{"args":{{"ability":{{"args":{{"announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{{"instructions":[{body}]}},"event":{LANDFALL},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}},"label":"Landfall","reminder":false}},"kind":"WithPresentation"}}"#
    )
}

fn activated(body: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{{"instructions":[{body}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}}"#
    )
}

fn creature(ability: &str) -> String {
    format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":5}},{{"Color":"White"}},{{"Color":"White"}}],"power_toughness":[4,4],"subtypes":["Angel"],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Landfall Angel".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("event_subject_cond: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

fn conds(es: &[Effect], out: &mut Vec<Cond>) {
    for e in es {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                out.push(cond.clone());
                conds(then, out);
                conds(otherwise, out);
            }
            Effect::May(v) => conds(v, out),
            Effect::ChooseOne(b) => {
                conds(&b[0], out);
                conds(&b[1], out);
            }
            _ => {}
        }
    }
}

/// CR 603.2, 608.2h: the landfall trigger judges and its condition is the
/// event subject's filter test.
#[test]
fn the_landfall_trigger_lowers_its_event_subject_test() {
    let Some(r) = judge(&creature(&triggered(&body(IS_PLAINS)))) else {
        return;
    };
    let l = r.expect("the landfall face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    let mut cs = Vec::new();
    conds(&body.effects, &mut cs);
    assert!(
        matches!(cs.as_slice(), [Cond::EventSubjectIs(Filter::Subtype(_))]),
        "{cs:?}"
    );
}

/// The same condition in an activated ability keeps its refusal: no event
/// names an object there.
#[test]
fn an_activated_ability_still_refuses_the_event_subject() {
    let Some(r) = judge(&creature(&activated(&body(IS_PLAINS)))) else {
        return;
    };
    let Err(e) = r else {
        panic!("an activated ability must refuse");
    };
    assert!(e.iter().any(|k| k == "ObjectRef::EventSubject"), "{e:?}");
}

/// A condition on any other object reference still refuses, and a Source
/// test beside the event subject's refuses rather than being confused.
#[test]
fn a_source_test_beside_the_event_subject_refuses() {
    let src = IS_PLAINS.replace(r#"{"kind":"EventSubject"}"#, r#"{"kind":"Source"}"#);
    let both = format!(r#"{{"args":[{IS_PLAINS},{src}],"kind":"AllOf"}}"#);
    let Some(r) = judge(&creature(&triggered(&body(&both)))) else {
        return;
    };
    assert!(r.is_err());
}
