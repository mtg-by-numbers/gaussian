//! `emit`: every folded kind writes only its write-set, sets dirty and bumps
//! generations; unsupported kinds and bad operands change nothing; batches,
//! zone-move classes and the `Full` log interface (docs/hld/03-events-journal.md
//! "Algorithms", "Event batches", "Bucket keys", "Invariants and verify"; D4, D5, D11).

gx_alloc::install!();

use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    self, Event, EventKind, Purpose, SourceFlag, WRITES, bucket, counter, designation, emit,
    emit_batch, facet, next_batch, open_mark, rollback, tally,
};
use gx_state::journal::{Full, NoJournal, Undo};

#[path = "emit_folds/full_log.rs"]
mod full_log;
use full_log::Log;
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

fn boxed() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    (g, Box::new(Dv::ZERO))
}

/// Emits under `NoJournal` and checks the write-set: no facet outside `WRITES[kind]` changed,
/// and an error changed nothing.
fn checked(g: &mut St, d: &mut Dv, ev: Event, payload: &[u16]) -> Result<ObjRef, event::EmitError> {
    let before = *g;
    let r = emit::<NoJournal, (), St>(g, d, &mut (), &ev, payload);
    match r {
        Ok(_) => {
            let t = before.touched(g);
            assert_eq!(
                t & !WRITES[ev.kind as usize],
                0,
                "kind {} wrote {t:#x}",
                ev.kind
            );
        }
        Err(_) => assert!(before == *g, "a failed emit changed the store"),
    }
    r
}

fn create(g: &mut St, d: &mut Dv, slot: u16, card: u16, owner: u8, to: u8, pos: Pos) -> ObjRef {
    let ev = Event::zone_move(0, slot as u32, pack_dest(to, pos), Cause::Create)
        .with_b(card as u32 | (owner as u32) << 24);
    checked(g, d, ev, &[]).unwrap()
}

