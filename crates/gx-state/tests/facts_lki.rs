//! The facts word across a copy and a departure (D-ARCH1; CR 707.10, 400.7,
//! 608.2h): `CopyStack` gives the copy the choices made casting its original
//! (the alternative cost id, the option flags and the referenced seat, not the
//! cast-from zone nor the mana spent), and a fresh `Lki` row holding a departed
//! object's word takes one entry of the store's LKI spill pool of kind `FACTS`,
//! shared by every holder of the row and freed with it.
//!
//! Design: docs/hld/01-store-identity-zones.md ("Facts word and seat facts"),
//! docs/hld/06-layers.md ("LKI spill pool").

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, chain_head, lki_row_facts,
    pending_lki, pending_to_bytes, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, designation as des, emit};
use gx_state::event::{open_mark, rollback};
use gx_state::facts::{self as reg, CARRY_MASK, COPY_MASK, lki_spill_kind, to_words};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, FREE_SLOT, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

/// An empty four-seat game with a hand card (slot 0) and a battlefield
/// permanent (slot 1), both seat 0's.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, z) in [
        (0u32, zone::hand(0)),
        (1, zone::battlefield(4)),
        (2, zone::battlefield(4)),
    ] {
        let ev =
            Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(100 + slot);
        em(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

fn designate(on: bool, a: u32, id: u8, value: u32) -> Event {
    let k = if on { K::Designate } else { K::Undesignate };
    Event::new(k, 1)
        .with_a(a)
        .with_c(u32::from(id) | value << 8)
}

/// The hand card on the stack, as the caster's spell.
fn cast(g: &mut St, d: &mut Dv) -> u32 {
    let a = obj(g, 0);
    em(g, d, Event::new(K::PushSpell, 1).with_a(a), &[]).unwrap();
    obj(g, 0)
}

/// A pending record with a source image, and its staged words: the record, the
/// 32-word image filled with `tag`, then (with `facts`) the word's 4 words.
fn pend_payload(source: u32, tag: u16, facts: Option<u64>, out: &mut [u16]) -> usize {
    let p = Pending {
        source,
        subject: source,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), out));
    let at = TRIG_RECORD_WORDS;
    out[at..at + TRIG_LKI_WORDS].fill(tag);
    let mut n = at + TRIG_LKI_WORDS;
    if let Some(w) = facts {
        out[n..n + reg::WORDS].copy_from_slice(&to_words(w));
        n += reg::WORDS;
    }
    n
}

fn put(row: u32) -> Event {
    Event::new(K::TriggerPut, 1)
        .with_c(row)
        .with_cause(trig_put::PUT)
}

/// The only entry in use in the store's LKI spill pool.
fn only_entry(g: &St) -> (usize, u64) {
    assert_eq!(g.lki_spill_pool.used, 1, "one spill entry in use");
    let id = (0..g.lki_spill.len())
        .find(|&i| g.lki_spill[i].kind == lki_spill_kind::FACTS)
        .expect("a FACTS entry");
    (id, g.lki_spill[id].items[0] as u64)
}

