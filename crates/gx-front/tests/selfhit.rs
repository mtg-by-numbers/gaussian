//! A damage instruction whose source target is its own recipient is corrected
//! for the card the pinned release misreads (#4417; CR 608.2c, 120.3): the
//! recipient becomes the other target. The pool lint lists every card with
//! that shape that neither says "itself" nor is named in
//! `lower::selfhit::MISREAD`, and says when an entry can go.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, selfhit};
use gx_front::ogram::FaceRec;

const NAMED: &str = "6b4f1569-2025-46a8-89ba-79859208b04e";
const OTHER: &str = "00000000-0000-0000-0000-000000000000";

fn slot(n: i64) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"distribute":null,"filter":{{"kind":"CardType","args":"Creature"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":{n}}}"#
    )
}

fn target(slot: i64) -> String {
    format!(r#"{{"kind":"Target","args":{{"slot":{slot},"index":0}}}}"#)
}

/// An instant with `slots` targets whose one instruction has the dealer
/// (slot 1) hit target slot `recipient`.
fn card(id: &str, slots: i64, recipient: i64) -> FaceRec {
    dealt(id, slots, recipient, 1)
}

/// [`card`] with the dealer in slot `dealer`.
fn dealt(id: &str, slots: i64, recipient: i64, dealer: i64) -> FaceRec {
    let targets: Vec<_> = (0..slots).map(slot).collect();
    let (rec, src) = (target(recipient), target(dealer));
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}]}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"Constant","args":2}},"preventable":true,"recipients":{{"kind":"Objects","args":{{"kind":"One","args":{rec}}}}},"rider":null,"source":{src}}}}}}}}}]}}}}}}]}}"#,
        targets.join(",")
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
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The named card with the shape and two slots is corrected to the other
/// target and lowers; the same shape on another id is left as read.
#[test]
fn the_named_card_is_corrected_and_others_are_not() {
    let f = card(NAMED, 2, 1);
    assert!(selfhit::has_shape(f.card.get("abilities").unwrap()));
    let fixed = selfhit::fix(&f).expect("two slots").expect("corrected");
    let abs = fixed.card.get("abilities").unwrap();
    assert!(!selfhit::has_shape(abs), "no self-hit remains");
    let only_slot0 = card(NAMED, 2, 0);
    assert_eq!(abs, only_slot0.card.get("abilities").unwrap());
    assert!(lower::lower(&f).is_ok());
    assert!(selfhit::fix(&card(OTHER, 2, 1)).unwrap().is_none());
}

/// A named card whose data already reads right is left alone (the entry can
/// go); one with the shape but not two slots is refused.
#[test]
fn a_right_reading_is_untouched_and_a_wrong_shape_is_refused() {
    assert!(selfhit::fix(&card(NAMED, 2, 0)).unwrap().is_none());
    for n in [1, 3] {
        let err = selfhit::fix(&card(NAMED, n, 1)).err().expect("refused");
        assert!(err.starts_with("shape:"), "{err}");
    }
    let err = selfhit::fix(&dealt(NAMED, 2, 0, 0)).err().expect("slot 0 deals to itself");
    assert!(err.starts_with("shape:"), "{err}");
}

/// The real card still has the shape in the pinned data (else its entry can
/// go), is corrected, and every pool card with the shape either says
/// "itself" or is named.
#[test]
fn pool_has_no_unlisted_self_damage() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("selfhit: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let text = rel.rules_text_shared().expect("rules text");
    let mut seen = Vec::new();
    let mut corrected = false;
    rel.faces(|f, _| {
        if f.card.get("abilities").is_some_and(selfhit::has_shape) {
            seen.push(f.oracle_id.clone());
            if let Ok(Some(g)) = selfhit::fix(f) {
                corrected |= !selfhit::has_shape(g.card.get("abilities").unwrap())
                    && lower::lower(f).is_ok();
            }
        }
    })
    .expect("faces");
    for id in selfhit::MISREAD {
        assert!(seen.iter().any(|i| i == id), "the data reads {id} right: remove it from MISREAD");
    }
    let unlisted: Vec<_> = seen
        .iter()
        .filter(|i| !selfhit::MISREAD.contains(&i.as_str()))
        .filter(|i| text.get(*i).is_some_and(|t| !t.to_lowercase().contains("itself")))
        .collect();
    assert!(unlisted.is_empty(), "name these in MISREAD: {unlisted:?}");
    assert!(corrected, "the real card is corrected and lowers");
}
