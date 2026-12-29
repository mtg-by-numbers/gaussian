//! `SourceLki` (ordinal 93; CR 113.7a, 608.2h; D17): a stack ability whose
//! source has left its zone takes a reference on the source's `Lki` row,
//! shared by equal image, and holds row + 1 in `cast_flags` bits 0 to 12.
//! Activated and triggered abilities alike (CR 602.2a, 603.3).
//!
//! The rules need one image per departure (400.7, 608.2h), not one per holder:
//! any number of abilities may name one departed object (602.2a, 117.3c), and
//! each reads the same last known information. These tests hold that many
//! abilities over a few departures, then that each leaves its reference behind
//! when it goes (`PopStack`) and takes one when it is copied (`CopyStack`,
//! CR 707.10).
//!
//! Design: docs/hld/01-store-identity-zones.md ("LKI"), docs/hld/02-ir-program-filters.md.

gx_alloc::install!();

use gx_state::event::emit::{
    TRIG_LKI_WORDS, ability_host_row, bytes_to_words, lki_row_facts, lki_to_bytes, source_lki_cause,
};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::facts::{self as reg, lki_spill_kind, to_words};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn free_slot(g: &St) -> u16 {
    g.slots
        .iter()
        .position(|s| s.zone == zone::NONE)
        .expect("a free slot")
        .try_into()
        .expect("a slot index")
}

/// A battlefield object and its reference.
fn permanent(g: &mut St, card: u16) -> ObjRef {
    let slot = free_slot(g);
    g.create(slot, card, 0, 0, zone::battlefield(n4::N), Pos::Bottom)
        .expect("a new permanent")
}

