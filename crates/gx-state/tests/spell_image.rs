//! The image of a spell that left the stack under an ability that copies it
//! (CR 608.2h, 707.10, 400.7; `lki_spill_kind::SPELL`): the `GroupLki` that
//! keeps X, the cast flags, the routine, the cast-as mode, the choices and the
//! targets as the spell last held them, and the pool coming back as it was on
//! release and on undo; and that of an activated ability, which keeps the rows
//! it held too (`lki_spill_kind::ABILITY`). Every emit runs armed with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, group_lki_cause, lki_row_ability, lki_row_spell,
    lki_to_bytes, pend, pending_to_bytes, stack_word, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Dv = n4::Derived;

/// Permanents 0 and 1 and the spell in slot 2: X = 3, cast flags 0x21, cast-as
/// 2, routine 7, targets (a player, permanent 1) and one choice word (2).
fn game(extra_choices: usize) -> (Box<St>, Box<Dv>, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let bf = zone::battlefield(4);
    for i in 0..2u16 {
        g.create(i, 100 + i, 0, 0, bf, Pos::Bottom).unwrap();
    }
    let spell = g
        .create(2, 120, 0, 0, zone::stack(4), Pos::Top)
        .expect("the spell");
    let obj1 = g.obj(1).unwrap();
    g.targets[0] = ObjRef::from_u32(3);
    g.targets[1] = obj1;
    g.targets_free[0] &= !0b11;
    let nc = 1 + extra_choices;
    g.choices[0] = 2;
    for i in 1..nc {
        g.choices[i] = 100 + i as u32;
    }
    g.choices_free[0] &= !((1u32 << nc) - 1);
    let s = &mut g.slots[2];
    s.cast_x = 3;
    s.cast_flags = 0x21;
    s.cast_as = 2;
    s.stack_ability = 7;
    s.targets_at = stack_word::at(0, 2);
    s.choice_at = stack_word::at(0, nc);
    (g, Box::new(Dv::ZERO), spell)
}

fn em<J: gx_state::journal::Journal>(
    g: &mut St,
    d: &mut Dv,
    ev: Event,
    p: &[u16],
) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
}

/// A pending trigger of permanent 0 whose event group is the spell.
fn pend_trigger(g: &mut St, d: &mut Dv, spell: ObjRef) {
    let p = Pending {
        source: g.obj(0).unwrap().to_u32(),
        subject: spell.to_u32(),
        ability: 1,
        source_lki: gx_state::event::emit::NO_LKI,
        subject_lki: gx_state::event::emit::NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; 32];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let mut n = TRIG_RECORD_WORDS;
    w[n] = 1;
    let raw = spell.to_u32();
    (w[n + 1], w[n + 2]) = (raw as u16, (raw >> 16) as u16);
    n += 3;
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP);
    em::<NoJournal>(g, d, ev, &w[..n]).unwrap();
}

/// The `GroupLki` of the spell leaving, with or without the asker's bit.
fn depart(g: &mut St, d: &mut Dv, spell: ObjRef, spill: bool) -> Result<ObjRef, EmitError> {
    let rec = Lki {
        old: spell.to_u32(),
        from: zone::stack(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    let cause = group_lki_cause::PENDING
        | if spill { group_lki_cause::SPELL } else { 0 };
    let batch = next_batch(&mut *g).unwrap();
    let ev = Event::new(K::GroupLki, batch).with_cause(cause).with_c(0);
    em::<NoJournal>(g, d, ev, &w)
}

#[test]
fn a_departing_spell_keeps_its_image() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    let armed = gx_alloc::check::arm();
    depart(&mut g, &mut d, spell, true).unwrap();
    let img = lki_row_spell(&g.lki[0], &g.lki_spill).expect("an image");
    assert_eq!((img.cast_x, img.cast_flags, img.cast_as, img.routine), (3, 0x21, 2, 7));
    assert_eq!(img.choices(), &[2]);
    assert_eq!(img.targets(), &[3, g.obj(1).unwrap().to_u32()]);
    assert_eq!(g.lki_spill_pool.used, 2, "five words take two entries");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_spell_no_copy_ability_names_keeps_no_image() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, false).unwrap();
    assert!(lki_row_spell(&g.lki[0], &g.lki_spill).is_none());
    assert_eq!(g.lki_spill_pool.used, 0, "a spell no copy routine names takes no entry");
}

