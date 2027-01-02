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
use gx_core::marks::attacks;
use gx_ir::filter::{CardType, Filter};
use gx_prog::spell::tally::{MAX_WATCHES, WATCH_FROM, Watch, edge};
use gx_state::event::{Event, open_mark, rollback};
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
        batches: false,
        span: 0,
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

/// CR 508.1a: "creatures you attacked with" counts creatures: one that attacks again in the turn
/// counts once in each watch it passed at any of its attacks. The watch of artifacts has a flag in
/// the creature's mark, for its answer may change between two attacks; two such watches have two.
/// An object that left and came back is another creature (CR 400.7).
#[test]
fn a_creature_that_attacks_twice_counts_once_in_each_watch() {
    let mut r = Rig::new(vec![
        watch(edge::ATTACKED, CardType::Creature),
        watch(edge::ENTERED, CardType::Artifact),
        watch(edge::ATTACKED, CardType::Artifact),
        watch(edge::ATTACKED, CardType::Land),
    ]);
    let bf = zone::battlefield(n4::N);
    let attack = |r: &mut Rig, o: ObjRef, passed: u16| {
        let now = attacks::of(&mut *r.g, o.to_u32()).again(passed);
        r.act(&[now.event(o.to_u32())]);
    };
    let face = |r: &mut Rig, o: ObjRef, f: u8| {
        r.act(&[Event::new(gx_state::event::EventKind::SetFace, 0).with_a(o.to_u32()).with_c(u32::from(f))]);
    };
    let counts = |r: &Rig| (r.tally(0, 0), r.tally(0, 2), r.tally(0, 3));
    // An artifact at each of its attacks.
    let a = r.put(0, CHANGER, 0, bf);
    face(&mut r, a, 1);
    attack(&mut r, a, 1);
    assert_eq!(counts(&r), (1, 1, 0));
    attack(&mut r, a, 1);
    assert_eq!(counts(&r), (1, 1, 0), "the same creature");
    // An artifact only as it attacks again.
    let b = r.put(1, CHANGER, 0, bf);
    attack(&mut r, b, 0);
    assert_eq!(counts(&r), (2, 1, 0));
    face(&mut r, b, 1);
    attack(&mut r, b, 1);
    assert_eq!(counts(&r), (2, 2, 0), "it counts by its second attack");
    // An artifact at the first attack only, and once more at a third.
    let c = r.put(2, CHANGER, 0, bf);
    face(&mut r, c, 1);
    attack(&mut r, c, 1);
    face(&mut r, c, 0);
    attack(&mut r, c, 0);
    face(&mut r, c, 1);
    attack(&mut r, c, 1);
    assert_eq!(counts(&r), (3, 3, 0));
    let held = attacks::of(&mut *r.g, c.to_u32());
    assert_eq!((held.times, held.counted), (3, 1));
    assert_eq!(attacks::of(&mut *r.g, b.to_u32()).times, 2);
}