/// A four-seat game: 10 cards in each library, 2 in each hand, 3 creatures on the battlefield.
fn game() -> (Box<St>, Box<Dv>) {
    let (mut g, mut d) = boxed();
    let mut slot = 0;
    for s in 0..4u8 {
        for _ in 0..10 {
            create(
                &mut g,
                &mut d,
                slot,
                100 + slot,
                s,
                zone::library(s as usize),
                Pos::Bottom,
            );
            slot += 1;
        }
        for _ in 0..2 {
            create(
                &mut g,
                &mut d,
                slot,
                100 + slot,
                s,
                zone::hand(s as usize),
                Pos::Bottom,
            );
            slot += 1;
        }
    }
    for _ in 0..3 {
        create(
            &mut g,
            &mut d,
            slot,
            100 + slot,
            0,
            zone::battlefield(4),
            Pos::Bottom,
        );
        slot += 1;
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

/// Every folded kind keeps to its write-set and sets dirty its subject (03 "Algorithms").
#[test]
fn each_fold_writes_only_its_write_set() {
    let (mut g, mut d) = game();
    let creature = 48;
    let armed = gx_alloc::check::arm();
    let a = obj(&g, creature);
    checked(&mut g, &mut d, Event::tap(1, a), &[]).unwrap();
    assert_ne!(g.slots[creature as usize].status & status::TAPPED, 0);
    checked(&mut g, &mut d, Event::untap(1, a), &[]).unwrap();
    let dmg = Event::new(EventKind::MarkDamage, 1)
        .with_a(a)
        .with_c(3)
        .with_flags(1);
    checked(&mut g, &mut d, dmg, &[]).unwrap();
    assert_eq!(g.slots[creature as usize].damage, 3);
    assert_ne!(g.slots[creature as usize].status & status::DEATHTOUCHED, 0);
    checked(
        &mut g,
        &mut d,
        Event::new(EventKind::ClearDamage, 1).with_a(a),
        &[],
    )
    .unwrap();
    assert_eq!(g.slots[creature as usize].damage, 0);
    checked(&mut g, &mut d, Event::gain_life(1, 2, 5, 0), &[]).unwrap();
    checked(&mut g, &mut d, Event::lose_life(1, 2, 2, 0), &[]).unwrap();
    assert_eq!({ g.seats[2].life }, 3);
    assert_eq!(g.history[2][tally::LIFE_GAINED], 5);
    assert_eq!(g.history[2][tally::LIFE_LOST], 2);
    // Four counter kinds: three inline cells, the fourth in the spill pool (01 "counter cell").
    for id in 1..=4u32 {
        let ev = Event::new(EventKind::AddCounters, 1)
            .with_a(a)
            .with_c(id | 2 << 8);
        checked(&mut g, &mut d, ev, &[]).unwrap();
    }
    let sp = g.slots[creature as usize].spill;
    assert_ne!(sp, zone::END);
    assert_eq!(g.counter_spill[sp as usize].cell, 4 | 2 << 8);
    let rm = Event::new(EventKind::RemoveCounters, 1)
        .with_a(a)
        .with_c(4 | 5 << 8);
    checked(&mut g, &mut d, rm, &[]).unwrap();
    assert_eq!(g.slots[creature as usize].spill, zone::END);
    let poison = Event::new(EventKind::AddCounters, 1)
        .with_seat(1)
        .with_c(counter::POISON as u32 | 3 << 8);
    checked(&mut g, &mut d, poison, &[]).unwrap();
    assert_eq!(g.seats[1].poison, 3);
    let mon = Event::new(EventKind::Designate, 1)
        .with_seat(3)
        .with_c(designation::MONARCH as u32);
    checked(&mut g, &mut d, mon, &[]).unwrap();
    assert_eq!(g.seats[3].designations, 1);
    let tl = Event::new(EventKind::Tally, 1)
        .with_seat(0)
        .with_c(tally::FIRST as u32 | 1 << 8);
    checked(&mut g, &mut d, tl, &[]).unwrap();
    let left = Event::new(EventKind::SeatLeaves, 1).with_b(0b1000);
    checked(&mut g, &mut d, left, &[]).unwrap();
    assert_eq!({ g.header.seat_fields }[4], 0b1000);
    // A cast from hand: PushSpell bumps the incarnation; the old ref is stale (CR 400.7, 601.2a).
    let card = obj(&g, 10);
    let spell = checked(
        &mut g,
        &mut d,
        Event::new(EventKind::PushSpell, 1).with_a(card),
        &[],
    )
    .unwrap();
    assert_eq!(g.zone_slots(zone::stack(4)), &[10]);
    assert_ne!(spell.to_u32(), card);
    assert_eq!(
        checked(&mut g, &mut d, Event::tap(1, card), &[]),
        Err(event::EmitError::Stale(card))
    );
    // Destroy: battlefield to graveyard.
    let die = Event::zone_move(
        1,
        a,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    checked(&mut g, &mut d, die, &[]).unwrap();
    assert_eq!(g.zone_slots(zone::graveyard(0)), &[creature]);
    assert_eq!(armed.disarm(), 0);
    let dv = d.regions_dirty(creature as usize);
    // `CONTROL` is the set sweep's, written only under a `Resolve` set tail;
    // `SEAT_MARKS` and `SHIELDS` are seat/pool facets, which no slot mask holds.
    let w = WRITES[EventKind::ZoneMove as usize]
        & !facet::CONTROL
        & !facet::SEAT_MARKS
        & !facet::SHIELDS;
    assert_eq!(dv & WRITES[EventKind::ZoneMove as usize], w);
}

trait DirtyOf {
    fn regions_dirty(&mut self, slot: usize) -> u64;
    fn generation_of(&mut self, bit: u8) -> u32;
}
impl DirtyOf for Dv {
    fn regions_dirty(&mut self, slot: usize) -> u64 {
        event::EmitDerived::regions(self).dirty_slot(slot)
    }
    fn generation_of(&mut self, bit: u8) -> u32 {
        event::EmitDerived::regions(self).generation(bit as usize)
    }
}

/// Draw moves the library's top card to the hand as a new object; an empty
/// library moves nothing and sets the drew-from-empty flag (CR 121.1, 704.5b).
#[test]
fn draw_moves_the_top_card_or_flags_an_empty_library() {
    let (mut g, mut d) = game();
    let top = g.zone_slots(zone::library(1))[0];
    let ev = Event::draw(1, 1, obj(&g, top));
    let gen_before = d.generation_of(facet::bit::DRAW_TALLY);
    checked(&mut g, &mut d, ev, &[]).unwrap();
    assert_eq!(*g.zone_slots(zone::hand(1)).last().unwrap(), top);
    assert_eq!(g.history[1][tally::DRAWS], 1);
    assert_eq!(d.generation_of(facet::bit::DRAW_TALLY), gen_before + 1);
    // Wrong card named: stale, nothing changes.
    let o = obj(&g, top);
    assert!(checked(&mut g, &mut d, Event::draw(1, 1, o), &[]).is_err());
    let (mut e, mut de) = boxed();
    checked(&mut e, &mut de, Event::draw(1, 0, 0), &[]).unwrap();
    assert_eq!(e.seats[0].flags & zone::DREW_EMPTY, zone::DREW_EMPTY);
}

/// `Chance` from `Rng` folds the store's own generator forward and checks the
/// value; `Shuffle` permutes the library's card identities and bumps every
/// incarnation (CR 701.24a, 705, 706; D20).
#[test]
fn chance_and_shuffle_write_the_generator_back() {
    let (mut g, mut d) = game();
    let mut r = Rng::new(g.rng().unwrap());
    let v = r.chance(Purpose::Die, 20).unwrap();
    let wrong = Event::chance(1, Purpose::Die, 20, (v + 1) % 20, SourceFlag::Rng);
    assert_eq!(
        checked(&mut g, &mut d, wrong, &[]),
        Err(event::EmitError::Divergence(EventKind::Chance))
    );
    checked(
        &mut g,
        &mut d,
        Event::chance(1, Purpose::Die, 20, v, SourceFlag::Rng),
        &[],
    )
    .unwrap();
    assert_eq!(g.rng(), Some(r.state));
    let lib: Vec<u16> = g.zone_slots(zone::library(2)).to_vec();
    let cards: Vec<u16> = lib.iter().map(|&s| g.slots[s as usize].card).collect();
    let incs: Vec<u16> = lib
        .iter()
        .map(|&s| g.slots[s as usize].incarnation)
        .collect();
    checked(
        &mut g,
        &mut d,
        Event::shuffle(1, 2, 0, SourceFlag::Rng),
        &[],
    )
    .unwrap();
    assert_eq!(
        g.zone_slots(zone::library(2)),
        &lib[..],
        "order entries stay; identities move"
    );
    let mut after: Vec<u16> = lib.iter().map(|&s| g.slots[s as usize].card).collect();
    assert_ne!(after, cards);
    after.sort();
    assert_eq!(after, cards);
    for (i, &s) in lib.iter().enumerate() {
        assert_eq!(g.slots[s as usize].incarnation, incs[i] + 1);
        assert_eq!(g.slots[s as usize].known, 0);
    }
    // A taped order is applied as given.
    let order: Vec<u16> = (0..10).rev().collect();
    let before: Vec<u16> = lib.iter().map(|&s| g.slots[s as usize].card).collect();
    checked(
        &mut g,
        &mut d,
        Event::shuffle(1, 2, 0, SourceFlag::Tape),
        &order,
    )
    .unwrap();
    let now: Vec<u16> = lib.iter().map(|&s| g.slots[s as usize].card).collect();
    assert_eq!(now, before.iter().rev().copied().collect::<Vec<_>>());
    assert!(
        checked(
            &mut g,
            &mut d,
            Event::shuffle(1, 2, 0, SourceFlag::Tape),
            &[0, 0]
        )
        .is_err()
    );
}

/// `PhaseOut` sets and `PhaseIn` clears the phased-out bit; the object stays
/// the same object in the same zone (CR 702.26d), and nothing else changes.
#[test]
fn phasing_toggles_the_phased_out_bit_and_keeps_the_object() {
    let (mut g, mut d) = game();
    let a = obj(&g, 48);
    let zone_before = g.slots[48].zone;
    for (k, out) in [(EventKind::PhaseOut, true), (EventKind::PhaseIn, false)] {
        assert_ne!(event::FOLDED & k.mask(), 0, "{k:?}");
        let r = checked(&mut g, &mut d, Event::new(k, 1).with_a(a), &[]).unwrap();
        assert_eq!(r, ObjRef::NONE);
        assert_eq!(g.slots[48].status & status::PHASED_OUT != 0, out, "{k:?}");
        assert_eq!(g.slots[48].zone, zone_before);
        assert_eq!(obj(&g, 48), a, "the same incarnation");
    }
    // A stale reference is refused and changes nothing.
    let stale = ObjRef {
        slot: 48,
        incarnation: g.obj(48).unwrap().incarnation.wrapping_add(1),
    }
    .to_u32();
    assert!(
        checked(
            &mut g,
            &mut d,
            Event::new(EventKind::PhaseOut, 1).with_a(stale),
            &[]
        )
        .is_err()
    );
}

/// `LibraryOrder` (CR 701.22a, 701.25a) rewrites one library's order and
/// nothing else: the listed cards go to the top (or the bottom) in the
/// listed order, the rest keep their relative order, no card gets a new
/// incarnation, and a bad row (a card of another library, a repeat, a
/// count past the library) changes nothing. Rolled back it restores the
/// order byte for byte. `LookAt` adds the named seats to a card's `KNOWN`
/// mask and refuses an empty or foreign mask.
#[test]
fn library_order_and_look_at_fold_and_roll_back() {
    use gx_state::event::emit::library_order::{ORDER_BOTTOM, order_head};
    let (mut g, mut d) = game();
    let lib: Vec<u16> = g.zone_slots(zone::library(1)).to_vec();
    let incs: Vec<u16> = lib
        .iter()
        .map(|&s| g.slots[s as usize].incarnation)
        .collect();
    let row = Event::new(EventKind::LibraryOrder, 1)
        .with_seat(1)
        .with_c(0);
    // Top: cards 2 and 0 become the first two, in that order.
    let top = [order_head(2, false), lib[2], lib[0]];
    let armed = gx_alloc::check::arm();
    let r = checked(&mut g, &mut d, row, &top);
    assert_eq!(armed.disarm(), 0, "the fold allocated");
    r.unwrap();
    let mut want = vec![lib[2], lib[0]];
    want.extend(lib.iter().filter(|&&s| s != lib[2] && s != lib[0]));
    assert_eq!(g.zone_slots(zone::library(1)), &want[..]);
    // Bottom: the current top card and the fourth go to the end, in order.
    let now: Vec<u16> = g.zone_slots(zone::library(1)).to_vec();
    let bot = [order_head(2, true), now[0], now[3]];
    checked(&mut g, &mut d, row, &bot).unwrap();
    let mut want: Vec<u16> = now
        .iter()
        .copied()
        .filter(|&s| s != now[0] && s != now[3])
        .collect();
    want.extend([now[0], now[3]]);
    assert_eq!(g.zone_slots(zone::library(1)), &want[..]);
    // No new object: every card keeps its incarnation.
    for (&s, &i) in lib.iter().zip(&incs) {
        assert_eq!(g.slots[s as usize].incarnation, i);
    }
    // Bad rows change nothing: another seat's card, a repeat, too many,
    // none, a stray header bit, a payload that is too short.
    let foreign = g.zone_slots(zone::library(2))[0];
    let bads: [&[u16]; 6] = [
        &[order_head(1, false), foreign],
        &[order_head(2, false), lib[1], lib[1]],
        &[order_head(11, false)],
        &[order_head(0, false)],
        &[order_head(1, false) | 0x200, lib[1]],
        &[order_head(3, true), lib[1]],
    ];
    for bad in bads {
        assert!(checked(&mut g, &mut d, row, bad).is_err(), "{bad:?}");
    }
    assert_eq!(ORDER_BOTTOM, 0x100);
    // Rolled back: the order is back, byte for byte.
    let mut log = ();
    let before = g.zone_slots(zone::library(1)).to_vec();
    let slots = g.slots.to_vec();
    let h = open_mark::<Undo, (), St>(&mut g, &log).unwrap();
    let w = [order_head(3, false), before[5], before[7], before[1]];
    emit::<Undo, (), St>(&mut g, &mut d, &mut log, &row, &w).unwrap();
    let w = [order_head(2, true), before[0], before[5]];
    emit::<Undo, (), St>(&mut g, &mut d, &mut log, &row, &w).unwrap();
    assert_ne!(g.zone_slots(zone::library(1)), &before[..]);
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut g, &mut d, &mut log, h, &mut keeps, &[]).unwrap();
    assert_eq!(g.zone_slots(zone::library(1)), &before[..]);
    assert_eq!(g.slots.to_vec(), slots);
    // LookAt: seat 1 comes to know a library card; then seat 0 too.
    let card = obj(&g, before[4]);
    assert_eq!(g.slots[before[4] as usize].known, 0);
    let look = Event::new(EventKind::LookAt, 1).with_a(card).with_b(0b10);
    checked(&mut g, &mut d, look, &[]).unwrap();
    assert_eq!(g.slots[before[4] as usize].known, 0b10);
    let more = Event::new(EventKind::LookAt, 1).with_a(card).with_b(0b1);
    checked(&mut g, &mut d, more, &[]).unwrap();
    assert_eq!(g.slots[before[4] as usize].known, 0b11);
    for b in [0u32, 1 << 4] {
        let bad = Event::new(EventKind::LookAt, 1).with_a(card).with_b(b);
        assert!(checked(&mut g, &mut d, bad, &[]).is_err());
    }
}

/// Kinds with no fold yet, and undefined kind bytes, are errors that change nothing.
#[test]
fn unsupported_and_undefined_kinds_change_nothing() {
    let (mut g, mut d) = game();
    let armed = gx_alloc::check::arm();
    for k in EventKind::ALL {
        if !k.is_internal() && event::FOLDED & k.mask() == 0 {
            let a = obj(&g, 48);
            let r = checked(&mut g, &mut d, Event::new(k, 1).with_a(a), &[]);
            assert_eq!(r, Err(event::EmitError::Unsupported(k)), "{k:?}");
        }
    }
    let mut bad = Event::new(EventKind::Tap, 1);
    bad.kind = 66;
    assert_eq!(
        checked(&mut g, &mut d, bad, &[]),
        Err(event::EmitError::Undefined(66))
    );
    assert_eq!(armed.disarm(), 0);
}

/// Generations only go up (D11): each emit bumps every facet of its write-set once.
#[test]
fn generations_bump_per_written_facet() {
    let (mut g, mut d) = game();
    let t0 = d.generation_of(facet::bit::TAPPED);
    let l0 = d.generation_of(facet::bit::LIFE);
    let o = obj(&g, 48);
    checked(&mut g, &mut d, Event::tap(1, o), &[]).unwrap();
    let o = obj(&g, 49);
    checked(&mut g, &mut d, Event::tap(1, o), &[]).unwrap();
    assert_eq!(d.generation_of(facet::bit::TAPPED), t0 + 2);
    assert_eq!(d.generation_of(facet::bit::LIFE), l0);
}

/// A batch is one id from `batch_next`, stamped on every row, emitted in order (CR 603.2c, 704.3; D4).
#[test]
fn a_batch_carries_one_id_and_ids_advance() {
    let (mut g, mut d) = game();
    let id0 = next_batch(&mut *g).unwrap();
    let mut rows = [
        Event::tap(0, obj(&g, 48)),
        Event::tap(0, obj(&g, 49)),
        Event::tap(0, obj(&g, 50)),
    ];
    let mut out = [ObjRef::NONE; 3];
    let armed = gx_alloc::check::arm();
    let id =
        emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &[], &mut out).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(id, id0.wrapping_add(1));
    assert!(rows.iter().all(|r| r.batch == id));
    assert_eq!({ g.header.batch_next }, id.wrapping_add(1));
    // A bad row stops the batch there, and the batch is all or nothing: the
    // untap before it and the id are rolled back (handoff gx-6b2e item 5).
    let before = *g;
    let mut rows = [Event::untap(0, obj(&g, 48)), Event::tap(0, 0xdead)];
    let e = emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &[], &mut []);
    assert_eq!(e.unwrap_err().0, 1);
    assert_eq!(g.slots[48].status & status::TAPPED, status::TAPPED);
    assert!(*g == before, "a failed batch leaves the store byte-equal");
}

