//! "Becomes a <creature type>" read as an add is a set for the three cards the
//! pinned release misreads (#4009; CR 205.1a, 613.1d). The pool check lists every
//! other card with the shape (a one-type add whose text says "becomes a" and not "in
//! addition") for a person to read, and says when an entry can go.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, becomes};
use gx_front::ogram::FaceRec;

const NAMED: &str = "6ad1d8d0-06c0-4804-af5f-60ffb358f371";
const OTHER: &str = "00000000-0000-0000-0000-000000000000";

/// An activated ability whose one change is `change` (the args of `Subtypes`)
/// plus `more` changes.
fn card(id: &str, change: &str, more: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"power_toughness":[2,2],"subtypes":["Elf"],"mana_cost":[{{"Generic":1}}]}},"abilities":[{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{{"kind":"Subtypes","args":{change}}}{more}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}]}},"cost":{{"parts":[{{"Mana":[{{"Color":"Red"}}]}}]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}}}}]}}"#
    );
    FaceRec {
        oracle_id: id.into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The named card's add becomes a replace of the creature types, the same
/// face as a data reading that was right; another id is left as read.
#[test]
fn the_named_card_is_set_and_others_are_not() {
    let f = card(NAMED, r#"{"Add":["Coward"]}"#, "");
    assert!(becomes::has_shape(f.card.get("abilities").unwrap()));
    let fixed = becomes::fix(&f).expect("one type").expect("corrected");
    let abs = fixed.card.get("abilities").unwrap();
    assert!(!becomes::has_shape(abs), "an add remains");
    let right = card(NAMED, r#"{"Replace":{"Creature":["Coward"]}}"#, "");
    assert_eq!(abs, right.card.get("abilities").unwrap());
    assert_eq!(lower::lower(&fixed).err(), None);
    assert!(becomes::fix(&card(OTHER, r#"{"Add":["Coward"]}"#, "")).unwrap().is_none());
}

/// A named card whose data already sets is left alone (the entry can go); an
/// add of two types, or beside another subtype edit, is refused.
#[test]
fn a_right_reading_is_untouched_and_a_wrong_shape_is_refused() {
    let set = r#"{"Replace":{"Creature":["Coward"]}}"#;
    assert!(becomes::fix(&card(NAMED, set, "")).unwrap().is_none());
    let two = card(NAMED, r#"{"Add":["Coward","Elf"]}"#, "");
    let beside = card(NAMED, r#"{"Add":["Coward"]}"#, &format!(r#",{{"kind":"Subtypes","args":{set}}}"#));
    for f in [two, beside] {
        let err = becomes::fix(&f).err().expect("refused");
        assert!(err.starts_with("shape:"), "{err}");
    }
}

/// The three real cards still have an add in the pinned data (else an entry
/// can go) and are corrected and lowered. Every other pool card with a one-type
/// add whose text says "becomes a" and not "in addition" is printed, with the
/// count, for a person to read (`--nocapture`).
#[test]
fn pool_lists_every_single_add() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("becomes: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text_shared().expect("rules text");
    let mut seen = Vec::new();
    let mut corrected = 0;
    rel.faces(|f, _| {
        if f.card.get("abilities").is_some_and(becomes::has_shape) {
            seen.push(f.oracle_id.clone());
            if let Ok(Some(g)) = becomes::fix(f) {
                // One of the three refuses for its modes, which is not this reading.
                let low = lower::lower(f).err();
                let ours = low.as_deref().is_some_and(|e| e.contains("ubtype") || e.contains("creature types"));
                corrected += usize::from(!becomes::has_shape(g.card.get("abilities").unwrap()) && !ours);
            }
        }
    })
    .expect("faces");
    for id in becomes::MISREAD {
        assert!(seen.iter().any(|i| i == id), "the data reads {id} right: remove it from MISREAD");
    }
    assert_eq!(corrected, becomes::MISREAD.len(), "each real card is corrected and not refused for its subtype change");
    let mut listed: Vec<_> = seen
        .iter()
        .filter(|i| !becomes::MISREAD.contains(&i.as_str()))
        .filter(|i| {
            text.get(*i).is_some_and(|t| {
                let t = t.to_lowercase();
                (t.contains("becomes a ") || t.contains("becomes an ")) && !t.contains("in addition")
            })
        })
        .collect();
    listed.sort();
    listed.dedup();
    println!("becomes: {} pool cards to read: {listed:?}", listed.len());
}