/// The number of attacks stops at 15 and never runs into the flags.
#[test]
fn an_attack_count_stops_below_the_flags() {
    let mut x = attacks::Attacks::default();
    for _ in 0..40 {
        x = x.again(0b1000_0000_0001);
    }
    let back = attacks::Attacks::written(&x.event(7)).expect("its own mark");
    assert_eq!((back.times, back.counted), (15, 0b1000_0000_0001));
    assert_eq!(attacks::Attacks::written(&Event::tap(0, 7)), None);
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

/// CR 120.3, 510.2, 608.2h: the points dealt to a player count for that player in the watch of their
/// kind, combat or not, whose filter the source passes, also a source that has left; damage dealt to
/// a permanent counts nothing.
#[test]
fn damage_dealt_to_a_player_counts_by_its_kind_and_source() {
    let mut r = Rig::new(vec![
        watch(edge::COMBAT_DAMAGE, CardType::Creature),
        watch(edge::NONCOMBAT_DAMAGE, CardType::Creature),
        watch(edge::NONCOMBAT_DAMAGE, CardType::Land),
    ]);
    let bf = zone::battlefield(n4::N);
    let (bear, land, other) = (r.put(0, BEAR, 0, bf), r.put(1, FOREST, 0, bf), r.put(2, BEAR, 1, bf));
    let hit = |by: ObjRef, to: u32, n: u32, combat: bool| {
        Event::new(gx_state::event::EventKind::DamageDealt, 0)
            .with_flags(u8::from(combat))
            .with_a(by.to_u32())
            .with_b(to)
            .with_c(n)
    };
    let counts = |r: &Rig, s: usize| (r.tally(s, 0), r.tally(s, 1), r.tally(s, 2));
    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    r.act(&[hit(bear, 1, 3, true)]);
    assert_eq!(counts(&r, 1), (3, 0, 0));
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "the count is undone with the damage");
    r.act(&[hit(bear, 1, 3, true), hit(land, 1, 2, true)]);
    assert_eq!(counts(&r, 1), (3, 0, 0), "combat damage by the creature");
    r.act(&[hit(bear, 1, 1, false), hit(land, 1, 4, false)]);
    assert_eq!(counts(&r, 1), (3, 1, 4), "each kind of source its own");
    r.act(&[hit(bear, other.to_u32(), 1, true)]);
    assert_eq!(counts(&r, 1), (3, 1, 4), "a creature was hit, no player");
    assert_eq!(counts(&r, 0), (0, 0, 0));
}

/// CR 603.6a, 400.7: a watch of another permanent's entry marks each permanent it counts with the
/// seat and the watches it passed as it entered. Two that enter together have a mark each; a
/// watch of any other edge writes none, and undo takes the marks back with the counts.
#[test]
fn an_entry_counted_for_another_marks_the_permanent() {
    use gx_core::marks::{link::OWN_ENTRY, link_value};
    use gx_prog::spell::tally::{another_flag, own_entry};
    let watches = vec![
        watch(edge::ENTERED, CardType::Creature),
        watch(edge::ANOTHER_ENTERED, CardType::Creature),
        watch(edge::ANOTHER_ENTERED, CardType::Land),
    ];
    let mut r = Rig::new(watches.clone());
    let (bf, id) = (zone::battlefield(n4::N), |k: u16| WATCH_FROM + k);
    let (a, b) = (r.put(0, BEAR, 1, zone::hand(1)), r.put(1, FOREST, 1, zone::hand(1)));
    let enter =
        |o: ObjRef| Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect);
    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    r.act(&[enter(a), enter(b)]);
    assert_eq!((r.tally(1, 0), r.tally(1, 1), r.tally(1, 2)), (1, 1, 1));
    // CR 400.7: the permanents are new objects.
    let mut mark = |slot: u16| {
        let incarnation = r.g.slots[usize::from(slot)].incarnation;
        link_value(&mut *r.g, ObjRef { slot, incarnation }.to_u32(), OWN_ENTRY)
    };
    let (va, vb) = (mark(0), mark(1));
    assert!(own_entry(&watches, id(1), 1, va) && own_entry(&watches, id(2), 1, vb));
    assert!(!own_entry(&watches, id(2), 1, va), "the creature is no land");
    assert!(!own_entry(&watches, id(1), 0, va), "it counted for the other seat");
    assert!(!own_entry(&watches, id(0), 1, va), "the plain watch leaves nothing out");
    assert_eq!((another_flag(&watches, 0), another_flag(&watches, 1)), (None, Some(8)));
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "the marks are undone with the counts");
}

/// A program that asks for no "another" writes no mark.
#[test]
fn a_plain_entry_watch_marks_nothing() {
    let mut r = Rig::new(vec![watch(edge::ENTERED, CardType::Creature)]);
    let a = r.put(0, BEAR, 0, zone::hand(0));
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    r.act(&[Event::zone_move(0, a.to_u32(), to, Cause::Effect)]);
    assert_eq!(r.tally(0, 0), 1);
    assert!(!gx_core::marks::any_mark(&mut *r.g, gx_core::marks::link::OWN_ENTRY));
}

