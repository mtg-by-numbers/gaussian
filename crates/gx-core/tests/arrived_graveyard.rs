//! Per-object graveyard arrival recording and turn-start clearing
//! (`gx_state::facts::ARRIVED`, bits 61-62, id 53, `At::Graveyard`; CR 111.7,
//! 400.7, 404.1, 500.4, 514.2, 707.10; owner decision 12-16).

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::marks;
use gx_prog::casting::{self, Casting};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{Event, EventKind as K, designation as des, emit, open_mark, rollback};
use gx_state::facts::{self, arrived};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const CARD: u16 = 301;
const DECK: [u16; 12] = [CARD; 12];
/// A card with mayhem (CR 702.187b).
const MAYHEM: u16 = 302;
static MAYHEM_COST: [Casting; 1] = [Casting {
    flags: casting::flag::YARD_COST,
    subtype: Casting::MAYHEM,
    ..Casting::NONE
}];

struct ArrProg(bool);

impl Program for ArrProg {
    fn face(&self, _: u16, _: u8) -> Face {
        Face { types: CREATURE, power: 2, toughness: 2, ..Default::default() }
    }
    fn reads_arrivals(&self) -> bool {
        self.0
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == MAYHEM { &MAYHEM_COST } else { &[] }
    }
}

struct Rig {
    prog: ArrProg,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Rig {
    fn new(reads: bool) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(5152));
        g.header.seat_fields[0] = 4;
        g.turn_plan.turn_no = 1;
        for s in 0..4 {
            g.seats[s].life = 20;
        }
        Self { prog: ArrProg(reads), g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO) }
    }

    fn put(&mut self, slot: u16, owner: u8, dest: u8) -> ObjRef {
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(dest, Pos::Bottom), Cause::Create)
            .with_b(u32::from(CARD) | u32::from(owner) << 24);
        let turn = core::mem::replace(&mut self.g.turn_plan.turn_no, 0);
        let made = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.turn_plan.turn_no = turn;
        made
    }

    fn act(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let res =
            act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, rows, &[], &[])
                .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        assert!(matches!(res, Acted::Done { .. }));
    }

    fn arrived(&self, slot: usize) -> u8 {
        facts::get(self.g.facts[slot], facts::ARRIVED) as u8
    }
}

#[test]
fn arrived_records_origin_skips_tokens_and_copies_and_updates_on_reentry() {
    let mut r = Rig::new(true);
    let bf = zone::battlefield(n4::N);
    let gy0 = pack_dest(zone::graveyard(0), Pos::Top);
    let gy1 = pack_dest(zone::graveyard(1), Pos::Top);

    let from_bf = r.put(0, 0, bf);
    let from_lib = r.put(1, 0, zone::library(0));
    let from_hand = r.put(2, 0, zone::hand(0));
    let from_stack = r.put(3, 0, zone::stack(n4::N));
    let from_exile = r.put(4, 1, zone::exile(n4::N));
    let token = r.put(5, 0, bf);
    r.g.slots[5].status |= status::TOKEN;
    let copy = r.put(6, 0, zone::stack(n4::N));
    r.g.slots[6].status |= status::COPY;
    let already_gy = r.put(7, 0, zone::graveyard(0));

    // Rollback across act restores ARRIVED byte-equally.
    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    r.act(&[Event::zone_move(0, from_bf.to_u32(), gy0, Cause::Destroy)]);
    assert_eq!(r.arrived(0), arrived::BATTLEFIELD);
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "rollback across arrival is byte-equal");

    r.act(&[
        Event::zone_move(0, from_bf.to_u32(), gy0, Cause::Destroy),
        Event::zone_move(0, from_lib.to_u32(), gy0, Cause::Mill),
        Event::zone_move(0, from_hand.to_u32(), gy0, Cause::Discard),
        Event::zone_move(0, from_stack.to_u32(), gy0, Cause::Resolve),
        Event::zone_move(0, from_exile.to_u32(), gy1, Cause::Effect),
        Event::zone_move(0, token.to_u32(), gy0, Cause::Destroy),
        Event::zone_move(0, copy.to_u32(), gy0, Cause::Effect),
        Event::zone_move(0, already_gy.to_u32(), gy0, Cause::Effect),
    ]);
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6, 7].map(|i| r.arrived(i)),
        [
            arrived::BATTLEFIELD,
            arrived::LIBRARY,
            arrived::OTHER,
            arrived::OTHER,
            arrived::OTHER,
            arrived::NONE,
            arrived::NONE,
            arrived::NONE,
        ]
    );

    // Leaving clears ARRIVED (CR 400.7); returning from hand takes OTHER.
    let in_gy = r.g.obj(0).unwrap();
    r.act(&[Event::zone_move(0, in_gy.to_u32(), pack_dest(zone::hand(0), Pos::Top), Cause::Effect)]);
    assert_eq!(r.arrived(0), arrived::NONE);
    let in_hand = r.g.obj(0).unwrap();
    r.act(&[Event::zone_move(0, in_hand.to_u32(), gy0, Cause::Discard)]);
    assert_eq!(r.arrived(0), arrived::OTHER);
}