/// Dies, discard, mill, enters and cease listeners get distinct buckets (D5, 03 "Bucket keys").
#[test]
fn zone_move_classes_split_buckets() {
    let n = 4;
    let bf = zone::battlefield(n);
    let die = zone::zone_class(Cause::Destroy as u8, bf, zone::graveyard(0), n);
    let discard = zone::zone_class(Cause::Discard as u8, zone::hand(0), zone::graveyard(0), n);
    let mill = zone::zone_class(Cause::Mill as u8, zone::library(0), zone::graveyard(0), n);
    let enter = zone::zone_class(Cause::Create as u8, zone::NONE, bf, n);
    let cease = zone::zone_class(Cause::Cease as u8, bf, zone::NONE, n);
    assert_eq!(die, ZoneClass::Die);
    assert_eq!(discard, ZoneClass::ToGraveyard);
    assert_eq!(mill, ZoneClass::ToGraveyard);
    assert_eq!(enter, ZoneClass::Enter);
    assert_eq!(cease, ZoneClass::Cease);
    assert_eq!(
        zone::zone_class(0, zone::exile(n), zone::ANTE, n),
        ZoneClass::Other
    );
    assert_eq!(
        zone::zone_class(0, bf, zone::command(n), n),
        ZoneClass::LeaveOther
    );
    let (bd, bx) = (
        bucket::id(EventKind::ZoneMove, die),
        bucket::id(EventKind::ZoneMove, discard),
    );
    assert_ne!(bd, bx);
    assert_ne!(bd, bucket::NONE);
    const { assert!(bucket::COUNT <= bucket::MAX) };
    assert_eq!(
        bucket::id(EventKind::FramePush, ZoneClass::Enter),
        bucket::NONE
    );
    assert_eq!(
        bucket::id(EventKind::StickerPut, ZoneClass::Enter),
        bucket::NONE
    );
    // Every bucket id is distinct.
    let mut seen = [false; bucket::MAX];
    for k in EventKind::ALL {
        for c in 0..ZoneClass::COUNT as u8 {
            let b = bucket::id(k, ZoneClass::from_u8(c).unwrap());
            if b != bucket::NONE && (k == EventKind::ZoneMove || c == 0) {
                assert!(!seen[b as usize], "{k:?} {c}");
                seen[b as usize] = true;
            }
        }
    }
}

