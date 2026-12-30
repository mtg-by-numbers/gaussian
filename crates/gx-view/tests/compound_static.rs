//! CR 611.3a, 613.6, 102.2, 800.4a: a static whose condition is a tree of others
//! (`static_cond::COMPOUND`). For each kind of condition that can stand in a tree, only the fact
//! it reads is moved, on and off and on again, and after each change the views as they were kept
//! must be the views of a rebuild: a leaf whose wake bit were missing would keep the old size. The
//! source has a static of no other condition, so nothing else wakes the views.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::statics::{self, CondTree};
use gx_ir::arith::History;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::Counter;
use gx_ir::filter::{CardType, Filter as IrFilter, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond as C};
use gx_prog::spell::Spell;
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// The source: a 1/1 Aura creature with "+2/+2 to this" while the tree holds.
const SOURCE: u16 = 1;
/// An artifact with a blue mana cost.
const URN: u16 = 2;
/// The slots of the source and of the creature it may be attached to.
const SRC: u16 = 0;
const HOST: u16 = 1;
/// The first slot of the urns, two for each seat: one on the battlefield, one in the library.
const URNS: u16 = 2;

struct Prog {
    tree: CondTree,
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == URN { types::ARTIFACT } else { types::CREATURE },
            power: 1,
            toughness: 1,
            attach: if card == SOURCE { attach::AURA } else { 0 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        const ONE: [Static; 1] = [Static {
            routine: 1,
            parts: 1,
            zones: 0,
        }];
        if card == SOURCE { &ONE } else { &[] }
    }
    fn part(&self, _routine: u16, i: u8) -> Option<Part> {
        (i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == SOURCE { static_cond::COMPOUND } else { static_cond::NONE }
    }
    fn static_cond_tree(&self, card: u16, _face: u8, _i: u8) -> Option<static_cond::Compound<'_>> {
        (card == SOURCE).then(|| self.tree.compound())
    }
    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == URN).then_some(Spell {
            cost: [0, 1, 0, 0, 0, 0, 0, 0],
            ..Spell::EMPTY
        })
    }
    fn tally_reads(&self) -> u64 {
        u64::MAX
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
}

/// The tree a static "+2/+2 to this" under `c` compiles to.
fn compiled(c: C) -> Result<CondTree, String> {
    let two = || Amount::Fixed(2);
    gated(Change::Pump { power: two(), toughness: two() }, c)
}

/// The tree of a static that makes `change` to its source while `c`.
fn gated(change: Change, c: C) -> Result<CondTree, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: None,
    };
    let st = Subtypes::default();
    let row = statics::row(&s, &st, &mut Vec::new())?;
    statics::cond_tree(&c, &row.parts, &st)
}

impl World {
    /// Four seats at 20 life, seat 3 active; the source is seat 0's.
    fn new(c: C) -> Self {
        let p = Prog {
            tree: compiled(c).expect("compiles"),
        };
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p,
        };
        w.em(Event::new(K::GameSetup, 0).with_seat(0).with_b(20).with_c(4));
        for f in &mut w.g.seat_facts[..4] {
            f.start_life = 20;
        }
        w.em(Event::new(K::TurnBegin, 0).with_seat(3));
        w.create(0, SRC, SOURCE, zone::battlefield(N));
        w.create(1, HOST, 9, zone::battlefield(N));
        for s in 0..4u8 {
            let at = URNS + 2 * u16::from(s);
            w.create(s, at, URN, zone::battlefield(N));
            w.create(s, at + 1, URN, zone::library(usize::from(s)));
        }
        w
    }
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }
    fn create(&mut self, seat: u8, slot: u16, card: u16, to: u8) {
        let to = pack_dest(to, Pos::Top);
        self.em(Event::zone_move(0, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24));
    }
    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }
    fn go(&mut self, slot: u16, to: u8) {
        let o = self.obj(slot);
        self.em(Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Effect));
    }
    /// Whether the source has its bonus, after the kept views were compared with rebuilt ones.
    fn on(&mut self, what: &str) -> bool {
        chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
        let mut full = Box::new(Dv::ZERO);
        chars::pull(&*self.g, &mut *full, &self.p, &mut *self.w).expect("rebuilt");
        for s in 0..S {
            let (a, b) = (self.d.view(), full.view());
            let of = |v| {
                let mut e = chars::get(v, s).unwrap_or(ChEntry::ZERO);
                (e.r#gen, e.changed) = (0, 0);
                e
            };
            assert!(of(&a) == of(&b), "{what}: slot {s} is not as rebuilt");
        }
        chars::get(&self.d.view(), usize::from(SRC)).expect("source").power == 3
    }
}