/// The staged 32-word image of departing source `src`, tagged per source (a
/// new object has no relation to the old one, CR 400.7, so two departures
/// never share a row) with the next incarnation it becomes.
fn image(g: &St, src: ObjRef, tag: u8) -> [u16; TRIG_LKI_WORDS] {
    let slot = *g.slots.get(usize::from(src.slot)).expect("the source slot");
    let mut rec = Lki {
        old: src.to_u32(),
        new_ref: ObjRef {
            slot: src.slot,
            incarnation: zone::next_incarnation(slot.incarnation),
        }
        .to_u32(),
        from: zone::battlefield(n4::N),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    rec.chars_copy[0] = tag;
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    w
}

/// Pushes an activated ability (CR 602.2) whose source is `src`, then gives it
/// the source's image through `SourceLki` (`facts` rides cause bit 0).
fn ability(
    g: &mut St,
    d: &mut Dv,
    src: ObjRef,
    tag: u8,
    facts: Option<u64>,
) -> Result<ObjRef, EmitError> {
    let batch = next_batch(g)?;
    let pushed = &em(
        g,
        d,
        Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(u32::from(free_slot(g)))
            .with_b(src.to_u32())
            .with_c(1)
            .with_flags(ACTIVATED_FLAG),
        &[],
    )?;
    let mut p = [0u16; TRIG_LKI_WORDS + reg::WORDS];
    p[..TRIG_LKI_WORDS].copy_from_slice(&image(g, src, tag));
    let mut cause = 0u8;
    if let Some(w) = facts {
        p[TRIG_LKI_WORDS..].copy_from_slice(&to_words(w));
        cause |= 1;
    }
    let batch = next_batch(g)?;
    let ev = Event::new(K::SourceLki, batch)
        .with_a(0)
        .with_b(pushed.to_u32())
        .with_cause(cause);
    em(g, d, ev, &p).map(|_| *pushed)
}

/// The `refs` of every LKI row in use, ascending by row.
fn rows(g: &St) -> ([u8; 16], usize) {
    let mut out = [0u8; 16];
    let mut n = 0;
    for i in 0..g.lki.len() {
        if !zone::bit(&g.lki_free, i) {
            out[n] = g.lki[i].refs;
            n += 1;
        }
    }
    (out, n)
}

/// The one LKI spill entry of kind `FACTS` in use, or `None`.
fn facts_entry(g: &St) -> Option<(usize, u64)> {
    (0..g.lki_spill.len())
        .find(|&i| g.lki_spill[i].kind == lki_spill_kind::FACTS)
        .map(|i| (i, g.lki_spill[i].items[0] as u64))
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    (g, Box::new(Dv::ZERO))
}

/// (a) The observed game: ten abilities from three departed sources (four from
/// one, three from each of the other two) hold three rows, and an eleventh
/// ability from a fourth source still fits. The `choices` pool is untouched.
#[test]
fn ten_abilities_from_three_departures_hold_three_rows_and_the_eleventh_fits() {
    let (mut g, mut d) = game();
    let sources = [
        permanent(&mut g, 101),
        permanent(&mut g, 102),
        permanent(&mut g, 103),
        permanent(&mut g, 104),
    ];
    let choices = g.choices_free;
    for (source, count) in [(0usize, 4u8), (1, 3), (2, 3)] {
        for _ in 0..count {
            ability(&mut g, &mut d, sources[source], source as u8, None)
                .expect("a shared source row");
        }
    }
    let (refs, n) = rows(&g);
    assert_eq!(
        (&refs[..n], n),
        (&[4, 3, 3][..], 3),
        "one row per departure"
    );
    ability(&mut g, &mut d, sources[3], 0, None).expect("the eleventh ability fits (CR 602.2a)");
    let (refs, n) = rows(&g);
    assert_eq!(
        (&refs[..n], n),
        (&[4, 3, 3, 1][..], 4),
        "a fourth departure"
    );
    assert_eq!(g.choices_free, choices, "no `choices` run was taken");
}

/// (b) Eleven distinct departed sources, one ability each: eleven rows. Sharing
/// equal images does not help here; the `Lki` table sizes this, not a pool.
#[test]
fn eleven_departures_hold_eleven_rows() {
    let (mut g, mut d) = game();
    let sources: [_; 11] = core::array::from_fn(|i| permanent(&mut g, 101 + i as u16));
    for src in sources {
        ability(&mut g, &mut d, src, 0, None).expect("a row per departure");
    }
    let (refs, n) = rows(&g);
    assert_eq!(n, 11);
    assert!(
        refs[..n].iter().all(|&r| r == 1),
        "one holder each: {refs:?}"
    );
    assert_eq!(g.lki_spill_pool.used, 0, "no facts word, no spill entry");
}

/// (c) CR 113.7a, D17: the last `PopStack` frees the row it held and the
/// spill entry its facts word took.
#[test]
fn pop_stack_releases_an_activated_ability_row() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let word = 1u64 << 8 | 3 << 24;
    let ab = ability(&mut g, &mut d, src, 0, Some(word)).expect("the source row");
    let (row, _) = rows(&g);
    assert_eq!(row[0], 1, "one holder");
    let (id, low) = facts_entry(&g).expect("a facts entry");
    assert_eq!(low, word & 0xffff);

    let batch = next_batch(&mut *g).unwrap();
    let pop = Event::new(K::PopStack, batch)
        .with_a(ab.to_u32())
        .with_cause(Cause::Resolve as u8);
    em(&mut g, &mut d, pop, &[]).expect("the ability resolves");
    let (_, n) = rows(&g);
    assert_eq!(n, 0, "the row is free again");
    assert_eq!(g.lki_spill_pool.used, 0, "its spill entry is free again");
    assert_eq!(g.lki_spill_pool.free, id as u16);
}

/// (d) CR 707.10, D17: a copy takes one reference on the original's row and
/// holds it in its own `cast_flags`.
#[test]
fn copy_stack_takes_a_reference_on_an_activated_ability_row() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let ab = ability(&mut g, &mut d, src, 0, None).expect("the source row");
    let free = ObjRef {
        slot: free_slot(&g),
        incarnation: 1,
    };
    let batch = next_batch(&mut *g).unwrap();
    let copy = Event::new(K::CopyStack, batch)
        .with_seat(1)
        .with_a(free.to_u32())
        .with_b(ab.to_u32());
    em(&mut g, &mut d, copy, &[]).expect("a copy of an activated ability");
    let (refs, n) = rows(&g);
    assert_eq!((&refs[..n], n), (&[2][..], 1), "two holders, one row");
    let row = usize::from(free.slot);
    assert_eq!(
        g.slots[row].cast_flags & gx_state::event::push_ability::LKI_MASK,
        1,
        "the copy holds row 0 + 1"
    );
}

