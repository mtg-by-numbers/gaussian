//! The number a delayed trigger keeps (CR 603.7c) in a blob: a saved game has it, two games that
//! differ in it alone are not one, and an undo takes it back (docs/hld/08-triggers.md "Delayed
//! triggers", docs/hld/12-state-blob.md "Canonical order").

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::canon::n4::{Work, canon};
use gx_state::event::emit::{NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::n4::{Derived, Store};

/// Adds a record of a step's trigger that keeps `number`.
fn add<J: Journal>(g: &mut Store, d: &mut Derived, number: u16) {
    let rec = Delayed {
        named_lki: NO_LKI,
        expires: 0xFFFF,
        kind: K::StepBegin as u8,
        qualifier: 0x40,
        number,
        ..Delayed::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut w));
    let ev = Event::new(K::DelayedAdd, 1);
    emit::<J, (), Store>(g, d, &mut (), &ev, &w).unwrap();
}

fn game() -> (Box<Store>, Box<Derived>) {
    let mut g = Box::new(Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(1));
    (g, Box::new(Derived::ZERO))
}

fn blob(g: &Store) -> Vec<u8> {
    let (mut w, mut out) = (Box::new(Work::ZERO), Box::new(Store::EMPTY));
    let mut b = vec![0u8; Store::MAX_BYTES];
    let n = canon(g, &mut w, &mut out).unwrap().encode(&mut b).unwrap();
    b.truncate(n);
    b
}

#[test]
fn a_saved_game_keeps_the_number_of_a_delayed_trigger() {
    let of = |number| {
        let (mut g, mut d) = game();
        add::<NoJournal>(&mut g, &mut d, number);
        g
    };
    let a = blob(&of(0x1234));
    assert!(a == blob(&of(0x1234)));
    assert!(a != blob(&of(0x1235)) && a != blob(&of(0x3412)), "the number does not show");
    let mut into = Box::new(Store::EMPTY);
    into.decode(&a).unwrap();
    assert_eq!((into.delayed[0].number, into.delayed[0].qualifier), (0x1234, 0x40));
    assert!(blob(&into) == a, "a saved game saves the same again");
}

#[test]
fn an_undo_takes_the_number_back() {
    let (mut g, mut d) = game();
    let before = Box::new(*g);
    let m = open_mark::<Undo, (), Store>(&mut g, &()).unwrap();
    add::<Undo>(&mut g, &mut d, u16::MAX);
    assert_eq!(g.delayed[0].number, u16::MAX);
    rollback::<Undo, (), Store>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == *before, "an undo is byte-equal");
}
