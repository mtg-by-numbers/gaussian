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

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, LAND, PLANESWALKER, SORCERY};
use gx_core::act::{self, Acted};
use gx_prog::filter::Subtypes;
use gx_prog::spell::tally::{
    DESCENDED, FREERUNNING_DAMAGE, INSTANT_SORCERY_SPELLS_CAST, LEFT_GRAVEYARD,
    NONCREATURE_SPELLS_CAST, OPPONENTS_ATTACKED, SACRIFICES, TOKENS_CREATED,
};
use gx_state::event::tally::{CASTS, CREATURES_DIED, NONLAND_ENTERED};
use gx_state::event::{
    EmitStore, Event, EventKind as K, SEAT_NONE, designation, emit::CREATE_TOKEN,
};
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
const ASSASSIN: u16 = 505;
const CHANGELING: u16 = 506;
const BOLT: u16 = 507;
const RITUAL: u16 = 508;
const GOLEM: u16 = 509;
const WALKER: u16 = 510;
const SUB_ASSASSIN: u16 = 1;
const FREE: usize = FREERUNNING_DAMAGE as usize;
const NONCREATURE_CAST: usize = NONCREATURE_SPELLS_CAST as usize;
const INSTANT_SORCERY_CAST: usize = INSTANT_SORCERY_SPELLS_CAST as usize;
const SACRIFICE_COUNT: usize = SACRIFICES as usize;
const DESCENDED_COUNT: usize = DESCENDED as usize;
const CREATED_COUNT: usize = TOKENS_CREATED as usize;
const ATTACKED_MASK: usize = OPPONENTS_ATTACKED as usize;
const LEFT_YARD_COUNT: usize = LEFT_GRAVEYARD as usize;

struct Book;

/// `Book` with no reader of any tally (`Program::tally_reads` is 0).
struct Quiet;

impl Program for Quiet {
    fn face(&self, card: u16, face: u8) -> Face {
        Book.face(card, face)
    }
}

impl Program for Book {
    fn tally_reads(&self) -> u64 {
        1 << DESCENDED | 1 << TOKENS_CREATED | 1 << OPPONENTS_ATTACKED | 1 << LEFT_GRAVEYARD
    }
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            FIELD => LAND,
            RELIC => ARTIFACT,
            BOLT => INSTANT,
            RITUAL => SORCERY,
            GOLEM => ARTIFACT | CREATURE,
            WALKER => PLANESWALKER,
            _ => CREATURE,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            keywords: if card == CHANGELING {
                gx_view::chars::kw::CHANGELING
            } else {
                0
            },
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        if card == ASSASSIN {
            [SUB_ASSASSIN, 0, 0, 0]
        } else {
            [0; 4]
        }
    }
    fn subtype_name(&self, id: u16) -> Option<&str> {
        (id == SUB_ASSASSIN).then_some("Assassin")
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
    run_with(&Book, g, d, x, events);
}

