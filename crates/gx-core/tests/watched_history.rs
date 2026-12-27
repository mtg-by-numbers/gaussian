//! Watched filters (#4400, CR 603.6a, 608.2h, 700.4, 110.2a): the permanents
//! that enter or die under a seat's control and pass a watch of the program
//! count in the watch's tally id (`WATCH_FROM + k`), one `Tally` row per seat
//! and id, in the batch that moved them. Two watches in one batch each count
//! their own; a death reads the controller and the types it last had on the
//! battlefield; a played land counts; a program that watches nothing writes
//! no watch row.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_compile::filter::{Site, Subtypes, compile};
use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::act::{self, Acted};
use gx_ir::filter::{CardType, Filter};
use gx_prog::spell::tally::{MAX_WATCHES, WATCH_FROM, Watch, edge};
use gx_state::event::Event;
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

const BEAR: u16 = 301;
const FOREST: u16 = 302;
/// A creature whose other face is an artifact creature.
const CHANGER: u16 = 303;

fn watch(edge: u8, t: CardType) -> Watch {
    let st = Subtypes::default();
    Watch {
        edge,
        filter: compile(&Filter::Type(t), Site::Other, &st).expect("compiles"),
    }
}

struct Prog(Vec<Watch>);

impl Program for Prog {
    fn face(&self, card: u16, face: u8) -> Face {
        match card {
            CHANGER => Face {
                types: CREATURE | if face == 1 { ARTIFACT } else { 0 },
                power: 2,
                toughness: 2,
                ..Default::default()
            },
            BEAR => Face { types: CREATURE, power: 2, toughness: 2, ..Default::default() },
            FOREST => Face { types: LAND, ..Default::default() },
            _ => Face::default(),
        }
    }
    fn history_watches(&self) -> &[Watch] {
        &self.0
    }
}

struct Rig {
    prog: Prog,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
}

impl Rig {
    fn new(watches: Vec<Watch>) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        g.turn_plan.turn_no = 1;
        (g.seats[0].life, g.seats[1].life) = (20, 20);
        Self {
            prog: Prog(watches),
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
        }
    }
    /// Setup at turn 0, as `turn_history_record` does.
    fn put(&mut self, slot: u16, card: u16, owner: u8, dest: u8) -> ObjRef {
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(dest, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let turn = std::mem::replace(&mut self.g.turn_plan.turn_no, 0);
        let made = gx_state::event::emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.turn_plan.turn_no = turn;
        made
    }
    fn act(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let res = act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, rows, &[], &[])
            .unwrap();
        assert!(matches!(res, Acted::Done { .. }));
    }
    /// The seat's tally of watch `k`.
    fn tally(&self, seat: usize, k: usize) -> u16 {
        self.g.history[seat][usize::from(WATCH_FROM) + k]
    }
}

/// Two watches in one batch: a creature and a land die together under seat 0,
/// a second creature dies under seat 1; each watch counts its own, per seat.
#[test]
fn two_watches_in_one_batch_each_count_their_own() {
    let mut r = Rig::new(vec![watch(edge::DIED, CardType::Creature), watch(edge::DIED, CardType::Land)]);
    let bf = zone::battlefield(n4::N);
    let objs = [
        r.put(0, BEAR, 0, bf),
        r.put(1, BEAR, 0, bf),
        r.put(2, FOREST, 0, bf),
        r.put(3, BEAR, 1, bf),
    ];
    let gy = |s| pack_dest(zone::graveyard(s), Pos::Top);
    let rows: Vec<Event> = [(0, 0), (1, 0), (2, 0), (3, 1)]
        .iter()
        .map(|&(i, s)| Event::zone_move(0, objs[i].to_u32(), gy(s), Cause::Destroy))
        .collect();
    r.act(&rows);
    assert_eq!((r.tally(0, 0), r.tally(0, 1)), (2, 1), "two bears, one land under seat 0");
    assert_eq!((r.tally(1, 0), r.tally(1, 1)), (1, 0), "one bear under seat 1");
}

/// A watch on entering counts a creature put onto the battlefield and a
/// played land alike, for the seat that controls it (CR 110.2a).
#[test]
fn an_entering_permanent_and_a_played_land_count() {
    let mut r = Rig::new(vec![watch(edge::ENTERED, CardType::Creature), watch(edge::ENTERED, CardType::Land)]);
    let bf = zone::battlefield(n4::N);
    let bear = r.put(0, BEAR, 0, zone::hand(0));
    let forest = r.put(1, FOREST, 0, zone::hand(0));
    r.act(&[Event::zone_move(0, bear.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect)]);
    assert_eq!((r.tally(0, 0), r.tally(0, 1)), (1, 0));
    r.act(&[Event::zone_move(0, forest.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Play)]);
    assert_eq!((r.tally(0, 0), r.tally(0, 1)), (1, 1), "a land play is tested too");
    assert_eq!((r.tally(1, 0), r.tally(1, 1)), (0, 0));
}

