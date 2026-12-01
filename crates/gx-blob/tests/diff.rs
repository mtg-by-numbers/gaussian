//! Diff by facet (docs/hld/12-state-blob.md "Algorithms": diff; "Epics and
//! stories": every facet tag prints a named line): equal blobs give no line,
//! one changed counter names `COUNTERS` and nothing else, a moved card names
//! `ZONE`, and a buffer too small is a counted overflow. Diff runs armed and
//! allocates nothing.

gx_alloc::install!();

use gx_blob::canon::n4::{Work as CanonWork, canon};
use gx_blob::diff::{Work, diff};
use gx_blob::redact::N4;
use gx_blob::{DiffError, Report, StoreCodec};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived, S, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};

const LABELS: [&str; 2] = ["left", "right"];

fn em(g: &mut Store, d: &mut Derived, ev: Event) {
    emit::<NoJournal, (), Store>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Libraries and hands for four seats, and five creatures on the battlefield.
fn game() -> (Box<Store>, Box<Derived>) {
    let mut g = Box::new(Store::EMPTY);
    let mut d = Box::new(Derived::ZERO);
    let mut slot = 0u32;
    for s in 0..4usize {
        for (z, k) in [(zone::library(s), 6), (zone::hand(s), 2)] {
            for _ in 0..k {
                let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b((100 + slot) | (s as u32) << 24);
                em(&mut g, &mut d, ev);
                slot += 1;
            }
        }
    }
    for i in 0..5u32 {
        let ev = Event::zone_move(
            0,
            slot,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(700 | (i % 2) << 24);
        em(&mut g, &mut d, ev);
        slot += 1;
    }
    (g, d)
}

/// The canonical blob of `g`.
fn export(g: &Store) -> Vec<u8> {
    let mut w = Box::new(CanonWork::ZERO);
    let mut out = Box::new(Store::EMPTY);
    let mut buf = vec![0u8; Store::BYTES];
    let n = canon(g, &mut w, &mut out)
        .unwrap()
        .encode(&mut buf)
        .unwrap();
    buf.truncate(n);
    buf
}

/// The diff of `a` and `b` as text, armed.
fn run(a: &[u8], b: &[u8], cap: usize) -> (Result<Report, DiffError>, String) {
    let mut w = Box::new(Work::<S>::ZERO);
    let mut out = vec![0u8; cap];
    let armed = gx_alloc::check::arm();
    let r = diff(&N4, a, b, LABELS, &mut w, &mut out);
    assert_eq!(armed.disarm(), 0, "diff allocates nothing");
    let n = match r {
        Ok(rep) => rep.bytes,
        Err(DiffError::Overflow { bytes, .. }) => bytes,
        Err(_) => 0,
    };
    (r, String::from_utf8(out[..n].to_vec()).unwrap())
}

#[test]
fn equal_blobs_give_no_line() {
    let (g, _) = game();
    let a = export(&g);
    let (r, text) = run(&a, &a, 4096);
    assert_eq!(r, Ok(Report { lines: 0, bytes: 0 }));
    assert!(text.is_empty());
}

#[test]
fn one_changed_counter_names_counters_and_nothing_else() {
    let (g, _) = game();
    let mut h = Box::new(*g);
    let s = g.zone_slots(zone::battlefield(4))[2] as usize;
    h.slots[s].counters_0 = 1 | 2 << 8;
    let (r, text) = run(&export(&g), &export(&h), 4096);
    assert_eq!(r.map(|r| r.lines), Ok(1), "{text}");
    assert!(text.starts_with("COUNTERS battlefield/seat"), "{text}");
    assert!(
        text.contains("(counters_0): 0 vs 513 [left, right]"),
        "{text}"
    );
}

#[test]
fn a_moved_card_names_zone() {
    let (g, mut d) = game();
    let mut h = Box::new(*g);
    let card = g.zone_slots(zone::hand(1))[0];
    let id = g.slots[card as usize].card;
    let r = h.obj(card).unwrap().to_u32();
    em(
        &mut h,
        &mut d,
        Event::zone_move(1, r, pack_dest(zone::graveyard(1), Pos::Top), Cause::Effect),
    );
    let (r, text) = run(&export(&g), &export(&h), 4096);
    assert!(r.is_ok(), "{r:?}");
    let want = format!("ZONE hand/seat1/card{id}#0 (zone): ");
    assert!(text.lines().any(|l| l.starts_with(&want)), "{text}");
}

#[test]
fn a_buffer_too_small_is_a_counted_overflow() {
    let (g, mut d) = game();
    let mut h = Box::new(*g);
    let card = g.zone_slots(zone::hand(2))[1];
    let r = h.obj(card).unwrap().to_u32();
    em(
        &mut h,
        &mut d,
        Event::zone_move(1, r, pack_dest(zone::exile(4), Pos::Top), Cause::Effect),
    );
    let (a, b) = (export(&g), export(&h));
    let (full, _) = run(&a, &b, 4096);
    let lines = full.unwrap().lines;
    assert!(lines >= 2);
    for cap in [0, 10, 80] {
        match run(&a, &b, cap).0 {
            Err(DiffError::Overflow {
                lines: l,
                written,
                bytes,
            }) => {
                assert_eq!(l, lines);
                assert!(written < l && bytes <= cap);
            }
            r => panic!("cap {cap}: {r:?}"),
        }
    }
}

/// CR 717.2b: a Class level lives in the high nibble of `ctl_base`, a
/// `CHARS_BASE` input; the diff names it so, not `CONTROLLER`. A change to the
/// low nibble (the controller's base) still names `CONTROLLER`.
#[test]
fn a_class_level_change_names_chars_base_and_a_controller_change_controller() {
    let (g, _) = game();
    let s = g.zone_slots(zone::battlefield(4))[2] as usize;

    let mut h = Box::new(*g);
    h.slots[s].ctl_base |= 0x10;
    let (r, text) = run(&export(&g), &export(&h), 4096);
    assert_eq!(r.map(|r| r.lines), Ok(1), "{text}");
    assert!(text.starts_with("CHARS_BASE battlefield/seat"), "{text}");
    assert!(text.contains("(chars_base): 0 vs 1 "), "{text}");

    let mut h = Box::new(*g);
    h.slots[s].ctl_base |= 0x02;
    let (r, text) = run(&export(&g), &export(&h), 4096);
    assert_eq!(r.map(|r| r.lines), Ok(1), "{text}");
    assert!(text.starts_with("CONTROLLER battlefield/seat"), "{text}");
    assert!(text.contains("(ctl_base): 0 vs 2 "), "{text}");
}
