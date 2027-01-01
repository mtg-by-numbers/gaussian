//! Entry grants are read for the seat the entering object will be controlled
//! by (CR 614.12: as it would exist on the battlefield), which is not always
//! the slot's current controller: a move that is not a resolving spell makes
//! the card's owner its controller (CR 110.2a, 608.3, `zone::reset_transient`).
//! A card owned by one seat and controlled by another, put onto the
//! battlefield from exile by an effect, enters under its owner's control and
//! meets that seat's grants; a resolving spell keeps its controller's.
//! Every engine call runs armed and allocates nothing.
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
fn a_card_put_from_exile_enters_under_its_owners_grants() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book;
    let bf = zone::battlefield(4);
    let exile = zone::exile(4);

    // p2 controls the granting permanent; p3 controls none.
    put(&mut g, &mut d, 2, bf, BEACON);

    // A card p2 owns that p3 controlled in exile (a card exiled while p3
    // controlled it, CR 400.7): the move makes p2 its controller, so it
    // enters under p2's grant (CR 614.12).
    let card = put(&mut g, &mut d, 2, exile, PLAIN_CREATURE);
    g.regions().slots[usize::from(card.slot)].set_controller(3);

    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            card.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Effect,
        )],
    );

    assert_eq!(g.regions().slots[usize::from(card.slot)].controller(), 2);
    assert_eq!(counters_of(&g, usize::from(card.slot)), 1);
}

#[test]
fn a_controlled_spell_resolving_keeps_its_controllers_grants() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book;
    let bf = zone::battlefield(4);
    let stack = zone::stack(4);

    // p2 controls the granting permanent; p3 controls the spell whose card
    // p2 owns (CR 110.2a, 608.3): the resolving spell keeps p3's controller,
    // who has no grant, so it enters with no counter.
    put(&mut g, &mut d, 2, bf, BEACON);
    let spell = put(&mut g, &mut d, 2, stack, PLAIN_CREATURE);
    g.regions().slots[usize::from(spell.slot)].set_controller(3);

    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            spell.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Resolve,
        )],
    );

    assert_eq!(g.regions().slots[usize::from(spell.slot)].controller(), 3);
    assert_eq!(counters_of(&g, usize::from(spell.slot)), 0);
}