/// The facts the leaves read, one a leaf.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fact {
    Controls,
    Untapped,
    Commander,
    Life,
    OverStart,
    Turn,
    Blessing,
    Speed,
    Yard,
    YardTypes,
    Hand,
    Devotion,
    History,
    Poison,
    SourceTapped,
    SourceCounter,
    SourceHit,
    HostMonarch,
    HostNotMonarch,
    HostType,
}
use Fact::*;

/// Facts of one player: each can be asked of some player of a group.
const SEATS: [Fact; 14] = [
    Controls, Untapped, Commander, Life, OverStart, Turn, Blessing, Speed, Yard, YardTypes, Hand,
    Devotion, History, Poison,
];
/// Facts of the source and of what it is attached to.
const SOURCES: [Fact; 6] = [
    SourceTapped,
    SourceCounter,
    SourceHit,
    HostMonarch,
    HostNotMonarch,
    HostType,
];

fn leaf(f: Fact) -> C {
    let artifact = || IrFilter::Type(CardType::Artifact);
    let of = |x| C::SourceMatches(Box::new(x));
    match f {
        Controls => C::ControlsAtLeast(CardType::Artifact, 2),
        Untapped => C::ControlsWhere {
            filter: Box::new(IrFilter::AllOf(vec![artifact(), IrFilter::Tapped])),
            n: 1,
        },
        Commander => C::ControlsCommander,
        Life => C::LifeAtLeast(25),
        OverStart => C::LifeOverStart(4),
        Turn => C::DuringYourTurn,
        Blessing => C::CitysBlessing,
        Speed => C::MaxSpeed,
        Yard => C::YardAtLeast {
            filter: Box::new(artifact()),
            n: 1,
        },
        YardTypes => C::YardTypesAtLeast(1),
        Hand => C::HandAtLeast(1),
        Devotion => C::DevotionAtLeast(2, 2),
        History => C::TurnHistory(History::LifeGained, 3),
        Poison => C::OpponentCountersAtLeast(Counter::Poison, 3),
        SourceTapped => of(IrFilter::Tapped),
        SourceCounter => of(IrFilter::Counters {
            kind: gx_ir::effect::Counter::Shield,
            cmp: gx_ir::value::Cmp::Ge,
            value: gx_ir::value::Value::Fixed(1),
        }),
        SourceHit => of(IrFilter::WasDealtDamageThisTurn),
        HostMonarch => C::HostControllerIsMonarch,
        HostNotMonarch => C::HostControllerNotMonarch,
        HostType => C::HostMatches(Box::new(IrFilter::Type(CardType::Creature))),
    }
}

impl World {
    /// Makes fact `f` so (`on`) or not so for seat `s`, and moves nothing else.
    fn set(&mut self, f: Fact, s: u8, on: bool) {
        let urn = URNS + 2 * u16::from(s);
        let (field, lib) = (zone::battlefield(N), zone::library(usize::from(s)));
        let mark = |kind: u8, v: u32| {
            let k = if on { K::Designate } else { K::Undesignate };
            Event::new(k, 0).with_c(u32::from(kind) | v << 8)
        };
        match f {
            Controls | Devotion => self.go(urn + 1, if on { field } else { lib }),
            Yard | YardTypes => {
                let yard = zone::graveyard(usize::from(s));
                self.go(urn + 1, if on { yard } else { lib });
            }
            Hand => {
                let hand = zone::hand(usize::from(s));
                self.go(urn + 1, if on { hand } else { lib });
            }
            Untapped | SourceTapped => {
                let o = self.obj(if f == Untapped { urn } else { SRC });
                self.em(Event::new(if on { K::Tap } else { K::Untap }, 0).with_a(o));
            }
            Commander => {
                let o = self.obj(urn);
                self.em(mark(designation::COMMANDER, 1).with_a(o));
            }
            Life | OverStart if on => self.em(Event::gain_life(0, s, 5, 0)),
            Life | OverStart => self.em(Event::lose_life(0, s, 5, 0)),
            Turn => self.em(Event::new(K::TurnBegin, 0).with_seat(if on { s } else { 3 })),
            Blessing => self.em(mark(designation::CITYS_BLESSING, 1).with_seat(s)),
            Speed => self.em(mark(designation::SPEED, 4).with_seat(s)),
            History if on => self.em(Event::gain_life(0, s, 3, 0)),
            // The turn's tallies end with the turn, and it is still seat 3's.
            History => self.em(Event::new(K::TurnBegin, 0).with_seat(3)),
            Poison => {
                let k = if on { K::AddCounters } else { K::RemoveCounters };
                let c = u32::from(gx_state::event::counter::POISON) | 3 << 8;
                // An opponent of the asked player has them.
                self.em(Event::new(k, 0).with_seat((s + 1) % 4).with_c(c));
            }
            SourceCounter => {
                let k = if on { K::AddCounters } else { K::RemoveCounters };
                let o = self.obj(SRC);
                self.em(Event::new(k, 0).with_a(o).with_c(7 | 1 << 8));
            }
            SourceHit if on => {
                let (from, to) = (self.obj(HOST), self.obj(SRC));
                self.em(Event::new(K::DamageDealt, 0).with_a(from).with_b(to).with_c(1));
            }
            SourceHit => self.em(Event::new(K::TurnBegin, 0).with_seat(3)),
            HostMonarch => self.em(mark(designation::MONARCH, 1).with_seat(1)),
            HostNotMonarch => {
                let k = if on { K::Undesignate } else { K::Designate };
                let c = u32::from(designation::MONARCH) | 1 << 8;
                self.em(Event::new(k, 0).with_seat(1).with_c(c));
            }
            HostType => {
                let (a, h) = (self.obj(SRC), self.obj(HOST));
                self.em(if on {
                    Event::new(K::Attach, 0).with_a(a).with_b(h)
                } else {
                    Event::new(K::Unattach, 0).with_a(a)
                });
            }
        }
    }