fn run_with(prog: &dyn Program, g: &mut St, d: &mut Dv, x: &mut Scratch, events: &[Event]) {
    let mut pcx = PullCx {
        prog,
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

/// CR 702.173a, 510.2, 702.73a, 903.3: combat damage dealt to a player by an
/// Assassin (including changeling) or a commander increments its controller's
/// `FREERUNNING_DAMAGE` tally; non-Assassins, noncombat damage, damage to
/// permanents and 0-damage rows do not; `TurnBegin` resets it (CR 500.4).
#[test]
fn freerunning_combat_damage_tallies_assassin_changeling_and_commander() {
    let (mut g, mut d, mut x) = world();
    let bf = zone::battlefield(4);
    let assassin = put(&mut g, &mut d, 1, bf, ASSASSIN);
    let changeling = put(&mut g, &mut d, 2, bf, CHANGELING);
    let bear = put(&mut g, &mut d, 0, bf, BEAR);
    let cmdr = put(&mut g, &mut d, 3, bf, BEAR);
    let des = Event::new(K::Designate, 0)
        .with_a(cmdr.to_u32())
        .with_seat(SEAT_NONE)
        .with_c(u32::from(designation::COMMANDER) | (1 << 8));
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &des, &[]).expect("cmdr");

    // Non-Assassin, noncombat, damage to creature, and zero combat damage: none tally.
    for ev in [
        gx_core::exec::damage(bear.to_u32(), 1, 2, true),
        gx_core::exec::damage(assassin.to_u32(), 0, 2, false),
        gx_core::exec::damage(assassin.to_u32(), bear.to_u32(), 2, true),
        gx_core::exec::damage(assassin.to_u32(), 0, 0, true),
        gx_core::exec::damage(cmdr.to_u32(), 0, 2, false),
    ] {
        run(&mut g, &mut d, &mut x, &[ev]);
    }
    for s in 0..4 {
        assert_eq!(g.history[s][FREE], 0, "seat {s} should stay 0");
    }

    // Assassin, changeling, and non-Assassin commander combat damage to players tally.
    for (src, victim, ctl) in [(assassin, 0, 1), (changeling, 3, 2), (cmdr, 1, 3)] {
        run(
            &mut g,
            &mut d,
            &mut x,
            &[gx_core::exec::damage(src.to_u32(), victim, 2, true)],
        );
        assert_eq!(g.history[ctl][FREE], 1);
    }
    assert_eq!(g.history[0][FREE], 0);

    // TurnBegin zeroes FREERUNNING_DAMAGE (CR 500.4).
    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    for s in 0..4 {
        assert_eq!(g.history[s][FREE], 0);
    }
}

/// CR 601.2i, 205.2a, 500.4: committed spell casts record filtered
/// noncreature and instant/sorcery tallies beside `CASTS`; creature spells
/// (including artifact creatures) and activated abilities do not.
#[test]
fn cast_committed_records_filtered_spell_cast_tallies() {
    let (mut g, mut d, mut x) = world();
    let stack = zone::stack(4);
    let bear = put(&mut g, &mut d, 1, stack, BEAR);
    let golem = put(&mut g, &mut d, 1, stack, GOLEM);
    let relic = put(&mut g, &mut d, 1, stack, RELIC);
    let bolt = put(&mut g, &mut d, 1, stack, BOLT);
    let ritual = put(&mut g, &mut d, 2, stack, RITUAL);
    // An activated ability on the stack (`stack_source != 0`) is not a spell.
    let src = put(&mut g, &mut d, 3, zone::battlefield(4), RELIC);
    let ab_slot = free_slot(&mut g);
    let push_ab = Event::new(K::PushAbility, 0)
        .with_a(ab_slot as u32)
        .with_b(src.to_u32())
        .with_seat(3);
    let ab = gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &push_ab, &[])
        .expect("push ability");

    for obj in [bear, golem, relic, bolt, ritual, ab] {
        let ev = Event::new(K::CastCommitted, 0).with_a(obj.to_u32());
        run(&mut g, &mut d, &mut x, &[ev]);
    }

    assert_eq!(g.history[1][CASTS], 4);
    assert_eq!(g.history[1][NONCREATURE_CAST], 2);
    assert_eq!(g.history[1][INSTANT_SORCERY_CAST], 1);
    assert_eq!(g.history[2][CASTS], 1);
    assert_eq!(g.history[2][NONCREATURE_CAST], 1);
    assert_eq!(g.history[2][INSTANT_SORCERY_CAST], 1);
    for s in [0, 3] {
        assert_eq!(g.history[s][CASTS], 0);
        assert_eq!(g.history[s][NONCREATURE_CAST], 0);
        assert_eq!(g.history[s][INSTANT_SORCERY_CAST], 0);
    }

    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    for s in 0..4 {
        assert_eq!(g.history[s][CASTS], 0);
        assert_eq!(g.history[s][NONCREATURE_CAST], 0);
        assert_eq!(g.history[s][INSTANT_SORCERY_CAST], 0);
    }
}

