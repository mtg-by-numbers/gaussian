//! The bookkeeping worst cases that size the undo mark buffer (01 "Bookkeeping
//! worst cases", 03 "Undo marks"; D6, D17): each measured transition runs under
//! one `Undo` mark, its journal bytes are pinned to the ledger's arithmetic, and
//! rollback gives the store byte-equal to the one at the mark.

gx_alloc::install!();

use gx_state::event::{Event, SourceFlag, emit, open_mark, rollback};
use gx_state::journal::{MARK_BUFFER_BYTES, MarkBuffer, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// Journal bytes of one zone move: the 64-byte slot (72 B with its header),
/// the 8-byte segment edit (16 B) and the 4-byte timestamp (16 B).
const MOVE: usize = 104;
/// A draw: its move plus the draw tally (16 B).
const DRAW: usize = MOVE + 16;
/// A 99-card shuffle: 32 B per library slot plus the 32-byte generator (40 B).
const SHUFFLE_99: usize = 99 * 32 + 40;

fn create(g: &mut St, d: &mut Dv, slot: u16, owner: u8, z: u8) {
    let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b((1000 + slot as u32) | ((owner as u32) << 24));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

fn mv(g: &mut St, d: &mut Dv, slot: u16, to: u8, cause: Cause) {
    let o = g.obj(slot).unwrap().to_u32();
    let ev = Event::zone_move(1, o, pack_dest(to, Pos::Bottom), cause);
    emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Four seats of 99 cards each: 39 in the library, 10 in hand, 50 in the
/// graveyard (the design case of 01's worst-case table).
fn table() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    let mut d = Box::new(Dv::ZERO);
    for s in 0..4u8 {
        for i in 0..99u16 {
            let z = match i {
                0..39 => zone::library(s as usize),
                39..49 => zone::hand(s as usize),
                _ => zone::graveyard(s as usize),
            };
            create(&mut g, &mut d, s as u16 * 99 + i, s, z);
        }
    }
    (g, d)
}

#[test]
fn record_costs_are_the_ledgers() {
    assert_eq!(MarkBuffer::<MARK_BUFFER_BYTES>::CAPACITY, 44_664);
    assert_eq!(MARK_BUFFER_BYTES % 64, 0);
}

/// Each seat shuffles its hand and graveyard into its library, then draws
/// seven: 4 x (60 moves + one 99-card shuffle + 7 draws) = 41,152 B, which
/// leaves 3,512 B for the spell's own move and LKI (192 B), the control stack
/// below the mark (3,224 B) and four `Full` marks (96 B): 44,664 B in all.
#[test]
fn mass_reshuffle_fits_one_undo_mark() {
    let (mut g, mut d) = table();
    let at_mark = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    for s in 0..4usize {
        let mut from: Vec<u16> = g.zone_slots(zone::hand(s)).to_vec();
        from.extend_from_slice(g.zone_slots(zone::graveyard(s)));
        assert_eq!(from.len(), 60);
        for slot in from {
            mv(&mut g, &mut d, slot, zone::library(s), Cause::Effect);
        }
        let before = g.mark_buffer.head();
        let ev = Event::shuffle(1, s as u8, 0, SourceFlag::Rng);
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        assert_eq!(g.mark_buffer.head() - before, SHUFFLE_99);
        for _ in 0..7 {
            let top = g.zone_slots(zone::library(s))[0];
            let ev = Event::draw(1, s as u8, g.obj(top).unwrap().to_u32());
            emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        }
    }
    let used = g.mark_buffer.head();
    assert_eq!(used, 4 * (60 * MOVE + SHUFFLE_99 + 7 * DRAW));
    assert_eq!(used, 41_152);
    assert_eq!(g.mark_buffer.free(), 192 + 3_224 + 96);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == at_mark, "rollback is byte-equal");
}

/// A board wipe of 40 permanents: 40 moves to graveyards journal 4,160 B; the
/// LKI writes and 160 `TriggerPend` rows of 01's arithmetic (88 B and 80 B
/// each) take the transition to 25,976 B, under the reshuffle's 44,664 B.
#[test]
fn board_wipe_moves_fit_one_undo_mark() {
    let (mut g, mut d) = table();
    for s in 0..4usize {
        let lib: Vec<u16> = g.zone_slots(zone::library(s))[..10].to_vec();
        for slot in lib {
            let o = g.obj(slot).unwrap().to_u32();
            let ev = Event::zone_move(
                0,
                o,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Play,
            );
            emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        }
    }
    let at_mark = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let field: Vec<u16> = g.zone_slots(zone::battlefield(4)).to_vec();
    assert_eq!(field.len(), 40);
    for slot in field {
        let owner = (slot / 99) as usize;
        mv(&mut g, &mut d, slot, zone::graveyard(owner), Cause::Destroy);
    }
    assert_eq!(g.mark_buffer.head(), 40 * MOVE);
    let wipe = 192 + 40 * (MOVE + 88) + 160 * 80 + 20 * MOVE + 3_224;
    assert_eq!(wipe, 25_976);
    assert!(wipe <= MarkBuffer::<MARK_BUFFER_BYTES>::CAPACITY);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == at_mark, "rollback is byte-equal");
}
