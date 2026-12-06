//! A face-down permanent in the reference protocol's board (CR 708.2a,
//! 708.5): both the opponent's and the owner's element read a face-down
//! creature with no name or mana cost, from the types and power and
//! toughness the session sent, never from the card's definition. The owner
//! also gets the card's name as a peek. Hand-built, no card data.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::board::{Def, Names, Obj, card_view, status};
use gx_web::out::W;

const MORPH: u16 = 7;
/// The creature type bit (02-signature order).
const CREATURE: i64 = 1 << 3;
/// The artifact type bit.
const ARTIFACT: i64 = 1;

/// Writes `o`'s element; the card's definition is an artifact 5/4 with a
/// cost, so a read of it would show.
fn element(o: &Obj) -> Value {
    let mut defs = BTreeMap::new();
    defs.insert(
        MORPH,
        Def {
            name: "Hidden Thing".into(),
            types: ARTIFACT,
            pt: (5, 4),
            cost: vec![0, 0, 0, 0, 0, 0, 0, 6],
        },
    );
    let moves = [0u32; 16];
    let n = Names {
        defs: &defs,
        moves: &moves,
    };
    let mut w = W::new();
    card_view(&mut w, &n, o);
    json::parse(w.finish().as_bytes()).unwrap_or_else(|e| panic!("{e:?}"))
}

fn down(card: Option<u16>) -> Obj {
    Obj {
        slot: 3,
        card,
        own: 1,
        ctl: 1,
        st: status::FACE_DOWN,
        pt: Some((2, 2)),
        ty: Some(CREATURE),
        ..Obj::default()
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("<none>")
}

/// The opponent is sent no card: a nameless 2/2 creature, no cost.
#[test]
fn the_opponents_view_reads_a_face_down_creature() {
    let v = element(&down(None));
    assert_eq!(s(&v, "name"), "Face-down card");
    assert_eq!(s(&v, "types"), "Creature");
    assert_eq!(v.get("power").and_then(Value::int), Some(2));
    assert_eq!(v.get("toughness").and_then(Value::int), Some(2));
    assert_eq!(s(&v, "printed_pt"), "2/2");
    assert!(v.get("mana_cost").is_none());
    assert!(v.get("face_down_peek").is_none());
    let text = format!("{v:?}");
    assert!(!text.contains("Hidden Thing"), "no name of the hidden face");
}

/// The owner reads the same permanent, and the card only as a peek.
#[test]
fn the_owners_view_reads_what_it_is_now_and_peeks_the_card() {
    let v = element(&down(Some(MORPH)));
    assert_eq!(s(&v, "name"), "Face-down card");
    assert_eq!(s(&v, "types"), "Creature", "not the artifact face");
    assert_eq!(s(&v, "printed_pt"), "2/2", "not the card's 5/4");
    assert!(v.get("mana_cost").is_none());
    assert_eq!(s(&v, "face_down_peek"), "Hidden Thing");
    assert!(v.get("face_down").is_some());
}

/// A face-up object still reads its card, and has no peek.
#[test]
fn a_face_up_object_reads_its_card() {
    let o = Obj {
        st: 0,
        pt: Some((5, 4)),
        ty: None,
        ..down(Some(MORPH))
    };
    let v = element(&o);
    assert_eq!(s(&v, "name"), "Hidden Thing");
    assert_eq!(s(&v, "types"), "Artifact");
    assert_eq!(s(&v, "mana_cost"), "{6}");
    assert!(v.get("face_down_peek").is_none());
}