/// A program that watches nothing writes no watch tally and keeps the quiet
/// land-play path.
#[test]
fn a_program_with_no_watch_writes_none() {
    let mut r = Rig::new(Vec::new());
    let bf = zone::battlefield(n4::N);
    let forest = r.put(0, FOREST, 0, zone::hand(0));
    r.act(&[Event::zone_move(0, forest.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Play)]);
    let row = &r.g.history[0];
    assert!(
        row[usize::from(WATCH_FROM)..usize::from(WATCH_FROM) + MAX_WATCHES]
            .iter()
            .all(|&n| n == 0)
    );
}

/// #4402, CR 508.1a, 508.4: a declared attacker (the `ATTACKS_TURN` mark of
/// the declaration batch) that passes an `ATTACKED` watch counts once for the
/// seat that controls it; one that fails the filter, another mark, and a
/// creature put onto the battlefield attacking (no mark) count nothing; an
/// `ENTERED` watch is not asked.
#[test]
fn a_declared_attacker_counts_for_its_controller() {
    let mut r = Rig::new(vec![
        watch(edge::ATTACKED, CardType::Creature),
        watch(edge::ATTACKED, CardType::Land),
        watch(edge::ENTERED, CardType::Creature),
    ]);
    let bf = zone::battlefield(n4::N);
    let (a, b, c) = (r.put(0, BEAR, 0, bf), r.put(1, BEAR, 1, bf), r.put(2, BEAR, 0, bf));
    let mark = |o: ObjRef, link: u16| {
        Event::new(gx_state::event::EventKind::LinkSet, 0)
            .with_a(o.to_u32())
            .with_b(u32::from(link) | 1 << 16)
    };
    let attacks = gx_core::marks::link::ATTACKS_TURN;
    r.act(&[mark(a, attacks), mark(b, attacks)]);
    assert_eq!((r.tally(0, 0), r.tally(0, 1), r.tally(0, 2)), (1, 0, 0));
    assert_eq!((r.tally(1, 0), r.tally(1, 1), r.tally(1, 2)), (1, 0, 0), "its own controller's");
    r.act(&[mark(c, gx_core::marks::link::ATTACKS_TURN - 1)]);
    assert_eq!(r.tally(0, 0), 1, "another mark counts nothing");
}

/// CR 508.1a: "creatures you attacked with" counts creatures. One that attacks in two combats of
/// a turn (its mark then holds 2) counts once, a second creature adds one. Where the filter asks
/// for what can change, a creature that passes only the second time still counts, beside one that
/// has counted already.
#[test]
fn a_creature_that_attacks_twice_counts_once() {
    let mut r = Rig::new(vec![
        watch(edge::ATTACKED, CardType::Creature),
        watch(edge::ATTACKED, CardType::Artifact),
    ]);
    let bf = zone::battlefield(n4::N);
    let (a, b) = (r.put(0, CHANGER, 0, bf), r.put(1, CHANGER, 0, bf));
    let mark = |o: ObjRef, nth: u32| {
        Event::new(gx_state::event::EventKind::LinkSet, 0)
            .with_a(o.to_u32())
            .with_b(u32::from(gx_core::marks::link::ATTACKS_TURN) | nth << 16)
    };
    let turn = |o: ObjRef| {
        Event::new(gx_state::event::EventKind::SetFace, 0).with_a(o.to_u32()).with_c(1)
    };
    r.act(&[turn(a)]);
    r.act(&[mark(a, 1)]);
    assert_eq!((r.tally(0, 0), r.tally(0, 1)), (1, 1));
    r.act(&[mark(a, 2)]);
    assert_eq!(r.tally(0, 0), 1, "the same creature");
    r.act(&[mark(b, 1)]);
    let before = r.tally(0, 1);
    r.act(&[turn(b)]);
    r.act(&[mark(b, 2)]);
    assert_eq!(r.tally(0, 0), 2, "two creatures");
    assert_eq!(r.tally(0, 1), before + 1, "an artifact only as it attacks again");
}