/// The `Sba` pass's bookkeeping rows (`ShieldEnd`, `SbaChecked`) are no
/// listener's event, so no index can name them (03 "Bucket keys", D5):
/// `UNNAMED` holds them and `bucket::id` is `NONE`.
#[test]
fn sba_bookkeeping_kinds_are_unnamed() {
    for k in [EventKind::ShieldEnd, EventKind::SbaChecked] {
        assert_ne!(bucket::UNNAMED & k.mask(), 0, "{} in UNNAMED", k.name());
        assert_eq!(
            bucket::id(k, ZoneClass::Enter),
            bucket::NONE,
            "{} takes no bucket",
            k.name()
        );
    }
}

/// Under `Full` every event goes to the log; a rollback truncates it to the
/// mark's tail and hash, so no event of the attempt remains (03 "Undo marks", D6).
#[test]
fn full_log_appends_and_rolls_back_to_the_mark() {
    let (mut g, mut d) = game();
    let mut log = Log {
        rows: [Event::ZERO; 64],
        n: 0,
        hash: 1,
    };
    let t = Event::tap(1, obj(&g, 48));
    emit::<Full, Log, St>(&mut g, &mut d, &mut log, &t, &[]).unwrap();
    assert_eq!(log.n, 1);
    let (n0, h0) = (log.n, log.hash);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Full, Log, St>(&mut g, &log).unwrap();
    let o = obj(&g, 49);
    emit::<Full, Log, St>(&mut g, &mut d, &mut log, &Event::tap(2, o), &[]).unwrap();
    emit::<Full, Log, St>(&mut g, &mut d, &mut log, &Event::gain_life(2, 0, 3, 0), &[]).unwrap();
    assert_eq!(log.n, 3);
    rollback::<Full, Log, St>(&mut g, &mut d, &mut log, m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!((log.n, log.hash), (n0, h0));
    assert!(*g == snap);
    // `Undo` keeps nothing in a log; `()` is the no-op log.
    let o = obj(&g, 49);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &Event::tap(1, o), &[]).unwrap();
}