/// (e) D-ARCH1: the shared row carries one facts word, and every holder of it
/// reads that word.
#[test]
fn a_facts_word_rides_the_shared_row() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let word = 1u64 << 8 | 2 << 24;
    ability(&mut g, &mut d, src, 0, Some(word)).expect("the first holder");
    ability(&mut g, &mut d, src, 0, Some(word)).expect("the second holder");
    let (refs, n) = rows(&g);
    assert_eq!((&refs[..n], n), (&[2][..], 1), "one row, two holders");
    assert_eq!(g.lki_spill_pool.used, 1, "one entry for the row");
    assert_eq!(facts_entry(&g).expect("a facts entry").1, word & 0xffff);
    assert_eq!(lki_row_facts(&g.lki[0], &g.lki_spill), Some(word));
}

/// (f) A holder that already holds a row takes no second one: the fold writes
/// nothing at all (a byte-equal store).
#[test]
fn a_second_source_lki_on_a_holder_writes_nothing() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let ab = ability(&mut g, &mut d, src, 0, None).expect("the source row");
    let batch = next_batch(&mut *g).unwrap();
    let snap = *g;
    let again = Event::new(K::SourceLki, batch)
        .with_a(0)
        .with_b(ab.to_u32());
    let second = image(&g, src, 1);
    em(&mut g, &mut d, again, &second).expect("a second image is ignored");
    assert!(*g == snap, "the store is byte-equal");
}

/// (g) `SourceLki` refuses a `b` that is not a live stack ability, an image
/// whose `old` is not that ability's source, and a payload too short for the
/// image.
#[test]
fn bad_operands_refuse() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let other = permanent(&mut g, 102);
    let ab = ability(&mut g, &mut d, src, 0, None).expect("the source row");
    let slot = usize::from(ab.slot);
    let held = g.slots[slot].cast_flags;
    let bad = |g: &mut St, d: &mut Dv, ev: Event, p: &[u16]| {
        assert_eq!(
            em(g, d, ev, p).err(),
            Some(EmitError::BadOperand(K::SourceLki)),
            "{ev:?}"
        );
    };
    let batch = next_batch(&mut *g).unwrap();
    let row = |b: u32| Event::new(K::SourceLki, batch).with_a(0).with_b(b);
    let img = image(&g, src, 0);
    // `b` names a permanent, not a stack ability.
    bad(&mut g, &mut d, row(other.to_u32()), &img);
    // `b` names nothing: `live` refuses it as stale, as every fold does.
    assert_eq!(
        em(&mut g, &mut d, row(0), &img).err(),
        Some(EmitError::Stale(0))
    );
    // The image is another object's departure.
    let foreign = image(&g, other, 0);
    bad(&mut g, &mut d, row(ab.to_u32()), &foreign);
    // The payload stops inside the image.
    bad(&mut g, &mut d, row(ab.to_u32()), &img[..TRIG_LKI_WORDS - 1]);
    // Nothing above wrote: the ability still holds exactly the setup's row.
    assert_eq!(g.slots[slot].cast_flags, held, "the holder is unchanged");
    assert_eq!(rows(&g).1, 1, "only the setup's row");
}

/// (h) Undo: a `SourceLki` under an open mark, rolled back, leaves the store
/// byte-equal (D6).
#[test]
fn source_lki_rolls_back_byte_equal() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, 101);
    let other = permanent(&mut g, 102);
    ability(&mut g, &mut d, src, 0, None).expect("the setup's row");
    // A second ability, pushed but with no row yet: the fold under the mark is
    // the first event to take one.
    let batch = next_batch(&mut *g).unwrap();
    let free = u32::from(free_slot(&g));
    let ab = em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(free)
            .with_b(other.to_u32())
            .with_c(1)
            .with_flags(ACTIVATED_FLAG),
        &[],
    )
    .expect("a second ability");
    let word = 1u64 << 8 | 3 << 24;
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mut p = [0u16; TRIG_LKI_WORDS + reg::WORDS];
    p[..TRIG_LKI_WORDS].copy_from_slice(&image(&g, other, 5));
    p[TRIG_LKI_WORDS..].copy_from_slice(&to_words(word));
    let batch = next_batch(&mut *g).unwrap();
    let ev = Event::new(K::SourceLki, batch)
        .with_a(0)
        .with_b(ab.to_u32())
        .with_cause(1);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &p).expect("a second departure");
    assert_eq!(rows(&g).1, 2, "a new row for a new image");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).expect("rollback");
    assert!(*g == snap, "the store is byte-equal");
    assert_eq!(g.lki_spill_pool.used, 0, "no facts entry survives");
}

