//! `emit` under the `Full` journal mode with a [`FullRing`] as its log: the
//! ring's chain hash equals `log::chain` over the emitted rows, and a rollback
//! puts the ring back to the mark (docs/hld/03-events-journal.md "Undo marks",
//! "Invariants and verify"; D6).

gx_alloc::install!();

use gx_log::log::{FullRing, SEED, chain};
use gx_state::event::{Event, emit, open_mark, rollback};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn put(g: &mut St, d: &mut Dv, ring: &mut FullRing, rows: &mut Vec<[u8; 16]>, ev: Event) {
    emit::<Full, FullRing, St>(g, d, ring, &ev, &[]).unwrap();
    rows.push(ev.to_bytes());
}

/// Creates, draws, plays, taps and life changes, all through `emit::<Full, FullRing, _>`.
#[test]
fn emit_full_ring_hash_is_the_chain_of_the_emitted_rows() {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut d = Box::new(Dv::ZERO);
    let mut ring = FullRing::new();
    let mut rows = Vec::new();
    assert_eq!(ring.hash(), SEED);
    for slot in 0..20u16 {
        let s = (slot % 2) as u8;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::library(s as usize), Pos::Bottom),
            Cause::Create,
        )
        .with_b((200 + slot as u32) | (s as u32) << 24);
        put(&mut g, &mut d, &mut ring, &mut rows, ev);
    }
    for turn in 1..5u16 {
        let s = (turn % 2) as u8;
        let top = g.zone_slots(zone::library(s as usize))[0];
        let card = g.obj(top).unwrap().to_u32();
        put(
            &mut g,
            &mut d,
            &mut ring,
            &mut rows,
            Event::draw(turn, s, card),
        );
        let card = g.obj(top).unwrap().to_u32();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(turn, card, to, Cause::Play);
        put(&mut g, &mut d, &mut ring, &mut rows, ev);
        let card = g.obj(top).unwrap().to_u32();
        put(&mut g, &mut d, &mut ring, &mut rows, Event::tap(turn, card));
        let ev = Event::gain_life(turn, s, turn as u32, card);
        put(&mut g, &mut d, &mut ring, &mut rows, ev);
    }
    assert_eq!(ring.len() as usize, rows.len());
    assert!(ring.rows().eq(rows.iter()));
    assert_eq!(ring.hash(), chain(rows.iter()));
    assert_eq!(ring.hash(), chain(ring.rows()));

    // A rollback truncates the ring to the mark: the hash is the chain of the kept rows.
    let kept = ring.hash();
    let m = open_mark::<Full, FullRing, St>(&mut g, &ring).unwrap();
    let top = g.zone_slots(zone::library(0))[0];
    let card = g.obj(top).unwrap().to_u32();
    let ev = Event::draw(9, 0, card);
    emit::<Full, FullRing, St>(&mut g, &mut d, &mut ring, &ev, &[]).unwrap();
    assert_ne!(ring.hash(), kept);
    rollback::<Full, FullRing, St>(&mut g, &mut d, &mut ring, m, &mut [], &[]).unwrap();
    assert_eq!(ring.len() as usize, rows.len());
    assert_eq!(ring.hash(), kept);
    assert_eq!(ring.hash(), chain(rows.iter()));
}