/// (a) CR 707.10: a copy keeps the choices made casting the original. The
/// word's `COPY_MASK` bits go to the copy; nothing else does, and rollback puts
/// the copy slot's word back.
#[test]
fn a_copy_keeps_the_carried_bits_and_nothing_above_them() {
    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    em(&mut g, &mut d, designate(true, spell, des::GIFT, 0), &[]).unwrap();
    em(
        &mut g,
        &mut d,
        designate(true, spell, des::REF_SEAT, 2),
        &[],
    )
    .unwrap();
    em(
        &mut g,
        &mut d,
        designate(true, spell, des::CAST_FROM, 2),
        &[],
    )
    .unwrap();
    em(&mut g, &mut d, designate(true, spell, des::SPENT, 5), &[]).unwrap();
    let word = g.facts[0];
    assert_eq!(word, 1 << 8 | 2 << 24 | 2 << 5 | 5 << 16);
    // Bits past 27 cannot be set on the stack by an event: poke them.
    g.facts[0] = word | !CARRY_MASK;
    let free = ObjRef {
        slot: 21,
        incarnation: 1,
    };
    assert_eq!(g.facts[21], 0);
    let copy = Event::new(K::CopyStack, 1)
        .with_seat(1)
        .with_a(free.to_u32())
        .with_b(spell);
    em(&mut g, &mut d, copy, &[]).unwrap();
    assert_eq!(g.facts[21], g.facts[0] & COPY_MASK, "the copy's word");
    // An ability names its defending player (CR 508.5) in the attacked-seat bits.
    // The spliced cards' texts are the copy's too (CR 707.10, 702.47a).
    let named = 1 << 8 | 2 << 24 | 0xF << 49 | 7 << 58;
    let what = "alt, opt, ref-seat, attacked-seat and spliced texts";
    assert_eq!(g.facts[21], named, "{what}");
    assert_eq!(g.facts[21] & !COPY_MASK, 0, "nothing outside the copy mask");

    // Rollback restores the copy slot's word to zero.
    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    em(&mut g, &mut d, designate(true, spell, des::GIFT, 0), &[]).unwrap();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let copy = Event::new(K::CopyStack, 1)
        .with_seat(1)
        .with_a(free.to_u32())
        .with_b(spell);
    em(&mut g, &mut d, copy, &[]).unwrap();
    assert_eq!(g.facts[21], 1 << 8);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
    assert_eq!(g.facts[21], 0);
}

/// (b) A `TriggerPend` with `SOURCE_LKI | SOURCE_FACTS` takes one spill entry
/// of kind `FACTS` holding the word, named by the row; a second record of the
/// same image shares the row and takes none; releasing both holders frees it;
/// every step rolls back byte for byte.
#[test]
fn a_departed_word_takes_one_spill_entry_and_is_freed_with_its_row() {
    let (mut g, mut d) = game();
    let word = 1u64 << 8 | 3 << 24;
    let mut w = [0u16; 128];
    let n = pend_payload(7, 9, Some(word), &mut w);
    let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(
        gx_state::event::emit::pend::SOURCE_LKI | gx_state::event::emit::pend::SOURCE_FACTS,
    );
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em(&mut g, &mut d, ev, &w[..n]).unwrap();
    let row = g.pending[0].source_lki;
    assert_ne!(row, NO_LKI);
    let (id, low) = only_entry(&g);
    assert_eq!(low, word & 0xffff);
    assert_eq!(
        lki_row_facts(&g.lki[usize::from(row)], &g.lki_spill),
        Some(word)
    );
    assert_eq!(chain_head(&g.lki[usize::from(row)]), id as u16);
    assert_eq!(g.lki_spill[id].count, 4);
    // The same image again shares the row and takes no second entry.
    em(&mut g, &mut d, ev, &w[..n]).unwrap();
    assert_eq!(g.pending[1].source_lki, row);
    assert_eq!(g.lki[usize::from(row)].refs, 2);
    only_entry(&g);
    // Releasing one holder keeps it; releasing the last frees it.
    em(&mut g, &mut d, put(0), &[]).unwrap();
    only_entry(&g);
    em(&mut g, &mut d, put(1), &[]).unwrap();
    assert_eq!(g.lki_spill_pool.used, 0);
    assert_eq!(g.lki_spill_pool.free, id as u16, "the entry is first free");
    assert!(zone::bit(&g.lki_free, usize::from(row)), "the row is free");

    // Rollback is byte-exact for the pend, the share and each release.
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback of the whole run is byte-equal");

    for (step, expect) in [(1u8, 1u16), (2, 1), (3, 0)] {
        let (mut g, mut d) = game();
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        em(&mut g, &mut d, ev, &w[..n]).unwrap();
        if step >= 2 {
            em(&mut g, &mut d, ev, &w[..n]).unwrap();
        }
        for r in 0..u32::from(step >= 3) {
            em(&mut g, &mut d, put(r), &[]).unwrap();
        }
        if step == 3 {
            em(&mut g, &mut d, put(1), &[]).unwrap();
        }
        assert_eq!(g.lki_spill_pool.used, expect, "step {step}");
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "step {step}: rollback is byte-equal");
    }
}