/// CR 701.21a, 614.6, 111.7, 500.4: sacrificing a permanent increments its
/// battlefield controller's sacrifice tally (including tokens, stolen
/// permanents, and replacement-exiled sacrifices); destroys and discards do
/// not.
#[test]
fn sacrifice_moves_record_controller_sacrifice_tally() {
    let (mut g, mut d, mut x) = world();
    let bf = zone::battlefield(4);
    let bear = put(&mut g, &mut d, 1, bf, BEAR);
    let relic = put(&mut g, &mut d, 1, bf, RELIC);
    let destroyed = put(&mut g, &mut d, 1, bf, BEAR);
    let held = put(&mut g, &mut d, 1, zone::hand(1), BEAR);
    let (make, tok) = token(&mut g, 1);
    run(&mut g, &mut d, &mut x, &[make]);
    // Stolen permanent: owned by seat 0, put onto the battlefield under seat 2's
    // control (CR 110.2a).
    let stolen_gy = put(&mut g, &mut d, 0, zone::graveyard(0), BEAR);
    let stolen_ev = Event::zone_move(0, stolen_gy.to_u32(), to(bf), Cause::Effect).with_seat(2);
    let stolen = gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &stolen_ev, &[])
        .expect("put stolen");

    let gy1 = to(zone::graveyard(1));
    let gy0 = to(zone::graveyard(0));
    let ex = to(zone::exile(4));

    run(
        &mut g,
        &mut d,
        &mut x,
        &[
            Event::zone_move(0, bear.to_u32(), gy1, Cause::Sacrifice),
            Event::zone_move(0, relic.to_u32(), ex, Cause::Sacrifice),
            Event::zone_move(0, tok.to_u32(), gy1, Cause::Sacrifice),
            Event::zone_move(0, stolen.to_u32(), gy0, Cause::Sacrifice),
            Event::zone_move(0, destroyed.to_u32(), gy1, Cause::Destroy),
            Event::zone_move(0, held.to_u32(), gy1, Cause::Discard),
        ],
    );
    assert_eq!(g.history[1][SACRIFICE_COUNT], 3);
    assert_eq!(g.history[2][SACRIFICE_COUNT], 1);
    for s in [0, 3] {
        assert_eq!(g.history[s][SACRIFICE_COUNT], 0);
    }

    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    for s in 0..4 {
        assert_eq!(g.history[s][SACRIFICE_COUNT], 0);
    }
}

/// CR 700.11, 500.4: a permanent card put into its owner's graveyard from any
/// zone counts once for that owner; a token, an instant, a sorcery and a move
/// that did not end in a graveyard do not; the tally starts over next turn.
#[test]
fn permanent_cards_put_into_a_graveyard_from_any_zone_descend() {
    let (mut g, mut d, mut x) = world();
    let bf = zone::battlefield(4);
    let held = put(&mut g, &mut d, 1, zone::hand(1), BEAR);
    let milled = put(&mut g, &mut d, 1, zone::library(1), FIELD);
    let stack_spell = put(&mut g, &mut d, 1, zone::hand(1), BOLT);
    let sorcery = put(&mut g, &mut d, 1, zone::library(1), RITUAL);
    let exiled = put(&mut g, &mut d, 1, zone::hand(1), BEAR);
    let theirs = put(&mut g, &mut d, 2, bf, RELIC);
    let (make, tok) = token(&mut g, 1);
    run(&mut g, &mut d, &mut x, &[make]);
    let gy1 = to(zone::graveyard(1));
    run(
        &mut g,
        &mut d,
        &mut x,
        &[
            Event::zone_move(0, held.to_u32(), gy1, Cause::Discard),
            Event::zone_move(0, milled.to_u32(), gy1, Cause::Mill),
            Event::zone_move(0, stack_spell.to_u32(), gy1, Cause::Discard),
            Event::zone_move(0, sorcery.to_u32(), gy1, Cause::Mill),
            Event::zone_move(0, exiled.to_u32(), to(zone::exile(4)), Cause::Effect),
            Event::zone_move(0, tok.to_u32(), gy1, Cause::Destroy),
            Event::zone_move(0, theirs.to_u32(), to(zone::graveyard(2)), Cause::Destroy),
        ],
    );
    assert_eq!(g.history[1][DESCENDED_COUNT], 2);
    assert_eq!(g.history[2][DESCENDED_COUNT], 1);
    for s in [0, 3] {
        assert_eq!(g.history[s][DESCENDED_COUNT], 0);
    }
    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    for s in 0..4 {
        assert_eq!(g.history[s][DESCENDED_COUNT], 0);
    }
}

/// A program that reads no tally pays for none: a permanent card put into a
/// graveyard writes no `DESCENDED` row (`Program::tally_reads`).
#[test]
fn an_unread_descended_tally_is_not_written() {
    let (mut g, mut d, mut x) = world();
    let milled = put(&mut g, &mut d, 1, zone::library(1), FIELD);
    let ev = Event::zone_move(0, milled.to_u32(), to(zone::graveyard(1)), Cause::Mill);
    run_with(&Quiet, &mut g, &mut d, &mut x, &[ev]);
    assert_eq!(g.history[1][DESCENDED_COUNT], 0);
}