/// An activated ability of `src` whose cost named `named` in its first choice
/// word (CR 602.2b), as `power_x` writes it.
fn ability_naming(g: &mut St, d: &mut Dv, src: ObjRef, named: ObjRef) -> ObjRef {
    let ab = ability_bare(g, d, src);
    let batch = next_batch(&mut *g).unwrap();
    let w = Event::new(K::StackWord, batch)
        .with_a(ab.to_u32())
        .with_b(named.to_u32())
        .with_c(gx_state::event::stack_word::c(
            gx_state::event::stack_word::CHOICES,
            0,
            1,
        ));
    em(g, d, w, &[]).expect("the named object");
    ab
}

fn ability_bare(g: &mut St, d: &mut Dv, src: ObjRef) -> ObjRef {
    let batch = next_batch(&mut *g).unwrap();
    let a = u32::from(free_slot(g));
    em(
        g,
        d,
        Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(a)
            .with_b(src.to_u32())
            .with_c(1)
            .with_flags(ACTIVATED_FLAG),
        &[],
    )
    .expect("an activated ability")
}

/// `SourceLki` of `departed`'s image on `ab`, cause bit 1 (the named object).
fn paid_lki(g: &mut St, d: &mut Dv, ab: ObjRef, departed: ObjRef) -> Result<ObjRef, EmitError> {
    lki_as(g, d, ab, departed, source_lki_cause::PAID)
}

/// `SourceLki` of `departed`'s image on `ab` with cause `cause`.
fn lki_as(
    g: &mut St,
    d: &mut Dv,
    ab: ObjRef,
    departed: ObjRef,
    cause: u8,
) -> Result<ObjRef, EmitError> {
    let p = image(g, departed, 7);
    let batch = next_batch(&mut *g).unwrap();
    let ev = Event::new(K::SourceLki, batch)
        .with_a(0)
        .with_b(ab.to_u32())
        .with_cause(cause);
    em(g, d, ev, &p)
}

/// (f) CR 608.2h, 602.2b, 702.184a: the object a cost named, once it has left,
/// is held in the ability's `pile`, not its `cast_flags`; `CopyStack` takes
/// one more reference and each `PopStack` releases its own; an image of
/// another object is refused, and a second image writes nothing.
#[test]
fn the_object_a_cost_named_is_held_in_pile_and_released() {
    use gx_state::event::push_ability::LKI_MASK;
    let (mut g, mut d) = game();
    let (src, tapped, other) = (
        permanent(&mut g, 101),
        permanent(&mut g, 102),
        permanent(&mut g, 103),
    );
    let ab = ability_naming(&mut g, &mut d, src, tapped);
    assert!(
        matches!(paid_lki(&mut g, &mut d, ab, other), Err(EmitError::BadOperand(_))),
        "an object the cost did not name is refused"
    );
    paid_lki(&mut g, &mut d, ab, tapped).expect("the named object's row");
    let si = usize::from(ab.slot);
    assert_eq!(g.slots[si].pile & LKI_MASK, 1, "row 0 + 1 in pile");
    assert_eq!(g.slots[si].cast_flags & LKI_MASK, 0, "the source's field is its own");
    paid_lki(&mut g, &mut d, ab, tapped).expect("a second image writes nothing");
    assert_eq!(rows(&g).0[0], 1, "one holder");

    let free = ObjRef {
        slot: free_slot(&g),
        incarnation: 0,
    };
    let batch = next_batch(&mut *g).unwrap();
    let copy = Event::new(K::CopyStack, batch)
        .with_seat(1)
        .with_a(free.to_u32())
        .with_b(ab.to_u32());
    em(&mut g, &mut d, copy, &[]).expect("a copy");
    assert_eq!(rows(&g).0[0], 2, "the copy takes a reference");
    assert_eq!(g.slots[usize::from(free.slot)].pile & LKI_MASK, 1);

    for stack_obj in [ab, ObjRef::from_u32(ab_copy(&g, free.slot))] {
        let batch = next_batch(&mut *g).unwrap();
        let pop = Event::new(K::PopStack, batch)
            .with_a(stack_obj.to_u32())
            .with_cause(Cause::Resolve as u8);
        em(&mut g, &mut d, pop, &[]).expect("pop");
    }
    assert_eq!(rows(&g).1, 0, "the last pop frees the row");
}