/// CR 702.187b, 400.7: the mark is the discarded object's own. A card without mayhem, one put
/// there another way, and the same card once it left and came back have none.
#[test]
fn the_discarded_mark_is_on_that_very_object() {
    let mut r = Rig::new(true);
    let gy0 = pack_dest(zone::graveyard(0), Pos::Top);
    let hand = pack_dest(zone::hand(0), Pos::Top);
    let cards = [0, 1, 2].map(|i| r.put(i, 0, zone::hand(0)).to_u32());
    r.g.slots[0].card = MAYHEM;
    r.g.slots[1].card = MAYHEM;
    r.act(&[
        Event::zone_move(0, cards[0], gy0, Cause::Discard),
        Event::zone_move(0, cards[1], gy0, Cause::Effect),
        Event::zone_move(0, cards[2], gy0, Cause::Discard),
    ]);
    let now = |r: &Rig, i: u16| r.g.obj(i).unwrap().to_u32();
    let marked: Vec<bool> = (0..3)
        .map(|i| {
            let o = now(&r, i);
            marks::discarded(&mut *r.g, o)
        })
        .collect();
    assert_eq!(marked, [true, false, false]);

    let o = now(&r, 0);
    r.act(&[Event::zone_move(0, o, hand, Cause::Effect)]);
    let o = now(&r, 0);
    r.act(&[Event::zone_move(0, o, gy0, Cause::Effect)]);
    let o = now(&r, 0);
    assert!(!marks::discarded(&mut *r.g, o), "a new object was not discarded");
}

/// CR 701.9a: with every link row held by a live object, the discard still happens; the mark is
/// left out and no other row is taken for it.
#[test]
fn a_full_link_table_never_stops_a_discard() {
    let mut r = Rig::new(true);
    let gy0 = pack_dest(zone::graveyard(0), Pos::Top);
    let card = r.put(0, 0, zone::hand(0)).to_u32();
    r.g.slots[0].card = MAYHEM;
    let owner = r.put(1, 0, zone::battlefield(n4::N)).to_u32();
    for (i, row) in r.g.links.iter_mut().enumerate() {
        (row.owner, row.link, row.value) = (owner, 1 + (i % 200) as u16, i as u16);
    }
    r.g.links_free.fill(0);
    let before = r.g.links;
    r.act(&[Event::zone_move(0, card, gy0, Cause::Discard)]);
    assert_eq!(r.g.slots[0].zone, zone::graveyard(0));
    assert_eq!(r.arrived(0), arrived::OTHER);
    assert!(r.g.links == before, "no other record gave way");
    let o = r.g.obj(0).unwrap().to_u32();
    assert!(!marks::discarded(&mut *r.g, o));

    // With one row free again the next discard is marked.
    r.g.links_free[0] = 1;
    r.g.links[0] = St::EMPTY.links[0];
    let o2 = r.put(2, 0, zone::hand(0)).to_u32();
    r.g.slots[2].card = MAYHEM;
    r.act(&[Event::zone_move(0, o2, gy0, Cause::Discard)]);
    let o2 = r.g.obj(2).unwrap().to_u32();
    assert!(marks::discarded(&mut *r.g, o2));
}