/// `Reveal` and `LookAt` OR their seat mask into the slot's `known` byte,
/// `Conceal` takes it out (CR 406.3), an empty or out-of-range mask is refused,
/// and a rollback restores the byte (CR 701.20; 03 "Algorithms").
#[test]
fn reveal_and_look_at_set_slot_known_mask_and_rollback() {
    let (mut g, mut d) = game();
    let a = obj(&g, 48);
    let before = g.slots[48].known;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let rev = Event::new(EventKind::Reveal, 1).with_a(a).with_b(0b0100);
    checked(&mut g, &mut d, rev, &[]).unwrap();
    assert_eq!(g.slots[48].known, before | 0b0100);
    let look = Event::new(EventKind::LookAt, 1).with_a(a).with_b(0b0001);
    checked(&mut g, &mut d, look, &[]).unwrap();
    assert_eq!(g.slots[48].known, before | 0b0101);
    let hide = Event::new(EventKind::Conceal, 1).with_a(a).with_b(0b0100);
    checked(&mut g, &mut d, hide, &[]).unwrap();
    assert_eq!(g.slots[48].known, (before | 0b0101) & !0b0100);
    for (k, bad) in [EventKind::Reveal, EventKind::Conceal]
        .into_iter()
        .flat_map(|k| [(k, 0), (k, 0b1_0000)])
    {
        let ev = Event::new(k, 1).with_a(a).with_b(bad);
        assert_eq!(
            checked(&mut g, &mut d, ev, &[]),
            Err(event::EmitError::BadOperand(k))
        );
    }
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.slots[48].known, before);
}