/// CR 111.2, 500.4: each token created counts once for the seat that created
/// it (two make two), another seat's creation does not count for
/// it, and the tally starts over next turn.
#[test]
fn each_token_created_counts_once_for_its_creator() {
    let (mut g, mut d, mut x) = world();
    for seat in [1, 1, 2] {
        let (make, _) = token(&mut g, seat);
        run(&mut g, &mut d, &mut x, &[make]);
    }
    assert_eq!(g.history[1][CREATED_COUNT], 2);
    assert_eq!(g.history[2][CREATED_COUNT], 1);
    for s in [0, 3] {
        assert_eq!(g.history[s][CREATED_COUNT], 0);
    }
    let tb = Event::new(K::TurnBegin, 0).with_seat(0);
    gx_state::event::emit::<Full, _, St>(&mut g, &mut d, &mut NoLog, &tb, &[]).expect("turn");
    for s in 0..4 {
        assert_eq!(g.history[s][CREATED_COUNT], 0);
    }
}

/// A program that reads no tally pays for none: a token created writes no
/// `TOKENS_CREATED` row (`Program::tally_reads`).
#[test]
fn an_unread_tokens_created_tally_is_not_written() {
    let (mut g, mut d, mut x) = world();
    let (a, _) = token(&mut g, 1);
    run_with(&Quiet, &mut g, &mut d, &mut x, &[a]);
    assert_eq!(g.history[1][CREATED_COUNT], 0);
}

/// A program that reads only one gated tally does not pay for the other: a
/// token created is not counted when only `DESCENDED` is read.
#[test]
fn a_program_reading_descended_alone_does_not_count_tokens() {
    struct OnlyDescended;
    impl Program for OnlyDescended {
        fn tally_reads(&self) -> u64 {
            1 << DESCENDED
        }
        fn face(&self, card: u16, face: u8) -> Face {
            Book.face(card, face)
        }
    }
    let (mut g, mut d, mut x) = world();
    let (a, _) = token(&mut g, 1);
    run_with(&OnlyDescended, &mut g, &mut d, &mut x, &[a]);
    assert_eq!(g.history[1][CREATED_COUNT], 0);
}

/// Declares `atk` (a creature of seat `by`) against `target` (a seat index or
/// the planeswalker's object word, defended by seat `def`), then runs the
/// declaration's mark through `act` as the attack step does (CR 508.1).
fn attack(
    (g, d, x): (&mut St, &mut Dv, &mut Scratch),
    prog: &dyn Program,
    (by, atk): (u8, ObjRef),
    (target, def): (u32, u8),
) {
    let ev = Event::new(K::DeclareAttacker, 0)
        .with_a(atk.to_u32())
        .with_b(target)
        .with_seat(by)
        .with_c(u32::from(def) + 1);
    gx_state::event::emit::<Full, _, St>(g, d, &mut NoLog, &ev, &[]).expect("declare");
    let mark = Event::new(K::LinkSet, 0)
        .with_a(atk.to_u32())
        .with_b(u32::from(gx_core::marks::link::ATTACKS_TURN) | 1 << 16);
    run_with(prog, g, d, x, &[mark]);
}

/// CR 508.6, 500.4: each different opponent a seat declares an attacker
/// against sets its bit once, however many creatures and combats; a creature
/// declared against a planeswalker sets none (CR 508.1b), and the number of
/// bits is the opponents attacked.
#[test]
fn each_opponent_attacked_sets_its_bit_once() {
    let (mut g, mut d, x) = world();
    let bf = zone::battlefield(4);
    let bears: Vec<ObjRef> = (0..4).map(|_| put(&mut g, &mut d, 0, bf, BEAR)).collect();
    let walker = put(&mut g, &mut d, 3, bf, WALKER);
    let at = |s: &mut (Box<St>, Box<Dv>, Box<Scratch>), i: usize, t: (u32, u8)| {
        attack((&mut s.0, &mut s.1, &mut s.2), &Book, (0, bears[i]), t);
    };
    let mut w = (g, d, x);
    at(&mut w, 0, (1, 1));
    at(&mut w, 1, (1, 1));
    assert_eq!(w.0.history[0][ATTACKED_MASK], 0b10);
    at(&mut w, 2, (walker.to_u32(), 3));
    assert_eq!(w.0.history[0][ATTACKED_MASK], 0b10, "a walker is no player");
    at(&mut w, 3, (2, 2));
    assert_eq!(w.0.history[0][ATTACKED_MASK], 0b110);
    for s in [1, 2, 3] {
        assert_eq!(w.0.history[s][ATTACKED_MASK], 0);
    }
    let tb = Event::new(K::TurnBegin, 0).with_seat(1);
    gx_state::event::emit::<Full, _, St>(&mut w.0, &mut w.1, &mut NoLog, &tb, &[]).expect("turn");
    assert_eq!(w.0.history[0][ATTACKED_MASK], 0, "the next turn starts at 0");
}

