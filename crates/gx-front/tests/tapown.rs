//! A choice of any number of untapped creatures whose filter lost "you control"
//! is corrected for the card the pinned release misreads (#4441; CR 608.2d,
//! 109.5). The pool lint lists every card with that shape whose text says "you
//! control" and that is not named in `lower::tapown::MISREAD`, and says when an
//! entry can go.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, tapown};
use gx_front::ogram::FaceRec;

const NAMED: &str = "f758bad0-8f36-4985-ad1d-66b695f3bbb6";
const OTHER: &str = "00000000-0000-0000-0000-000000000000";
const YOU: &str = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

/// A trigger on attacking: choose any number of untapped creatures (`extra`
/// is more filter members), tap them, and pump the source by the count.
fn card(id: &str, extra: &str, choices: usize) -> FaceRec {
    let filter = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"Not","args":{{"kind":"Tapped"}}}}{extra}]}}"#
    );
    let choose = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"constraints":[],"count":"AnyNumber","objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{filter}}}}},"player":{{"kind":"AbilityController"}}}}}}}}}}"#
    );
    let tap = r#"{"kind":"Effect","args":{"result":1,"operation":{"kind":"SetTapped","args":{"objects":{"kind":"Selected","args":0},"tapped":true}}}}"#;
    let rest = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"Pump","args":{"power":{"kind":"CountObjects","args":{"kind":"Transition","args":{"phase":"Before","result":1}}},"toughness":{"kind":"CountObjects","args":{"kind":"Transition","args":{"phase":"Before","result":1}}}}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}}}}"#;
    let chosen = vec![format!("{choose},{tap}"); choices].join(",");
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}]}},"abilities":[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{chosen},{rest}]}},"event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}]}}"#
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

/// The named card with the shape gets the controller and lowers; the same
/// shape on another id is left as read, and is still refused when lowered.
#[test]
fn the_named_card_is_corrected_and_others_are_not() {
    let f = card(NAMED, "", 1);
    assert!(tapown::has_shape(f.card.get("abilities").unwrap()));
    let fixed = tapown::fix(&f).expect("one choice").expect("corrected");
    let abs = fixed.card.get("abilities").unwrap();
    assert!(!tapown::has_shape(abs), "a controller remains named");
    let right = card(NAMED, &format!(",{YOU}"), 1);
    assert_eq!(abs, right.card.get("abilities").unwrap());
    if let Err(e) = lower::lower(&fixed) {
        assert!(!e.contains("tap any controller"), "{e}");
    }
    assert!(tapown::fix(&card(OTHER, "", 1)).unwrap().is_none());
    let Err(err) = lower::lower(&card(OTHER, "", 1)) else {
        panic!("refused")
    };
    assert!(err.starts_with("shape:tap any controller"), "{err}");
}

/// A named card whose data already names the controller is left alone (the
/// entry can go); one with the shape twice is refused.
#[test]
fn a_right_reading_is_untouched_and_a_wrong_shape_is_refused() {
    assert!(tapown::fix(&card(NAMED, &format!(",{YOU}"), 1)).unwrap().is_none());
    let err = tapown::fix(&card(NAMED, "", 2)).err().expect("refused");
    assert!(err.starts_with("shape:"), "{err}");
}

/// The real card still has the shape in the pinned data (else its entry can
/// go), is corrected, and every pool card with the shape whose text says "you
/// control" is named.
#[test]
fn pool_has_no_unlisted_tap_choice() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("tapown: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text().expect("rules text");
    let mut seen = Vec::new();
    let mut corrected = false;
    rel.faces(|f, _| {
        if f.card.get("abilities").is_some_and(tapown::has_shape) {
            seen.push(f.oracle_id.clone());
            if let Ok(Some(g)) = tapown::fix(f) {
                corrected |= !tapown::has_shape(g.card.get("abilities").unwrap())
                    && lower::lower(f).is_ok();
            }
        }
    })
    .expect("faces");
    for id in tapown::MISREAD {
        assert!(seen.iter().any(|i| i == id), "the data reads {id} right: remove it from MISREAD");
    }
    let unlisted: Vec<_> = seen
        .iter()
        .filter(|i| !tapown::MISREAD.contains(&i.as_str()))
        .filter(|i| text.get(*i).is_some_and(|t| t.to_lowercase().contains("you control")))
        .collect();
    assert!(unlisted.is_empty(), "name these in MISREAD: {unlisted:?}");
    assert!(corrected, "the real card is corrected and lowers");
}