/// `LinkSet` allocates a record (or updates the one of the same owner and
/// link), `LinkClear` frees and zeroes it, and a rollback restores both the
/// record and the free mask (CR 607.2a).
#[test]
fn link_set_and_link_clear_allocate_free_and_rollback() {
    let (mut g, mut d) = game();
    let a = obj(&g, 48);
    let free0 = g.links_free;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let set = |link: u32, value: u32| {
        Event::new(EventKind::LinkSet, 1)
            .with_a(a)
            .with_b(link | value << 16)
    };
    checked(&mut g, &mut d, set(5, 9), &[]).unwrap();
    assert_eq!(
        (g.links[0].owner, g.links[0].link, g.links[0].value),
        (a, 5, 9)
    );
    assert_eq!(g.links_free[0] & 1, 0);
    checked(&mut g, &mut d, set(5, 11), &[]).unwrap();
    assert_eq!(g.links[0].value, 11, "same owner and link updates in place");
    assert_eq!(g.links[1].owner, 0);
    checked(&mut g, &mut d, set(6, 1), &[]).unwrap();
    assert_eq!(g.links[1].link, 6);
    let clear = Event::new(EventKind::LinkClear, 1).with_c(0);
    checked(&mut g, &mut d, clear, &[]).unwrap();
    assert_eq!(g.links[0].owner, 0);
    assert_eq!(g.links_free[0] & 1, 1);
    assert_eq!(
        checked(&mut g, &mut d, clear, &[]),
        Err(event::EmitError::BadOperand(EventKind::LinkClear)),
        "a free row cannot be cleared"
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.links_free, free0);
    assert_eq!(g.links[0].owner, 0);
    assert_eq!(g.links[1].link, 0);
}