#[test]
fn releasing_the_row_returns_every_entry() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, true).unwrap();
    assert_eq!(g.lki_spill_pool.used, 2);
    let drop = Event::new(K::TriggerPut, 3)
        .with_cause(trig_put::DROP)
        .with_c(0);
    em::<NoJournal>(&mut g, &mut d, drop, &[]).unwrap();
    assert_eq!(g.lki_spill_pool.used, 0);
    assert!(zone::bit(&g.lki_free, 0));
}

#[test]
fn undo_leaves_the_pool_as_it_was() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    let before = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    depart_undo(&mut g, &mut d, spell);
    assert_eq!(g.lki_spill_pool.used, 2);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == before, "the pool's bytes are as they were");
}

fn depart_undo(g: &mut St, d: &mut Dv, spell: ObjRef) {
    let rec = Lki {
        old: spell.to_u32(),
        from: zone::stack(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    let ev = Event::new(K::GroupLki, 9)
        .with_cause(group_lki_cause::PENDING | group_lki_cause::SPELL)
        .with_c(0);
    em::<Undo>(g, d, ev, &w).unwrap();
}

/// 24 words are the most: 22 for the choices and targets. One more is a
/// capacity stall, never a shortened list.
#[test]
fn an_image_past_the_pool_is_a_stall() {
    let (mut g, mut d, spell) = game(19);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, true).unwrap();
    assert_eq!(g.lki_spill_pool.used, 8, "24 words fill eight entries");
    let (mut g, mut d, spell) = game(20);
    pend_trigger(&mut g, &mut d, spell);
    assert!(matches!(
        depart(&mut g, &mut d, spell, true),
        Err(EmitError::Capacity(_))
    ));
    assert_eq!(g.lki_spill_pool.used, 0);
}

/// The cast-as mode is whole in the image: the modes past the first sixteen
/// (madness, suspend, foretell, plot and the later permissions) are spells
/// that can leave the stack like any other, never a stall.
#[test]
fn every_cast_as_mode_is_kept() {
    for mode in [0u8, 15, 16, 23, 63] {
        let (mut g, mut d, spell) = game(0);
        g.slots[2].cast_as = mode;
        pend_trigger(&mut g, &mut d, spell);
        depart(&mut g, &mut d, spell, true).unwrap_or_else(|e| panic!("mode {mode}: {e:?}"));
        let img = lki_row_spell(&g.lki[0], &g.lki_spill).expect("an image");
        assert_eq!((img.cast_as, img.routine), (mode, 7));
        assert_eq!(img.choices(), &[2]);
        assert_eq!(img.targets(), &[3, g.obj(1).unwrap().to_u32()]);
    }
}

/// `CopyStack` of the departed spell `spell` from LKI row 0, into free slot 3,
/// controlled by seat 1.
fn copy_held(g: &mut St, d: &mut Dv, spell: ObjRef) -> Result<ObjRef, EmitError> {
    let copy = ObjRef {
        slot: 3,
        incarnation: g.slots[3].incarnation,
    };
    let ev = Event::new(K::CopyStack, 20)
        .with_a(copy.to_u32())
        .with_b(spell.to_u32())
        .with_seat(1)
        .with_c(0)
        .with_cause(gx_state::event::emit::copies::copy_cause::HELD);
    em::<NoJournal>(g, d, ev, &[])
}

#[test]
fn a_copy_from_the_row_has_the_image() {
    let (mut g, mut d, spell) = game(1);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, true).unwrap();
    let used = g.lki_spill_pool.used;
    let armed = gx_alloc::check::arm();
    copy_held(&mut g, &mut d, spell).unwrap();
    assert_eq!(armed.disarm(), 0);
    let c = &g.slots[3];
    assert_eq!((c.cast_x, c.cast_flags, c.cast_as, c.stack_ability), (3, 0x21, 2, 7));
    assert_eq!(c.zone, zone::stack(4));
    let (first, n) = stack_word::run(c.targets_at).expect("the targets");
    assert_eq!(
        g.targets[first..first + n]
            .iter()
            .map(|t| t.to_u32())
            .collect::<Vec<_>>(),
        [3, g.obj(1).unwrap().to_u32()]
    );
    let (first, n) = stack_word::run(c.choice_at).expect("the choices");
    assert_eq!(&g.choices[first..first + n], &[2, 101]);
    assert_eq!(g.lki_spill_pool.used, used, "the copy holds no reference to the row");
}