    /// The board on which the leaf of `f` follows its fact, the fact not so.
    fn ready(&mut self, f: Fact) {
        if matches!(f, HostMonarch | HostNotMonarch) {
            self.set(HostType, 0, true);
        }
        if f == HostNotMonarch {
            self.set(f, 0, false);
        }
    }

    /// Moves `f` of seat `s` on and off and on again; the bonus is there when it is `want`.
    fn follows(&mut self, f: Fact, s: u8, want: bool, what: &str) {
        let what = format!("{what} {f:?} of seat {s}");
        assert_eq!(self.on(&what), !want, "{what}: at first");
        for on in [true, false, true, false] {
            self.set(f, s, on);
            assert_eq!(self.on(&what), on == want, "{what}: {on}");
        }
    }
}

/// Every kind of leaf alone under an "and", and under a "not".
#[test]
fn every_leaf_wakes_the_static_when_its_fact_moves() {
    for f in SEATS.into_iter().chain(SOURCES) {
        let mut w = World::new(C::All(vec![leaf(f)]));
        w.ready(f);
        w.follows(f, 0, true, "all");
        if matches!(f, HostMonarch | HostNotMonarch | HostType) {
            continue;
        }
        let mut w = World::new(C::Not(Box::new(C::All(vec![leaf(f)]))));
        w.follows(f, 0, false, "not");
    }
}

/// Every fact of a player, asked of the opponents one by one and of every player: another
/// player's fact holds it, and the controller's own holds only the second.
#[test]
fn some_player_reads_each_player_of_its_group() {
    for f in SEATS {
        // Seat 3 has the turn when no other does, and each player with poison is an opponent of
        // three. What a player did this turn is refused of some player (the last test).
        if matches!(f, Turn | Poison | History) {
            continue;
        }
        let some = |set| C::SomePlayer(set, Box::new(leaf(f)));
        let opponents = PlayerSet::Opponents(PlayerRef::You);
        let mut w = World::new(some(opponents));
        w.follows(f, 2, true, "an opponent");
        w.set(f, 0, true);
        assert!(!w.on("own"), "the controller is no opponent: {f:?}");
        let mut w = World::new(some(PlayerSet::All));
        w.follows(f, 2, true, "a player");
        w.follows(f, 0, true, "a player");
        let mut w = World::new(C::Not(Box::new(some(opponents))));
        w.follows(f, 1, false, "no opponent");
    }
}

/// CR 800.4a: a player who left the game is no opponent, and the condition moves as they leave.
/// What they did this turn would stand (CR 800.4i): that leaf is refused (the last test).
#[test]
fn a_player_who_left_is_asked_nothing() {
    for f in [Life, OverStart, Blessing, Speed, Hand, Controls] {
        let opponents = PlayerSet::Opponents(PlayerRef::You);
        let mut w = World::new(C::SomePlayer(opponents, Box::new(leaf(f))));
        w.set(f, 2, true);
        assert!(w.on("in the game"), "{f:?}");
        w.em(Event::new(K::SeatLeaves, 0).with_b(1 << 2));
        assert!(!w.on("left the game"), "{f:?}");
    }
}