/// A swarm that enters in one batch has a mark each, and one that the link pool has no room for is
/// a capacity stall before anything is written, not a creature that takes itself for another.
#[test]
fn a_swarm_marks_each_and_a_full_pool_is_a_stall() {
    let rows = |r: &mut Rig, n: u16| -> Vec<Event> {
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        (0..n)
            .map(|i| Event::zone_move(0, r.put(i, BEAR, 0, zone::hand(0)).to_u32(), to, Cause::Effect))
            .collect()
    };
    let another = || Rig::new(vec![watch(edge::ANOTHER_ENTERED, CardType::Creature)]);
    let marks = |r: &Rig| {
        let own = |l: &&_| -> bool {
            let l: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord = l;
            l.link == gx_core::marks::link::OWN_ENTRY
        };
        r.g.links.iter().filter(own).count()
    };
    let mut r = another();
    let all = rows(&mut r, 200);
    r.act(&all);
    assert_eq!((r.tally(0, 0), marks(&r)), (200, 200));

    let mut r = another();
    let room = r.g.links.len() as u16;
    let all = rows(&mut r, room + 1);
    let before = *r.g;
    let mut pcx = PullCx::new(&r.prog, &mut *r.x);
    let res = act::act::<J, (), St>(&mut r.g, &mut r.d, &mut (), &mut pcx, &all, &[], &[]);
    assert!(matches!(res, Err(act::ActError::Replace(gx_core::replace::ReplError::Staging))), "{res:?}");
    assert!(*r.g == before, "nothing was written");
}

/// `n` damage that is no combat damage, from `by` to `to`.
fn hurt(by: ObjRef, to: ObjRef, n: u32) -> Event {
    Event::new(gx_state::event::EventKind::DamageDealt, 0)
        .with_a(by.to_u32())
        .with_b(to.to_u32())
        .with_c(n)
}

/// The rows of sum `k`: whose, by which seat's sources, how many points.
fn sums(r: &Rig, k: u16) -> Vec<(u32, u8, u16)> {
    use gx_core::marks::link::DAMAGE_SUM;
    use gx_prog::spell::tally::damage_sum_parts;
    let of = |l: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord| {
        let (seat, n) = damage_sum_parts(l.value);
        (l.link == DAMAGE_SUM + k).then_some((l.owner, seat, n))
    };
    let mut rows: Vec<_> = r.g.links.iter().filter_map(of).collect();
    rows.sort_unstable();
    rows
}

/// CR 120.3, 109.4: a permanent keeps the points it was dealt, apart for each player who controlled a
/// source, in the sum of each watch the source passes: more in one batch and in later ones are added,
/// a land that is dealt damage keeps none (CR 120.1a), and undo takes the points back.
#[test]
fn a_permanent_keeps_the_damage_it_was_dealt_by_each_players_sources() {
    let mut r = Rig::new(vec![
        watch(edge::DEALT_TO, CardType::Creature),
        watch(edge::DIED, CardType::Creature),
        watch(edge::DEALT_TO, CardType::Artifact),
    ]);
    let bf = zone::battlefield(n4::N);
    let (a, b) = (r.put(0, BEAR, 0, bf), r.put(1, BEAR, 1, bf));
    let (hit, land) = (r.put(2, BEAR, 1, bf), r.put(3, FOREST, 1, bf));
    r.act(&[hurt(a, hit, 1), hurt(b, hit, 2), hurt(a, hit, 3), hurt(a, land, 9), hurt(land, hit, 5)]);
    assert_eq!(sums(&r, 0), [(hit.to_u32(), 0, 4), (hit.to_u32(), 1, 2)]);
    assert_eq!(sums(&r, 1), [], "no source is an artifact");
    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    r.act(&[hurt(b, hit, 9000), hurt(hit, a, 1)]);
    let most = gx_prog::spell::tally::MAX_POINTS;
    assert_eq!(sums(&r, 0), [(a.to_u32(), 1, 1), (hit.to_u32(), 0, 4), (hit.to_u32(), 1, most)]);
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "the points are undone with the damage");
    let marks = 0..gx_prog::spell::tally::MAX_SUMS as u16;
    assert!(marks.into_iter().all(|k| gx_core::marks::link::is_per_turn(gx_core::marks::link::DAMAGE_SUM + k)));
}