#[test]
fn a_row_without_an_image_makes_no_copy() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, false).unwrap();
    assert!(copy_held(&mut g, &mut d, spell).is_err());
}

#[test]
fn undo_of_a_copy_from_the_row_leaves_the_store_as_it_was() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, true).unwrap();
    let before = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let copy = ObjRef {
        slot: 3,
        incarnation: g.slots[3].incarnation,
    };
    let ev = Event::new(K::CopyStack, 21)
        .with_a(copy.to_u32())
        .with_b(spell.to_u32())
        .with_seat(1)
        .with_c(0)
        .with_cause(gx_state::event::emit::copies::copy_cause::HELD);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(g.slots[3].zone, zone::stack(4));
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == before, "the store's bytes are as they were");
}

/// CR 707.2, 708.2, 708.5: a copy of a face-down spell that left the stack has the profile alone:
/// its slot holds no card number, and taking it back leaves nothing.
#[test]
fn a_copy_of_a_departed_face_down_spell_names_no_card() {
    let (mut g, mut d, spell) = game(0);
    pend_trigger(&mut g, &mut d, spell);
    depart(&mut g, &mut d, spell, true).unwrap();
    let at = core::mem::offset_of!(ChEntry, copy);
    let base = u32::from(g.slots[2].card) | 0x81 << 16;
    g.lki[0].chars_copy[at..at + 4].copy_from_slice(&base.to_le_bytes());
    let before = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let ev = Event::new(K::CopyStack, 21)
        .with_a(ObjRef { slot: 3, incarnation: g.slots[3].incarnation }.to_u32())
        .with_b(spell.to_u32())
        .with_seat(1)
        .with_c(0)
        .with_cause(gx_state::event::emit::copies::copy_cause::HELD);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    let c = &g.slots[3];
    assert_eq!((c.card, c.face, c.cast_as, c.base), (0, 0x81, 0, 0x81 << 16));
    assert_eq!(c.status & zone::status::FACE_DOWN, 0, "a copy is face up");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == before, "the store's bytes are as they were");
}

/// [`game`] with an activated ability of a source that left (row 4) whose cost paid an object that left
/// (row 5, or row 4 again) in place of the spell; its event amount is 9.
fn ability_game(paid_row: u16) -> (Box<St>, Box<Dv>, ObjRef, u32) {
    let (mut g, d, ability) = game(0);
    let source = ObjRef { slot: 9, incarnation: 1 }.to_u32();
    for row in [4u16, 5] {
        let k = usize::from(row);
        let old = ObjRef { slot: 5 + row, incarnation: 1 }.to_u32();
        g.lki[k] = Lki { old, refs: 0, ..Lki::ZERO };
        zone::set_bit(&mut g.lki_free, k, row != 4 && row != paid_row);
    }
    g.lki[4].refs += 1;
    g.lki[usize::from(paid_row)].refs += 1;
    let s = &mut g.slots[2];
    s.stack_source = source;
    s.cast_flags = gx_state::event::push_ability::ACTIVATED | 5;
    s.pile = paid_row + 1;
    s.counters_1 = 9;
    (g, d, ability, source)
}

/// Emits `ev` twice, the first time taken back: the store is then as it was, byte for byte.
fn twice(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) {
    let before = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(g, &()).unwrap();
    em::<Undo>(g, d, ev, p).unwrap();
    rollback::<Undo, (), St>(g, d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == *before, "{ev:?} taken back leaves the store as it was");
    em::<NoJournal>(g, d, ev, p).unwrap();
}

fn pop(obj: ObjRef, batch: u16) -> Event {
    Event::new(K::PopStack, batch)
        .with_a(obj.to_u32())
        .with_cause(zone::Cause::Counter as u8)
}

fn free(g: &St, row: usize) -> bool {
    zone::bit(&g.lki_free, row)
}