/// "And" and "or" of two facts, each moved alone.
#[test]
fn and_needs_both_and_or_needs_one() {
    for (all, want) in [(true, [false, false, true]), (false, [false, true, true])] {
        let of = vec![leaf(Hand), leaf(Life)];
        let mut w = World::new(if all { C::All(of) } else { C::Any(of) });
        let mut got = [w.on("none"), false, false];
        w.set(Life, 0, true);
        got[1] = w.on("life");
        w.set(Hand, 0, true);
        got[2] = w.on("both");
        assert_eq!(got, want, "all: {all}");
    }
}

/// CR 601.2g, 611.3a: a payment asks what could change the condition, and that is whatever could change one
/// of its parts, the first or a later one, under "and" and under "or".
#[test]
fn what_changes_a_part_changes_the_whole() {
    let touch = |c| {
        let tree = compiled(c).expect("compiles");
        ce::cond_touch(&Prog { tree }, (SOURCE, 0, 0), false)
    };
    let one = |f| touch(C::All(vec![leaf(f), leaf(f)]));
    let facts = SEATS.iter().chain(&SOURCES).copied();
    for (a, b) in facts.clone().flat_map(|a| facts.clone().map(move |b| (a, b))) {
        let want = one(a).and(one(b));
        assert_eq!(touch(C::All(vec![leaf(a), leaf(b)])), want, "{a:?} and {b:?}");
        assert_eq!(touch(C::Any(vec![leaf(a), leaf(b)])), want, "{a:?} or {b:?}");
    }
    assert!(!one(Life).meets(one(Hand)) && one(Life) != one(Hand));
}

/// CR 601.2a, 611.3a: a card that goes from a hand to the stack changes nothing for a tree that looks at
/// no hand, whatever else it looks at. What happened this turn is kept for the cards of every zone.
#[test]
fn a_tree_reads_a_hand_where_one_of_its_leaves_does() {
    for f in SEATS.into_iter().chain(SOURCES) {
        for g in [Life, Yard, Hand] {
            let mut w = World::new(C::Any(vec![leaf(f), leaf(g)]));
            w.on("the first walk");
            assert_eq!(
                chars::board_reads_hand_or_stack(&w.d.view()),
                [f, g].iter().any(|x| [Hand, History, SourceHit].contains(x)),
                "{f:?} and {g:?}"
            );
        }
    }
}

/// What the walk cannot decide, and what is no player's, is refused by name.
#[test]
fn a_leaf_the_walk_does_not_decide_is_refused() {
    let no = |c| compiled(c).expect_err("refused");
    let one = |c| C::All(vec![c]);
    assert_eq!(no(one(C::SourceUntapped)), "engine:static tree leaf SourceUntapped");
    assert_eq!(no(one(C::Monarch)), "engine:static tree leaf Monarch");
    assert_eq!(no(one(C::LinkedCreatureCard(0))), "engine:static tree leaf LinkedCreatureCard");
    let some = |f| C::SomePlayer(PlayerSet::All, Box::new(leaf(f)));
    assert_eq!(no(some(SourceTapped)), "engine:static tree player SourceMatches");
    assert_eq!(no(some(History)), "engine:static tree player history");
    assert!(compiled(one(leaf(History))).is_ok(), "the controller's own turn is read");
    let not_host = C::Not(Box::new(one(leaf(HostType))));
    assert_eq!(no(not_host), "engine:static tree not a host");
    let many = vec![leaf(Life); gx_prog::cond_tree::MAX_NODES];
    assert_eq!(no(C::All(many)), "engine:static tree size");
    // Five levels are the most: the leaf is the fifth, then the sixth.
    let deep = |ands| (0..ands).fold(leaf(Life), |c, _| C::All(vec![c]));
    assert!(compiled(deep(4)).is_ok());
    assert_eq!(no(deep(5)), "engine:static tree size");
    // Two readers count these keywords from the entries by code.
    for change in [Change::GrantKeyword(Keyword::Exalted), Change::LoseKeyword(Keyword::Exalted)] {
        assert_eq!(gated(change, one(leaf(Life))).expect_err("refused"), "engine:static tree part");
    }
}
