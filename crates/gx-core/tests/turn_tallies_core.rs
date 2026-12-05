//! The this-turn tallies `act` writes beside a batch's moves (D-M1P-TALLY2):
//! a creature put into a graveyard from the battlefield adds one to its
//! owner's `CREATURES_DIED` (CR 700.4), a token included (CR 111.7, 704.5d);
//! a nonland permanent entering the battlefield adds one to its controller's
//! `NONLAND_ENTERED` (CR 110.1, 205.2a), a land does not; a `TurnBegin` zeroes
//! both (CR 500.4).
//!
//! Design: docs/hld/01-store-identity-zones.md, tally ids;
//! docs/hld/03-events-journal.md, `Tally`.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::act::{self, Acted};
use gx_state::event::tally::{CREATURES_DIED, NONLAND_ENTERED};
use gx_state::event::{EmitStore, Event, EventKind as K, emit::CREATE_TOKEN};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{PullCx, Work};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 501;
const FIELD: u16 = 502;
const RELIC: u16 = 503;
const SPROUT: u16 = 504;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            FIELD => LAND,
            RELIC => ARTIFACT,
            _ => CREATURE,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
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

fn world() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn free_slot(g: &mut St) -> usize {
    let r = g.regions();
    (0..r.slots.len())
        .find(|&i| zone::bit(r.free, i))
        .expect("free slot")
}

/// Setup: card `card` owned by `seat` straight into `zone_id`, outside `act`.
fn put(g: &mut St, d: &mut Dv, seat: u8, zone_id: u8, card: u16) -> ObjRef {
    let slot = free_slot(g);
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(zone_id, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    gx_state::event::emit::<Full, _, _>(g, d, &mut NoLog, &ev, &[]).expect("put")
}

fn run(g: &mut St, d: &mut Dv, x: &mut Scratch, events: &[Event]) {
    let mut pcx = PullCx {
        prog: &Book,
        work: Work::work(x),
    };
    let res = act::act::<Full, _, _>(g, d, &mut NoLog, &mut pcx, events, &[], &[]).expect("act");
    assert!(matches!(res, Acted::Done { .. }));
}

fn to(z: u8) -> u32 {
    pack_dest(z, Pos::Top)
}

fn token(g: &mut St, seat: u8) -> (Event, ObjRef) {
    let s = free_slot(g);
    let ev = Event::zone_move(
        0,
        s as u32 | u32::from(SPROUT) << 16,
        to(zone::battlefield(4)),
        Cause::Create,
    )
    .with_b(u32::from(SPROUT) | u32::from(seat) << 24)
    .with_flags(CREATE_TOKEN);
    let made = ObjRef {
        slot: s as u16,
        incarnation: zone::next_incarnation(g.regions().slots[s].incarnation),
    };
    (ev, made)
}

/// CR 700.4: a creature put into its owner's graveyard from the battlefield
/// died; a noncreature permanent and a creature card discarded from a hand
/// did not.
#[test]
fn a_creature_put_into_a_graveyard_from_the_battlefield_died() {
    let (mut g, mut d, mut x) = world();
    let bf = zone::battlefield(4);
    let bear = put(&mut g, &mut d, 1, bf, BEAR);
    let relic = put(&mut g, &mut d, 1, bf, RELIC);
    let held = put(&mut g, &mut d, 1, zone::hand(1), BEAR);
    let gy = to(zone::graveyard(1));
    run(
        &mut g,
        &mut d,
        &mut x,
        &[
            Event::zone_move(0, bear.to_u32(), gy, Cause::Destroy),
            Event::zone_move(0, relic.to_u32(), gy, Cause::Destroy),
            Event::zone_move(0, held.to_u32(), gy, Cause::Discard),
        ],
    );
    assert_eq!(g.history[1][CREATURES_DIED], 1);
    for s in [0, 2, 3] {
        assert_eq!(g.history[s][CREATURES_DIED], 0);
    }
    assert_eq!(g.history[1][NONLAND_ENTERED], 0);
}

/// CR 111.7, 704.5d, 700.4: a creature token put into a graveyard from the
/// battlefield died before it ceases to exist; it also entered as a nonland
/// permanent under its controller (CR 111.1).
#[test]
fn a_token_creature_that_dies_counts() {
    let (mut g, mut d, mut x) = world();
    let (make, made) = token(&mut g, 2);
    run(&mut g, &mut d, &mut x, &[make]);
    assert_eq!(g.history[2][NONLAND_ENTERED], 1);
    let gy = to(zone::graveyard(2));
    run(
        &mut g,
        &mut d,
        &mut x,
        &[Event::zone_move(0, made.to_u32(), gy, Cause::Sba)],
    );
    assert_eq!(g.history[2][CREATURES_DIED], 1);
}

/// CR 110.1, 205.2a: a nonland permanent entering counts once for the seat
/// that controls it; a land entering does not count.
#[test]
fn a_nonland_permanent_entering_counts_and_a_land_does_not() {
    let (mut g, mut d, mut x) = world();
    let bf = to(zone::battlefield(4));
    let field = put(&mut g, &mut d, 0, zone::hand(0), FIELD);
    run(
        &mut g,
        &mut d,
        &mut x,
        &[Event::zone_move(0, field.to_u32(), bf, Cause::Play).with_seat(0)],
    );
    assert_eq!(g.history[0][NONLAND_ENTERED], 0);
    // A land an effect puts onto the battlefield does not count either.
    let ramp = put(&mut g, &mut d, 0, zone::library(0), FIELD);
    run(
        &mut g,
        &mut d,
        &mut x,
        &[Event::zone_move(0, ramp.to_u32(), bf, Cause::Effect)],
    );
    assert_eq!(g.history[0][NONLAND_ENTERED], 0);
    let relic = put(&mut g, &mut d, 0, zone::hand(0), RELIC);
    let bear = put(&mut g, &mut d, 0, zone::graveyard(0), BEAR);
    run(
        &mut g,
        &mut d,
        &mut x,
        &[
            Event::zone_move(0, relic.to_u32(), bf, Cause::Effect),
            Event::zone_move(0, bear.to_u32(), bf, Cause::Effect),
        ],
    );
    assert_eq!(g.history[0][NONLAND_ENTERED], 2);
    for s in 1..4 {
        assert_eq!(g.history[s][NONLAND_ENTERED], 0);
    }
    assert_eq!(g.history[0][CREATURES_DIED], 0);
}

/// CR 500.4: "this turn" ends with the turn; the next `TurnBegin` zeroes
/// both tallies the moves wrote.
#[test]
fn turn_begin_zeroes_the_move_tallies() {
    let (mut g, mut d, mut x) = world();
    let (make, made) = token(&mut g, 3);
    run(&mut g, &mut d, &mut x, &[make]);
    let gy = to(zone::graveyard(3));
    run(
        &mut g,
        &mut d,
        &mut x,
        &[Event::zone_move(0, made.to_u32(), gy, Cause::Sba)],
    );
    assert_eq!(g.history[3][CREATURES_DIED], 1);
    assert_eq!(g.history[3][NONLAND_ENTERED], 1);
    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    assert_eq!(g.history[3][CREATURES_DIED], 0);
    assert_eq!(g.history[3][NONLAND_ENTERED], 0);
}