/// A creature put onto the battlefield attacking never gets the declaration's
/// mark (CR 508.4), so it tallies nothing; and a program that reads no
/// tally pays for none (`Program::tally_reads`).
#[test]
fn an_unread_opponents_attacked_tally_is_not_written() {
    let (mut g, mut d, mut x) = world();
    let bear = put(&mut g, &mut d, 0, zone::battlefield(4), BEAR);
    attack((&mut g, &mut d, &mut x), &Quiet, (0, bear), (1, 1));
    assert_eq!(g.history[0][ATTACKED_MASK], 0);
}

/// CR 404.1, 603.10a, 108.2b, 601.2a, 500.4: cards leaving a graveyard via
/// `ZoneMove` or `CastCommitted` count for the graveyard's owner; tokens
/// ceasing, hand casts, and unread programs count nothing; `TurnBegin` resets.
#[test]
fn cards_leaving_a_graveyard_count_for_the_owner_and_skip_tokens_and_hand_casts() {
    let (mut g, mut d, mut x) = world();
    let emit_one = |g: &mut St, d: &mut Dv, ev: &Event| {
        gx_state::event::emit::<Full, _, St>(g, d, &mut NoLog, ev, &[]).expect("emit")
    };
    let c1 = put(&mut g, &mut d, 1, zone::graveyard(1), BEAR);
    let c2 = put(&mut g, &mut d, 1, zone::graveyard(1), BOLT);
    let hand_card = put(&mut g, &mut d, 1, zone::hand(1), BOLT);
    let (make, tok) = token(&mut g, 1);
    run(&mut g, &mut d, &mut x, &[make]);
    let tok = emit_one(
        &mut g,
        &mut d,
        &Event::zone_move(0, tok.to_u32(), to(zone::graveyard(1)), Cause::Destroy),
    );
    let cease = Event::zone_move(0, tok.to_u32(), to(zone::NONE), Cause::Cease);
    let exiled = Event::zone_move(0, c1.to_u32(), to(zone::exile(4)), Cause::Effect).with_seat(2);
    run(&mut g, &mut d, &mut x, &[cease, exiled]);
    assert_eq!((g.history[1][LEFT_YARD_COUNT], g.history[2][LEFT_YARD_COUNT]), (1, 0));
    let c2 = emit_one(&mut g, &mut d, &Event::new(K::PushSpell, 0).with_a(c2.to_u32()).with_seat(2));
    let hc = emit_one(&mut g, &mut d, &Event::new(K::PushSpell, 0).with_a(hand_card.to_u32()).with_seat(1));
    let gy = Event::new(K::CastCommitted, 0).with_a(c2.to_u32()).with_seat(2).with_cause(gx_core::exec::zone_code::GRAVEYARD);
    let h = Event::new(K::CastCommitted, 0).with_a(hc.to_u32()).with_seat(1).with_cause(gx_core::exec::zone_code::HAND);
    run(&mut g, &mut d, &mut x, &[gy, h]);
    assert_eq!((g.history[1][LEFT_YARD_COUNT], g.history[2][LEFT_YARD_COUNT]), (2, 0));
    emit_one(&mut g, &mut d, &Event::new(K::TurnBegin, 0).with_seat(0));
    assert_eq!(g.history[1][LEFT_YARD_COUNT], 0);
    let c3 = put(&mut g, &mut d, 1, zone::graveyard(1), BEAR);
    run_with(&Quiet, &mut g, &mut d, &mut x, &[Event::zone_move(0, c3.to_u32(), to(zone::exile(4)), Cause::Effect)]);
    assert_eq!(g.history[1][LEFT_YARD_COUNT], 0);
}
