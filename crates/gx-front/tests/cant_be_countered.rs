//! "This spell can't be countered" (CR 101.2) through `lower::judge`, the
//! census path the probe and bench take: a `Scoped` static of the stack whose
//! subject is the source spell and whose one change prohibits a counter lowers
//! to `Ability::CantBeCountered`; any other stack-scope shape refuses by name.
//! The shape is the release's own JSON for Oracle id 8c411f4e.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;

/// The source spell on the stack, as the release writes it.
const SELF_SPELL: &str = r#"{"Objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Spell","scope":{"Shared":"Stack"}},"kind":"Zone"}}"#;

/// The prohibition of a counter, as the release writes it.
const NO_COUNTER: &str = r#"{"args":{"Prohibit":"Counter"},"kind":"Rule"}"#;

fn scoped(affected: &str, changes: &str, condition: &str) -> String {
    format!(
        r#"{{"args":{{"ability":{{"args":{{"affected":{affected},"changes":[{changes}],"kind":"Ordinary"}},"kind":"Static"}},"condition":{condition},"zones":["Stack"]}},"kind":"Scoped"}}"#
    )
}

fn creature(ability: &str) -> String {
    format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":4}},{{"Color":"Green"}},{{"Color":"Green"}}],"power_toughness":[7,6],"subtypes":["Dinosaur"],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Uncounterable Beast".into(),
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
        println!("cant_be_countered: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// CR 101.2: the release's shape lowers to the face fact.
#[test]
fn a_stack_scope_counter_prohibition_lowers() {
    let Some(r) = judge(&creature(&scoped(SELF_SPELL, NO_COUNTER, "null"))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(l.card.abilities, vec![Ability::CantBeCountered(None)]);
}

/// CR 101.2, 611.3a: with a condition the same static says so only while it holds.
#[test]
fn a_counter_prohibition_with_a_condition_keeps_it() {
    let cond = r#"{"args":{"filter":{"args":"Plains","kind":"Subtype"},"object":{"kind":"Source"}},"kind":"ObjectMatches"}"#;
    let Some(r) = judge(&creature(&scoped(SELF_SPELL, NO_COUNTER, cond))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert!(matches!(l.card.abilities[..], [Ability::CantBeCountered(Some(_))]), "{:?}", l.card.abilities);
}

/// CR 101.2, 707.10: a prohibition of a copy of the spell itself is the other face fact, with no condition only.
#[test]
fn a_stack_scope_copy_prohibition_lowers() {
    let no_copy = NO_COUNTER.replace("Counter", "Copy");
    let Some(r) = judge(&creature(&scoped(SELF_SPELL, &no_copy, "null"))) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(l.card.abilities, vec![Ability::CantBeCopied]);
    let cond = r#"{"args":{"filter":{"args":"Plains","kind":"Subtype"},"object":{"kind":"Source"}},"kind":"ObjectMatches"}"#;
    assert!(matches!(judge(&creature(&scoped(SELF_SPELL, &no_copy, cond))), Some(Err(_))));
}

/// Another subject, another change or two changes is not this rule: the stack
/// scope refuses and never lowers wrongly.
#[test]
fn any_other_stack_scope_shape_refuses_by_name() {
    let any_perm = r#"{"Objects":{"args":{"filter":{"kind":"Any"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}"#;
    let other = r#"{"args":{"Prohibit":"Attack"},"kind":"Rule"}"#;
    let two = format!("{NO_COUNTER},{NO_COUNTER}");
    for ability in [
        scoped(any_perm, NO_COUNTER, "null"),
        scoped(SELF_SPELL, other, "null"),
        scoped(SELF_SPELL, &two, "null"),
    ] {
        let Some(r) = judge(&creature(&ability)) else {
            return;
        };
        let Err(e) = r else {
            panic!("must refuse: {ability}");
        };
        assert!(!e.is_empty(), "{ability}");
    }
}