/// #5512, CR 111.2, 603.6a: a token a `Cause::Create` row puts onto the
/// battlefield counts once for the seat that created it in each `CREATED`
/// watch it passes, at four seats; another seat's creation, a token that fails
/// the filter, a permanent that enters by another cause and a created token
/// an `ENTERED` watch alone covers do not count for it.
#[test]
fn a_created_token_counts_once_for_its_creator() {
    use gx_state::event::emit::CREATE_TOKEN;
    let mut r = Rig::new(vec![
        watch(edge::CREATED, CardType::Creature),
        watch(edge::CREATED, CardType::Land),
        watch(edge::ENTERED, CardType::Creature),
    ]);
    let bf = zone::battlefield(n4::N);
    let make = |r: &mut Rig, slot: u32, seat: u8, card: u16| {
        let ev = Event::zone_move(0, slot | u32::from(card) << 16, pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24)
            .with_flags(CREATE_TOKEN);
        r.act(&[ev]);
    };
    // Two bears for seat 2 in one batch's worth of turns, one for seat 3.
    make(&mut r, 10, 2, BEAR);
    make(&mut r, 11, 2, BEAR);
    make(&mut r, 12, 3, BEAR);
    assert_eq!([0, 1, 2, 3].map(|s| r.tally(s, 0)), [0, 0, 2, 1], "created, per creator");
    assert_eq!([0, 1, 2, 3].map(|s| r.tally(s, 1)), [0; 4], "a creature is no land");
    assert_eq!([0, 1, 2, 3].map(|s| r.tally(s, 2)), [0, 0, 2, 1], "entered, as before");
    // A creature card put onto the battlefield (not created) is entered, not created.
    let card = r.put(40, BEAR, 1, zone::hand(1));
    r.act(&[Event::zone_move(0, card.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect)]);
    assert_eq!(r.tally(1, 0), 0);
    assert_eq!(r.tally(1, 2), 1);
}

/// CR 601.2i: a spell that becomes cast counts once for its caster in each `CAST` watch it passes,
/// at four seats; an ability, a spell of another kind, a copy put onto the stack (CR 707.10) and
/// an entering permanent count nothing, and the next turn starts at 0 (CR 500.4).
#[test]
fn a_cast_spell_counts_for_its_caster() {
    use gx_state::event::EventKind as K;
    let mut r = Rig::new(vec![
        watch(edge::CAST, CardType::Creature),
        watch(edge::CAST, CardType::Artifact),
        watch(edge::ENTERED, CardType::Creature),
    ]);
    let stack = zone::stack(n4::N);
    let bf = zone::battlefield(n4::N);
    let cast = |o: ObjRef| Event::new(K::CastCommitted, 0).with_a(o.to_u32());
    let (a, b) = (r.put(0, BEAR, 2, stack), r.put(1, BEAR, 3, stack));
    let land = r.put(2, FOREST, 2, stack);
    let _copy = r.put(3, BEAR, 2, stack);
    for o in [a, b, land] {
        r.act(&[cast(o)]);
    }
    assert_eq!([0, 1, 2, 3].map(|s| r.tally(s, 0)), [0, 0, 1, 1], "per caster");
    assert_eq!([0, 1, 2, 3].map(|s| r.tally(s, 1)), [0; 4], "a bear is no artifact");
    assert_eq!(r.tally(2, 2), 0, "cast, not entered");
    r.act(&[Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Resolve)]);
    assert_eq!((r.tally(2, 0), r.tally(2, 2)), (1, 1), "entering is no second cast");
    let tb = Event::new(K::TurnBegin, 0).with_seat(1);
    gx_state::event::emit::<J, (), St>(&mut r.g, &mut r.d, &mut (), &tb, &[]).unwrap();
    assert_eq!((r.tally(2, 0), r.tally(3, 0)), (0, 0));
}

/// CR 701.9a, 701.21a, 404.1, 111.7: a discarded card counts for its owner wherever it goes, a
/// sacrifice for the permanent's controller, and a card put into a graveyard for its owner, a token
/// for nobody.
#[test]
fn a_moved_card_counts_for_the_player_of_its_edge() {
    let mut r = Rig::new(vec![
        watch(edge::DISCARDED, CardType::Creature),
        watch(edge::SACRIFICED, CardType::Creature),
        watch(edge::PUT_INTO_GRAVEYARD, CardType::Creature),
    ]);
    let bf = zone::battlefield(n4::N);
    let gy = |s| pack_dest(zone::graveyard(s), Pos::Top);
    let a = r.put(0, BEAR, 2, zone::hand(2));
    let b = r.put(1, BEAR, 2, zone::hand(2));
    let land = r.put(2, FOREST, 2, zone::hand(2));
    let exile = pack_dest(zone::exile(n4::N), Pos::Top);
    r.act(&[
        Event::zone_move(0, a.to_u32(), gy(2), Cause::Discard),
        Event::zone_move(0, b.to_u32(), exile, Cause::Discard),
        Event::zone_move(0, land.to_u32(), gy(2), Cause::Discard),
    ]);
    assert_eq!([0, 1, 2].map(|k| r.tally(2, k)), [2, 0, 1]);
    let token = r.put(3, BEAR, 1, bf);
    r.g.slots[3].status |= zone::status::TOKEN;
    let bear = r.put(4, BEAR, 1, bf);
    r.act(&[
        Event::zone_move(0, token.to_u32(), gy(1), Cause::Sacrifice),
        Event::zone_move(0, bear.to_u32(), gy(1), Cause::Destroy),
    ]);
    assert_eq!([0, 1, 2].map(|k| r.tally(1, k)), [0, 1, 1]);
    assert_eq!([0, 1, 2].map(|k| r.tally(2, k)), [2, 0, 1]);
}