/// (b2) The pool is a fixed pool: one entry per distinct departed word, and the
/// record past the last free entry is a capacity stall that changes nothing.
#[test]
fn an_exhausted_spill_pool_is_a_capacity_stall() {
    let (mut g, mut d) = game();
    let rows = g.lki_spill.len();
    let mut w = [0u16; 128];
    let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(
        gx_state::event::emit::pend::SOURCE_LKI | gx_state::event::emit::pend::SOURCE_FACTS,
    );
    for k in 0..rows {
        let n = pend_payload(
            7,
            100 + k as u16,
            Some(u64::from(k as u16 + 1) << 8),
            &mut w,
        );
        em(&mut g, &mut d, ev, &w[..n]).unwrap_or_else(|e| panic!("k={k}: {e:?}"));
    }
    assert_eq!(g.lki_spill_pool.used as usize, rows);
    assert_eq!(g.lki_spill_pool.free, zone::END, "the free list is empty");
    let before = *g;
    let n = pend_payload(7, 200, Some(1 << 9), &mut w);
    let e = em(&mut g, &mut d, ev, &w[..n]);
    assert!(
        matches!(
            e,
            Err(EmitError::Capacity(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Pool,
                ..
            }))
        ),
        "a full pool stalls: {e:?}"
    );
    assert!(*g == before, "a refused record changes nothing");
}

/// (c) D-ARCH1 is additive: a payload without the new cause bits folds exactly
/// as it did, taking no spill entry, and `PendingLki` without its bit does too.
#[test]
fn a_payload_without_the_bits_folds_as_today() {
    let (mut g, mut d) = game();
    let mut w = [0u16; 128];
    let n = pend_payload(7, 9, None, &mut w);
    let ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(gx_state::event::emit::pend::SOURCE_LKI);
    em(&mut g, &mut d, ev, &w[..n]).unwrap();
    let row = g.pending[0].source_lki;
    assert_ne!(row, NO_LKI);
    assert_eq!(g.lki_spill_pool.used, 0, "no spill entry");
    assert_eq!(chain_head(&g.lki[usize::from(row)]), zone::END);
    assert_eq!(lki_row_facts(&g.lki[usize::from(row)], &g.lki_spill), None);

    // A live row that holds no source image, so `PendingLki` writes it.
    let p = Pending {
        source: 7,
        subject: 7,
        ability: 2,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(0);
    em(&mut g, &mut d, ev, &w[..TRIG_RECORD_WORDS]).unwrap();
    assert_eq!(g.pending[1].source_lki, NO_LKI);
    let mut img = [0u16; TRIG_LKI_WORDS];
    img.fill(3);
    em(&mut g, &mut d, Event::new(K::PendingLki, 1).with_c(1), &img).unwrap();
    let r = g.pending[1].source_lki;
    assert_ne!(r, NO_LKI);
    assert_eq!(g.lki_spill_pool.used, 0, "no bit, no spill entry");
    assert_eq!(chain_head(&g.lki[usize::from(r)]), zone::END);

    // With the bit and a fresh row, the same image takes the entry and the word
    // reads back.
    let mut img2 = [0u16; TRIG_LKI_WORDS];
    img2.fill(4);
    let p = Pending {
        source: 8,
        subject: 8,
        ability: 2,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(0);
    em(&mut g, &mut d, ev, &w[..TRIG_RECORD_WORDS]).unwrap();
    let mut words = [0u16; TRIG_LKI_WORDS + reg::WORDS];
    words[..TRIG_LKI_WORDS].copy_from_slice(&img2);
    words[TRIG_LKI_WORDS..].copy_from_slice(&to_words(1 << 9));
    em(
        &mut g,
        &mut d,
        Event::new(K::PendingLki, 1)
            .with_c(2)
            .with_cause(pending_lki::FACTS),
        &words,
    )
    .unwrap();
    assert_eq!(g.lki_spill_pool.used, 1);
    let r2 = g.pending[2].source_lki;
    assert_ne!(r2, r);
    assert_eq!(
        lki_row_facts(&g.lki[usize::from(r2)], &g.lki_spill),
        Some(1 << 9)
    );
    assert_eq!(FREE_SLOT.zone, zone::NONE, "a free slot's word is zero");
    assert_eq!(g.facts[30], 0);
}