/// `StackWord` pool 3 (`FLAGS`, CR 702.33a-f): writes only bits 0 to 9 of a
/// stack spell's `cast_flags`, rolls back cleanly, and refuses a non-stack
/// slot, an ability slot, or out-of-range bits.
#[test]
fn stack_word_flags_writes_only_cast_flags_and_refuses_bad_operands() {
    use gx_state::event::stack_word;
    let (mut g, mut d) = game();
    let hand_slot = 40u16;
    let bf_slot = 48u16;
    // Refuses a non-stack slot.
    let bad_zone = Event::new(EventKind::StackWord, 1)
        .with_a(obj(&g, bf_slot))
        .with_b(1)
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    assert_eq!(
        checked(&mut g, &mut d, bad_zone, &[]),
        Err(event::EmitError::BadOperand(EventKind::StackWord))
    );
    // Push a spell onto the stack.
    let push = Event::new(EventKind::PushSpell, 1)
        .with_a(obj(&g, hand_slot))
        .with_b(7);
    checked(&mut g, &mut d, push, &[]).unwrap();
    let spell = obj(&g, hand_slot);
    // Refuses bits above KICK_MASK (0x03FF).
    let bad_bits = Event::new(EventKind::StackWord, 1)
        .with_a(spell)
        .with_b(u32::from(stack_word::KICK_MASK) + 1)
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    assert_eq!(
        checked(&mut g, &mut d, bad_bits, &[]),
        Err(event::EmitError::BadOperand(EventKind::StackWord))
    );
    // Valid write under undo mark: updates only cast_flags and rolls back.
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let write = Event::new(EventKind::StackWord, 1)
        .with_a(spell)
        .with_b(0b10 | (3 << 2))
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    checked(&mut g, &mut d, write, &[]).unwrap();
    assert_eq!(g.slots[hand_slot as usize].cast_flags, 0b10 | (3 << 2));
    assert_eq!(g.slots[hand_slot as usize].cast_x, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.slots[hand_slot as usize].cast_flags, 0);
}