/// CR 608.2h, 707.10, D17: an ability that left keeps its source, its amount and the rows it held. They last as
/// long as the image or a copy made of it, and no longer, whichever goes first.
#[test]
fn the_image_of_an_ability_holds_its_rows_and_lets_them_go() {
    for paid in [5u16, 4] {
        for copied in [true, false] {
            let (mut g, mut d, ability, source) = ability_game(paid);
            let refs = |g: &St| (g.lki[4].refs, g.lki[usize::from(paid)].refs);
            let one = refs(&g);
            pend_trigger(&mut g, &mut d, ability);
            let rec = Lki {
                old: ability.to_u32(),
                from: zone::stack(4),
                ..Lki::ZERO
            };
            let mut w = [0u16; TRIG_LKI_WORDS];
            assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
            let leave = Event::new(K::GroupLki, 9)
                .with_cause(group_lki_cause::PENDING | group_lki_cause::SPELL)
                .with_c(0);
            twice(&mut g, &mut d, leave, &w);
            assert_eq!(refs(&g), (2 * one.0, 2 * one.1), "the image holds them too");
            assert_eq!(g.lki_spill_pool.used, 3, "one entry more than a spell's");
            twice(&mut g, &mut d, pop(ability, 10), &[]);
            assert_eq!(refs(&g), one);
            let kept = lki_row_ability(&g.lki[0], &g.lki_spill).expect("an ability");
            assert_eq!((kept.source, kept.amount, kept.paid), (source, 9, paid + 1));

            let drop = Event::new(K::TriggerPut, 12)
                .with_cause(trig_put::DROP)
                .with_c(0);
            if copied {
                let slot = ObjRef { slot: 3, incarnation: g.slots[3].incarnation };
                let ev = Event::new(K::CopyStack, 11)
                    .with_a(slot.to_u32())
                    .with_b(ability.to_u32())
                    .with_seat(1)
                    .with_cause(gx_state::event::emit::copies::copy_cause::HELD);
                twice(&mut g, &mut d, ev, &[]);
                let c = g.slots[3];
                assert_eq!((c.stack_source, c.pile, c.counters_1), (source, paid + 1, 9));
                assert_eq!(refs(&g), (2 * one.0, 2 * one.1), "the copy holds them too");
                twice(&mut g, &mut d, drop, &[]);
                assert_eq!(refs(&g), one, "the image let them go");
                let copy = g.obj(3).expect("the copy");
                twice(&mut g, &mut d, pop(copy, 13), &[]);
            } else {
                twice(&mut g, &mut d, drop, &[]);
            }
            assert!(free(&g, 0) && free(&g, 4) && free(&g, 5), "no row is left");
            assert_eq!(g.lki_spill_pool.used, 0, "no entry is left");
        }
    }
}

/// CR 113.7a, 608.2h: the source leaves after its ability did. The image that waits for it takes the row, once,
/// and lets it go; a second leaving object of another number writes nothing.
#[test]
fn the_image_of_an_ability_takes_the_row_of_a_source_that_leaves_later() {
    let (mut g, mut d, ability) = game(0);
    let source = g.obj(1).unwrap();
    let s = &mut g.slots[2];
    s.stack_source = source.to_u32();
    s.cast_flags = gx_state::event::push_ability::ACTIVATED;
    pend_trigger(&mut g, &mut d, ability);
    depart(&mut g, &mut d, ability, true).unwrap();
    em::<NoJournal>(&mut g, &mut d, pop(ability, 10), &[]).unwrap();
    let leave = |old: ObjRef| {
        let rec = Lki {
            old: old.to_u32(),
            from: zone::battlefield(4),
            to: zone::graveyard(0),
            ..Lki::ZERO
        };
        let mut w = [0u16; TRIG_LKI_WORDS];
        assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
        w
    };
    let ev = Event::new(K::GroupLki, 11)
        .with_cause(group_lki_cause::PENDING)
        .with_c(0);
    let before = Box::new(*g);
    let other = ObjRef { slot: 1, incarnation: source.incarnation + 1 };
    em::<NoJournal>(&mut g, &mut d, ev, &leave(other)).unwrap();
    assert!(*g == *before, "another object is not its source");
    twice(&mut g, &mut d, ev, &leave(source));
    let img = lki_row_spell(&g.lki[0], &g.lki_spill).expect("an image");
    assert_eq!(img.cast_flags & gx_state::event::push_ability::LKI_MASK, 2, "row 1");
    assert_eq!((g.lki[1].old, g.lki[1].refs), (source.to_u32(), 1));
    let after = Box::new(*g);
    em::<NoJournal>(&mut g, &mut d, ev, &leave(source)).unwrap();
    assert!(*g == *after, "it has the row already");
    let drop = Event::new(K::TriggerPut, 12)
        .with_cause(trig_put::DROP)
        .with_c(0);
    twice(&mut g, &mut d, drop, &[]);
    assert!(free(&g, 0) && free(&g, 1), "no row is left");
    assert_eq!(g.lki_spill_pool.used, 0, "no entry is left");
}