/// The copy's `ObjRef` in slot `slot`.
fn ab_copy(g: &St, slot: u16) -> u32 {
    ObjRef {
        slot,
        incarnation: g.slots[usize::from(slot)].incarnation,
    }
    .to_u32()
}

/// (g) CR 608.2h, 303.4: the object an ability's source was attached to, once it has left,
/// takes the ability's second row, marked as the host's: in `pile` of an activated ability
/// and in `cast_x` of a triggered one. An object that is not the host is refused, a second
/// image writes nothing, and the last `PopStack` frees the row.
#[test]
fn the_host_of_the_source_is_held_and_released() {
    for activated in [true, false] {
        let (mut g, mut d) = game();
        let [src, host, other] = [101, 102, 103].map(|c| permanent(&mut g, c));
        g.slots[usize::from(src.slot)].attached = host.to_u32();
        let ab = ability_bare(&mut g, &mut d, src);
        let si = usize::from(ab.slot);
        if !activated {
            g.slots[si].cast_flags = 0;
        }
        let mut put = |g: &mut St, o| lki_as(g, &mut d, ab, o, source_lki_cause::HOST);
        assert!(matches!(put(&mut g, other), Err(EmitError::BadOperand(_))));
        assert_eq!(ability_host_row(&g.slots[si]), None);
        put(&mut g, host).expect("the host's row");
        put(&mut g, host).expect("a second image writes nothing");
        assert_eq!(rows(&g).0[0], 1, "one holder");
        let s = g.slots[si];
        assert_eq!(ability_host_row(&s), Some(0));
        assert_eq!(s.cast_x, u16::from(!activated), "row + 1 on a triggered ability");
        let batch = next_batch(&mut *g).unwrap();
        let pop = Event::new(K::PopStack, batch)
            .with_a(ab.to_u32())
            .with_cause(Cause::Resolve as u8);
        em(&mut g, &mut d, pop, &[]).expect("pop");
        assert_eq!(rows(&g).1, 0, "the last pop frees the row");
    }
}

/// (h) CR 608.2h, 123.4: the stickers of a source are kept with its row when the event asks, ascending, whatever order
/// they were put in; without the question none are, and the pool that lacks the room stops with nothing written.
#[test]
fn the_stickers_of_the_source_are_held_and_released() {
    use gx_state::event::emit::{lki_row_stickers, sticker::operand};
    let (sheet, other) = (40, 41);
    let kept = |g: &St| lki_row_stickers(&g.lki[0], &g.lki_spill).collect::<Vec<_>>();
    for asks in [true, false] {
        let (mut g, mut d) = game();
        let src = permanent(&mut g, 101);
        let put = [(other, 0), (sheet, 8), (sheet, 1), (other, 9)];
        for (card, number) in put {
            let batch = next_batch(&mut *g).unwrap();
            let ev = Event::new(K::StickerPut, batch).with_seat(0).with_a(src.to_u32());
            em(&mut g, &mut d, ev.with_c(operand(card, number)), &[]).expect("a sticker");
        }
        let ab = ability_bare(&mut g, &mut d, src);
        let free = g.lki_spill_pool.used;
        let cause = if asks { source_lki_cause::STICKERS } else { 0 };
        lki_as(&mut g, &mut d, ab, src, cause).expect("the source's row");
        let mut want: Vec<u32> = put.iter().map(|x| operand(x.0, x.1)).collect();
        want.sort_unstable();
        assert_eq!(kept(&g), if asks { want } else { Vec::new() });
        let batch = next_batch(&mut *g).unwrap();
        let pop = Event::new(K::PopStack, batch)
            .with_a(ab.to_u32())
            .with_cause(Cause::Resolve as u8);
        em(&mut g, &mut d, pop, &[]).expect("pop");
        assert_eq!(rows(&g).1, 0, "the last pop frees the row");
        assert_eq!(g.lki_spill_pool.used, free, "and its stickers");
    }
}
