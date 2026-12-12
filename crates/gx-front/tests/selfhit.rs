//! A damage instruction whose source target is its own recipient is refused
//! for the card the pinned release misreads (#4417; CR 608.2c, 120.3), and
//! the pool lint lists every card with that shape that neither says "itself"
//! nor is named in `lower::selfhit::MISREAD`.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, selfhit};
use gx_front::ogram::FaceRec;

const GRAPPLE: &str = "6b4f1569-2025-46a8-89ba-79859208b04e";
const TARGET: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;

/// An instant whose one instruction has the dealer target hit `recipient`.
fn card(id: &str, recipient: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}]}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"distribute":null,"filter":{{"kind":"CardType","args":"Creature"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"Constant","args":2}},"preventable":true,"recipients":{{"kind":"Objects","args":{{"kind":"One","args":{recipient}}}}},"rider":null,"source":{TARGET}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: id.into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The named card with the shape refuses; the shape on another id lowers,
/// and another recipient is not the shape.
#[test]
fn only_the_named_card_with_the_shape_is_refused() {
    let err = lower::lower(&card(GRAPPLE, TARGET)).expect_err("refused");
    assert!(err.starts_with("shape:"), "{err}");
    let other = r#"{"kind":"Target","args":{"slot":1,"index":0}}"#;
    assert!(!selfhit::has_shape(&card(GRAPPLE, other).card));
    assert!(lower::lower(&card("00000000-0000-0000-0000-000000000000", TARGET)).is_ok());
}

/// The real card is refused whole, and every pool card with the shape either
/// says "itself" or is named.
#[test]
fn pool_has_no_unlisted_self_damage() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("selfhit: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text().expect("rules text");
    let mut seen = Vec::new();
    let mut real_refused = false;
    rel.faces(|f, _| {
        if f.card.get("abilities").is_some_and(selfhit::has_shape) {
            seen.push(f.oracle_id.clone());
            real_refused |= f.oracle_id == GRAPPLE && lower::lower(f).is_err();
        }
    })
    .expect("faces");
    assert!(seen.iter().any(|i| i == GRAPPLE), "the shape is found");
    let unlisted: Vec<_> = seen
        .iter()
        .filter(|i| !selfhit::MISREAD.contains(&i.as_str()))
        .filter(|i| text.get(*i).is_some_and(|t| !t.to_lowercase().contains("itself")))
        .collect();
    assert!(unlisted.is_empty(), "name these in MISREAD: {unlisted:?}");
    assert!(real_refused, "the real card is refused");
}