/// CR 707.10, 608.2h: a spell holding a paid-cost LKI row (`stack_source == 0`, `pile = row + 1`)
/// keeps that row on its held image when it leaves the stack, gives it to each copy (including
/// several copies), ignores spell `cast_flags` as an LKI row, restores cleanly on undo (`twice`),
/// and frees the paid row exactly once when the last holder goes.
#[test]
fn the_image_of_a_spell_holds_its_paid_row_across_copies_and_undo() {
    for copies in [0usize, 1, 2] {
        let (mut g, mut d, spell) = game(0);
        let paid: u16 = 5;
        g.lki_free[0] &= !(1u32 << paid);
        g.lki[usize::from(paid)] = Lki {
            old: 0x0001_0007,
            from: zone::battlefield(4),
            to: zone::graveyard(0),
            refs: 1,
            ..Lki::ZERO
        };
        let s = &mut g.slots[2];
        s.stack_source = 0;
        s.pile = paid + 1;
        // Non-zero spell cast_flags (not an LKI row!) must not be treated as a source row.
        s.cast_flags = 0x0005;
        pend_trigger(&mut g, &mut d, spell);
        let rec = Lki {
            old: spell.to_u32(),
            from: zone::stack(4),
            ..Lki::ZERO
        };
        let mut w = [0u16; TRIG_LKI_WORDS];
        assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
        let leave = Event::new(K::GroupLki, 9)
            .with_cause(group_lki_cause::PENDING | group_lki_cause::SPELL)
            .with_c(0);
        twice(&mut g, &mut d, leave, &w);
        assert_eq!(g.lki[usize::from(paid)].refs, 2, "image holds paid row");
        let counter = Event::zone_move(
            10,
            spell.to_u32(),
            zone::pack_dest(zone::graveyard(0), zone::Pos::Top),
            zone::Cause::Counter,
        );
        twice(&mut g, &mut d, counter, &[]);
        assert_eq!(g.lki[usize::from(paid)].refs, 1, "image still holds paid row");
        let kept = lki_row_ability(&g.lki[0], &g.lki_spill).expect("spell extra entry");
        assert_eq!((kept.source, kept.paid), (0, paid + 1));

        for k in 0..copies {
            let slot_idx = 3 + k;
            let dst = ObjRef {
                slot: slot_idx as u16,
                incarnation: g.slots[slot_idx].incarnation,
            };
            let ev = Event::new(K::CopyStack, 11 + k as u16)
                .with_a(dst.to_u32())
                .with_b(spell.to_u32())
                .with_seat(1)
                .with_cause(gx_state::event::emit::copies::copy_cause::HELD);
            twice(&mut g, &mut d, ev, &[]);
            assert_eq!(g.slots[slot_idx].stack_source, 0);
            assert_eq!(g.slots[slot_idx].pile, paid + 1);
            assert_eq!(g.slots[slot_idx].cast_flags, 0x0005);
            assert_eq!(
                g.lki[usize::from(paid)].refs,
                (2 + k) as u8,
                "each copy holds paid row"
            );
        }

        let drop = Event::new(K::TriggerPut, 20)
            .with_cause(trig_put::DROP)
            .with_c(0);
        twice(&mut g, &mut d, drop, &[]);
        assert!(free(&g, 0), "held spell image freed");
        assert_eq!(
            g.lki[usize::from(paid)].refs,
            copies as u8,
            "only live copies still hold paid row"
        );
        for k in 0..copies {
            let copy = g.obj((3 + k) as u16).expect("live copy");
            let resolve = Event::zone_move(
                21 + k as u16,
                copy.to_u32(),
                zone::pack_dest(zone::graveyard(0), zone::Pos::Top),
                zone::Cause::Resolve,
            );
            twice(&mut g, &mut d, resolve, &[]);
        }
        assert!(free(&g, usize::from(paid)), "paid row freed when last holder goes");
        assert_eq!(g.lki_spill_pool.used, 0, "no spill entry leaked");
    }
}
