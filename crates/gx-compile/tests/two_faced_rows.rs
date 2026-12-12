//! A two-faced card compiles to one row per face (LAY-T2): a colour
//! indicator sets the face's colours (CR 204.2, 202.2), the front's identity
//! is the union of both faces' (CR 903.4), a back face keeps its own mana
//! value (CR 712.6d reads the front's for a transformed permanent), and any
//! face's refusal refuses the card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, compile_card};
use gx_ir::ability::{Ability, CounterBand};
use gx_ir::effect::Counter;
use gx_ir::card::{Card, Layout};
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;

const R: u8 = 1 << 3;
const G: u8 = 1 << 4;
const MULTI: u8 = 1 << 6;

fn front() -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            pips: [0, 0, 0, 1, 0, 0],
            generic: 1,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        ..Card::default()
    }
}

fn back(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((3, 3)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn back_face_with_indicator_is_its_own_row() {
    let st = Subtypes::default();
    let (f, b) = (front(), back(vec![Ability::ColourIndicator(R | G)]));
    let rows = compile_card(&[&f, &b], Layout::Transforming, &st).expect("both faces compile");
    assert_eq!(rows.len(), 2);
    // CR 204.2: an object with a colour indicator is each colour it denotes.
    assert_eq!(rows[1].colours, R | G | MULTI);
    assert_eq!(rows[0].colours, R);
    // CR 903.4: the front's identity holds the back's indicator; the back keeps its own.
    assert_eq!(rows[0].identity, R | G);
    assert_eq!(rows[1].identity, R | G);
    // CR 202.3, 712.6d: no cost, so mana value 0; the front's stays its own.
    assert_eq!(rows[1].mana_value, 0);
    assert!(rows[1].no_cost);
    assert_eq!(rows[0].mana_value, 2);
}

#[test]
fn single_face_equals_compile() {
    let st = Subtypes::default();
    let f = front();
    let rows = compile_card(&[&f], Layout::Normal, &st).expect("compiles");
    let want = vec![compile(&f, &st).expect("compiles")];
    assert_eq!(format!("{rows:?}"), format!("{want:?}"));
}

#[test]
fn a_refusing_back_face_refuses_the_card() {
    let st = Subtypes::default();
    let (f, b) = (front(), back(vec![Ability::CounterBand(Box::new(CounterBand {
        counter: Counter::Level,
        min: 1,
        max: None,
        pt: None,
        creature: false,
        abilities: Vec::new(),
    }))]));
    let want = compile(&b, &st).err();
    assert!(want.is_some());
    assert_eq!(compile_card(&[&f, &b], Layout::Modal, &st).err(), want);
}