/// 200 permanents hurt in one batch keep a row each, and 200 sources of one player are one row. With no
/// room for one more row the batch is a capacity stall before anything is written, never a sum that
/// is too small; a permanent that has its row is still hurt.
#[test]
fn a_full_pool_stalls_the_damage_that_a_sum_would_leave_out() {
    let summed = || Rig::new(vec![watch(edge::DEALT_TO, CardType::Creature)]);
    let bears = |r: &mut Rig, n: u16| -> Vec<ObjRef> {
        (0..n).map(|i| r.put(i, BEAR, 0, zone::battlefield(n4::N))).collect()
    };
    let mut r = summed();
    let all = bears(&mut r, 201);
    r.act(&all[1..].iter().map(|&o| hurt(all[0], o, 1)).collect::<Vec<_>>());
    assert_eq!(sums(&r, 0).len(), 200);
    r.act(&all[1..].iter().map(|&o| hurt(o, all[0], 1)).collect::<Vec<_>>());
    assert_eq!(sums(&r, 0).len(), 201);
    assert!(sums(&r, 0).contains(&(all[0].to_u32(), 0, 200)));

    let mut r = summed();
    let room = r.g.links.len() as u16;
    let all = bears(&mut r, room + 1);
    let rows: Vec<Event> = all[..usize::from(room)].iter().map(|&o| hurt(all[0], o, 1)).collect();
    for part in rows.chunks(100) {
        r.act(part);
    }
    assert_eq!(sums(&r, 0).len(), usize::from(room), "the pool is full");
    let before = *r.g;
    let mut pcx = PullCx::new(&r.prog, &mut *r.x);
    let one = [hurt(all[0], all[usize::from(room)], 1)];
    let res = act::act::<J, (), St>(&mut r.g, &mut r.d, &mut (), &mut pcx, &one, &[], &[]);
    assert!(matches!(res, Err(act::ActError::Replace(gx_core::replace::ReplError::Staging))), "{res:?}");
    assert!(*r.g == before, "nothing was written");
    r.act(&[hurt(all[1], all[2], 1)]);
    assert!(sums(&r, 0).contains(&(all[2].to_u32(), 0, 2)));
}

/// CR 120.4, 510.2, 400.7: a source keeps the points it dealt, to players and permanents alike, for the
/// player who controlled it, and in a sum of combat damage only those a player was dealt. Two sources of
/// one batch have a row each.
#[test]
fn a_source_keeps_the_damage_it_dealt() {
    let mut r = Rig::new(vec![
        watch(edge::DEALT_BY, CardType::Creature),
        watch(edge::COMBAT_DEALT_BY, CardType::Creature),
        watch(edge::DEALT_TO, CardType::Creature),
    ]);
    let bf = zone::battlefield(n4::N);
    let (a, b) = (r.put(0, BEAR, 0, bf), r.put(1, BEAR, 1, bf));
    let land = r.put(2, FOREST, 0, bf);
    let player = |by: ObjRef, seat: u32, n: u32, combat: bool| {
        hurt(by, a, n).with_b(seat).with_flags(u8::from(combat))
    };
    r.act(&[player(a, 1, 2, true), player(b, 0, 3, false), hurt(a, b, 4).with_flags(1), player(land, 1, 9, false)]);
    assert_eq!(sums(&r, 0), [(a.to_u32(), 0, 6), (b.to_u32(), 1, 3)]);
    assert_eq!(sums(&r, 1), [(a.to_u32(), 0, 2)]);
    assert_eq!(sums(&r, 2), [(b.to_u32(), 0, 4)], "kept on what was dealt it");
}
