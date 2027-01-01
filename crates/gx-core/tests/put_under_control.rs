//! A card an effect puts onto the battlefield under another seat's control
//! (CR 110.2a, 400.6): the move names the seat, the permanent is that seat's
//! from the start (no layer-2 record), it meets that seat's entry grants rather
//! than its owner's (CR 614.12). Every engine call runs armed and allocates nothing.
gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted};
use gx_prog::enter::Grant;
use gx_prog::filter::Subtypes;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{PullCx, Source, Work};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

const BEACON: u16 = 501;
const PLAIN_CREATURE: u16 = 502;

/// "Creatures you control enter with a +1/+1 counter" (CR 614.1c).
const BEACON_GRANTS: [Grant; 1] = [Grant {
    types_any: CREATURE,
    subtype: 0,
    counter: counter::PLUS_ONE,
    n: 1,
    per_types: 0,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, _card: u16, _face: u8) -> Subtypes {
        [0; gx_prog::filter::SUBTYPE_CELLS]
    }
    fn has_entry_grants(&self) -> bool {
        true
    }
    fn entry_grants(&self, card: u16, _face: u8) -> &[Grant] {
        match card {
            BEACON => &BEACON_GRANTS,
            _ => &[],
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: 0,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn new_world() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn put(g: &mut St, d: &mut Dv, seat: u8, zone_id: u8, card: u16) -> ObjRef {
    let slot = {
        let r = g.regions();
        (0..r.slots.len())
            .find(|&i| zone::bit(r.free, i))
            .expect("free slot")
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(zone_id, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    let mut log = NoLog;
    gx_state::event::emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("put")
}

fn counters_of(g: &St, slot: usize) -> u32 {
    let f = g.facts();
    counters_in(f.counter_spill, &f.slots[slot], counter::PLUS_ONE)
}

fn run_batch(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &dyn Program, events: &[Event]) {
    let _arm = gx_alloc::check::arm();
    let mut pcx = PullCx {
        prog,
        work: Work::work(x),
    };
    let mut log = NoLog;
    let res =
        act::act::<Full, _, _>(g, d, &mut log, &mut pcx, events, &[], &[]).expect("act succeeds");
    assert!(matches!(res, Acted::Done { .. }));
}

#[test]
fn a_card_put_under_another_seat_enters_under_it() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book;
    let bf = zone::battlefield(4);
    let gy = zone::graveyard(2);

    // p2 owns the card in its graveyard; p3 controls the granter, p2 none.
    put(&mut g, &mut d, 3, bf, BEACON);
    let card = put(&mut g, &mut d, 2, gy, PLAIN_CREATURE);

    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(0, card.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect).with_seat(3)],
    );

    let slot = g.regions().slots[usize::from(card.slot)];
    assert_eq!(slot.controller(), 3, "enters under the named seat (110.2a)");
    assert_eq!(slot.owner(), 2, "still p2's card");
    assert_eq!(counters_of(&g, usize::from(card.slot)), 1, "p3's grant");
    assert_eq!(slot.ctl_base, 0, "no control-change record (layer 2)");
}

#[test]
fn an_effect_naming_the_owner_changes_nothing() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book;
    let (bf, gy) = (zone::battlefield(4), zone::graveyard(2));
    let card = put(&mut g, &mut d, 2, gy, PLAIN_CREATURE);
    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(0, card.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect).with_seat(2)],
    );
    assert_eq!(g.regions().slots[usize::from(card.slot)].controller(), 2);
}