#[test]
fn unread_program_writes_no_arrival_fact() {
    let mut r = Rig::new(false);
    let gy0 = pack_dest(zone::graveyard(0), Pos::Top);
    let a = r.put(0, 0, zone::battlefield(n4::N));
    let b = r.put(1, 0, zone::library(0));
    let c = r.put(2, 0, zone::hand(0));
    r.act(&[
        Event::zone_move(0, a.to_u32(), gy0, Cause::Destroy),
        Event::zone_move(0, b.to_u32(), gy0, Cause::Mill),
        Event::zone_move(0, c.to_u32(), gy0, Cause::Discard),
    ]);
    assert_eq!((r.arrived(0), r.arrived(1), r.arrived(2)), (0, 0, 0));
}

fn step_until_priority(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &ArrProg, min_turn: u32) {
    let (mut rng, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut rng, prog, x);
    let mut o = step::<J, (), St, _>(g, d, &mut log, &mut env).unwrap();
    for _ in 0..256 {
        let Outcome::Decision(dec) = o else { panic!("unexpected outcome {o:?}") };
        if g.turn_plan.turn_no >= min_turn && dec.kind == DecisionKind::Priority {
            return;
        }
        o = apply::<J, (), St, _>(g, d, &mut log, &mut env, dec.tag, 0).unwrap();
    }
    panic!("turn did not reach {min_turn}");
}

fn start_game(prog: &ArrProg) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    g.set_rng(&Xoshiro256::from_seed(5153));
    let decks: [&[u16]; 4] = [&DECK; 4];
    {
        let (mut rng, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut rng, prog, &mut *x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(&mut cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
    }
    step_until_priority(&mut g, &mut d, &mut x, prog, 1);
    (g, d, x)
}

fn first_in(g: &St, z: u8) -> u16 {
    g.slots.iter().position(|s| s.zone == z).expect("card in zone") as u16
}

#[test]
fn turn_start_clears_arrived_across_all_graveyards_only_when_program_reads_arrivals() {
    let prog = ArrProg(true);
    let (mut g, mut d, mut x) = start_game(&prog);
    let (s0, s2) = (first_in(&g, zone::library(0)), first_in(&g, zone::hand(2)));
    let (c0, c2) = (g.obj(s0).unwrap(), g.obj(s2).unwrap());
    let mut pcx = PullCx::new(&prog, &mut *x);
    act::act::<J, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &mut pcx,
        &[
            Event::zone_move(0, c0.to_u32(), pack_dest(zone::graveyard(0), Pos::Top), Cause::Mill),
            Event::zone_move(0, c2.to_u32(), pack_dest(zone::graveyard(2), Pos::Top), Cause::Discard),
        ],
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(facts::get(g.facts[usize::from(s0)], facts::ARRIVED) as u8, arrived::LIBRARY);
    assert_eq!(facts::get(g.facts[usize::from(s2)], facts::ARRIVED) as u8, arrived::OTHER);

    let (snap, next) = (*g, g.turn_plan.turn_no + 1);
    let m = open_mark::<J, (), St>(&mut g, &()).unwrap();
    step_until_priority(&mut g, &mut d, &mut x, &prog, next);
    assert_eq!(facts::get(g.facts[usize::from(s0)], facts::ARRIVED), 0);
    assert_eq!(facts::get(g.facts[usize::from(s2)], facts::ARRIVED), 0);
    rollback::<J, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback across turn start restores ARRIVED");

    // When `reads_arrivals()` is false, turn start skips the graveyard walk.
    let quiet = ArrProg(false);
    let (mut g2, mut d2, mut x2) = start_game(&quiet);
    let q = first_in(&g2, zone::library(0));
    let mv = Event::zone_move(0, g2.obj(q).unwrap().to_u32(), pack_dest(zone::graveyard(0), Pos::Top), Cause::Mill);
    emit::<J, (), St>(&mut g2, &mut d2, &mut (), &mv, &[]).unwrap();
    let des_ev = Event::new(K::Designate, 1)
        .with_a(g2.obj(q).unwrap().to_u32())
        .with_c(u32::from(des::ARRIVED) | (u32::from(arrived::BATTLEFIELD) << 8));
    emit::<J, (), St>(&mut g2, &mut d2, &mut (), &des_ev, &[]).unwrap();
    let next2 = g2.turn_plan.turn_no + 1;
    step_until_priority(&mut g2, &mut d2, &mut x2, &quiet, next2);
    assert_eq!(facts::get(g2.facts[usize::from(q)], facts::ARRIVED) as u8, arrived::BATTLEFIELD);
}