/// CR 708.4, 702.168b: `PushSpell` with `cast_as::FACE_DOWN` writes the
/// face-down profile from `c` bits 16..23 into `slot.down`, and resolution to
/// the battlefield preserves that profile through `face_carry`.
#[test]
fn push_spell_carries_face_down_profile_to_stack_and_battlefield() {
    let (mut g, mut d) = game();
    let hand_slot = 40u16;
    let profile: u8 = 2; // face_down::DISGUISE
    let c = (u32::from(event::emit::cast_as::FACE_DOWN) << 8) | (u32::from(profile) << 16);
    let push = Event::new(EventKind::PushSpell, 1)
        .with_a(obj(&g, hand_slot))
        .with_b(7)
        .with_c(c);
    checked(&mut g, &mut d, push, &[]).unwrap();
    let on_stack = g.slots[hand_slot as usize];
    assert_ne!(on_stack.status & status::FACE_DOWN, 0);
    assert_eq!(on_stack.down, profile);

    let bf = zone::battlefield(n4::N);
    let resolve = Event::zone_move(
        2,
        obj(&g, hand_slot),
        zone::pack_dest(bf, Pos::Bottom),
        Cause::Resolve,
    );
    checked(&mut g, &mut d, resolve, &[]).unwrap();
    let on_bf = g.slots[hand_slot as usize];
    assert_eq!(on_bf.zone, bf);
    assert_ne!(on_bf.status & status::FACE_DOWN, 0);
    assert_eq!(on_bf.down, profile);
}

/// CR 708.5, 708.9, 402.3: a card cast face down out of a hand with others in it is known to its
/// controller alone, on the stack and as the permanent, though a seat knew it in the hand: which card
/// was cast is not seen. Every seat knows it once it has left. A rollback gives the first mask back.
#[test]
fn a_face_down_cast_out_of_a_hand_with_others_is_known_to_its_controller_alone() {
    let slot = 34u16; // seat 2's hand
    let down = u32::from(event::emit::cast_as::FACE_DOWN) << 8;
    let known = |g: &St| g.slots[usize::from(slot)].known;
    for (shown, before, after) in [(0u32, 0b0100u8, 0b0100u8), (0b0001, 0b0101, 0b0100)] {
        let (mut g, mut d) = game();
        if shown != 0 {
            let look = Event::new(EventKind::LookAt, 0).with_a(obj(&g, slot)).with_b(shown);
            checked(&mut g, &mut d, look, &[]).unwrap();
        }
        assert_eq!(known(&g), before);
        let start = *g;
        let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let step = |g: &mut St, d: &mut Dv, ev: Event| {
            emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).unwrap();
            known(g)
        };
        let push = Event::new(EventKind::PushSpell, 1).with_seat(2).with_b(7);
        let push = push.with_a(obj(&g, slot)).with_c(down);
        assert_eq!(step(&mut g, &mut d, push), after, "on the stack");
        let to = |z: u8| pack_dest(z, Pos::Bottom);
        let bf = zone::battlefield(n4::N);
        let enter = Event::zone_move(2, obj(&g, slot), to(bf), Cause::Resolve);
        assert_eq!(step(&mut g, &mut d, enter), after, "as the permanent");
        let back = Event::zone_move(3, obj(&g, slot), to(zone::hand(2)), Cause::Effect);
        assert_eq!(step(&mut g, &mut d, back), 0b1111, "revealed as it leaves");
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
        assert!(start == *g, "the rollback gives the store back");
    }
}
