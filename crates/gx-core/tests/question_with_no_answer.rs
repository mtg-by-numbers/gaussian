//! A question of an announcement with no answer is never asked, whatever led to it
//! (`gx_core::control::no_answer`; CR 601.2, 602.2, 734.1).
//!
//! The engine looks ahead before it asks, so no listed play should lead to such a
//! question. Here the second target stops matching anything between the two target questions,
//! behind the engine's back. It stands for every way in that nobody thought of. The
//! copy that keeps its target (CR 707.10c) is reached by two wrong engines of the scenarios.
//! Invented cards only; every run armed, with zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicBool, Ordering};
use gx_compile::filter::{Site, Subtypes, compile_with, fills};
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::exec::zone_code;
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::Event;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Obj, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// An instant with [`pair`]'s targets, an artifact with an ability of [`pair`]'s targets, a
/// creature.
const SPELL: u16 = 1;
/// "Choose one", each of the two modes with a target of its own.
const MODAL: u16 = 2;
const IDOL: u16 = 8;
const BEAR: u16 = 9;
/// The routine of a card's spell or ability is this plus the card.
const ROUTINE: u16 = 100;
const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;
const FIRST: u32 = 300;
const SECOND: u32 = 301;

/// "Target X and another target X", X the types in `ty`.
fn pair(ty: u16) -> &'static [Target] {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0))));
    let filter = compile_with(&other, Site::Other, &Subtypes::default(), fills::TARGET)
        .expect("another target compiles");
    let second = Target {
        filter,
        ..Target::plain(IN_PLAY, ty, false)
    };
    let first = Target::plain(IN_PLAY, ty, false);
    Box::leak(Box::new([first, second]))
}

const CREATURES: [Target; 2] = [Target::plain(IN_PLAY, CREATURE, false); 2];
/// The same modes with targets nothing on the board can be.
const NOTHINGS: [Target; 2] = [Target::plain(IN_PLAY, ENCHANTMENT, false); 2];

struct Book {
    ops: [Op; 4],
    pair: &'static [Target],
    /// The same with a second target of a type nothing on the board has, while `gone`.
    half: &'static [Target],
    gone: &'static AtomicBool,
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        assemble("RET", &mut ops).unwrap();
        Self {
            ops,
            pair: pair(CREATURE),
            half: Box::leak(Box::new([pair(CREATURE)[0], pair(ENCHANTMENT)[1]])),
            gone: Box::leak(Box::new(AtomicBool::new(false))),
        }
    }
    fn effect(&self, card: u16) -> Option<Spell<'_>> {
        let gone = self.gone.load(Ordering::Relaxed);
        let targets = match (card, gone) {
            (MODAL, false) => &CREATURES[..],
            (MODAL, true) => &NOTHINGS[..],
            (SPELL | IDOL, false) => self.pair,
            (SPELL | IDOL, true) => self.half,
            _ => return None,
        };
        Some(Spell {
            targets,
            modes: if card == MODAL { 2 } else { 0 },
            ops: &self.ops[..1],
            timing: Timing::Instant,
            regs: 2,
            routine: ROUTINE + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            BEAR => CREATURE,
            IDOL => ARTIFACT,
            _ => 0,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.effect(card).filter(|_| card < IDOL)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(ROUTINE)?, 0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let effect = self.effect(card).filter(|_| card == IDOL && i == 0)?;
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: Default::default(),
            effect,
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(ROUTINE)?, 0, 0)
    }
}

/// A log that keeps nothing. What is taken back makes the program whole again, so the next
/// list offers the play as if nothing had been learned.
struct Whole(&'static AtomicBool);
impl FullLog for Whole {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        self.0.store(false, Ordering::Relaxed);
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(card: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let deck = [card; 20];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = Whole(self.book.gone);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }
    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut Whole(self.book.gone),
                &mut env,
            )
            .unwrap(),
        )
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut Whole(self.book.gone),
                &mut env,
                d.tag,
                i,
            )
            .unwrap(),
        )
    }
    fn put(&mut self, slot: u32, card: u16) -> Obj {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(0);
        o
    }
    /// Passes until `seat` has a play listed.
    fn play_of(&mut self, seat: u8, mut d: Decision) -> Decision {
        for _ in 0..200 {
            if d.kind == DecisionKind::Priority && d.seat == seat && d.count > 1 {
                return d;
            }
            d = self.apply(&d, 0);
        }
        panic!("no play for seat {seat}");
    }
    fn stack(&self) -> u16 {
        self.g.zones[zone::stack(4) as usize].len
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn is_target(d: &Decision, count: u16) {
    assert_eq!(
        (d.kind, d.topic, d.count),
        (DecisionKind::Choose, Topic::Target, count)
    );
}

/// The play seat 0 has with `card` is taken back when nothing is left for its second
/// target: the same seat has priority and nothing is on the stack (CR 734.1).
fn taken_back(w: &mut World) {
    let armed = gx_alloc::check::arm();
    w.put(FIRST, BEAR);
    w.put(SECOND, BEAR);
    let d = w.step();
    let d = w.play_of(0, d);
    let t = w.apply(&d, 1);
    is_target(&t, 2);
    w.book.gone.store(true, Ordering::Relaxed);
    let after = w.apply(&t, 0);
    assert_eq!((after.kind, after.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.stack(), 0, "nothing is left on the stack");
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2, 734.1.
#[test]
fn a_cast_with_no_second_target_is_taken_back() {
    taken_back(&mut World::new(SPELL));
}

/// CR 602.2, 734.1.
#[test]
fn an_activation_with_no_second_target_is_taken_back() {
    let mut w = World::new(0);
    w.put(302, IDOL);
    taken_back(&mut w);
}

/// CR 601.2b, 700.2a, 734.1: a spell whose modes have all lost their targets as the cast
/// begins has no mode to choose.
#[test]
fn a_cast_with_no_mode_to_choose_is_taken_back() {
    let mut w = World::new(MODAL);
    let armed = gx_alloc::check::arm();
    w.put(FIRST, BEAR);
    let d = w.step();
    let d = w.play_of(0, d);
    w.book.gone.store(true, Ordering::Relaxed);
    let after = w.apply(&d, 1);
    assert_eq!((after.kind, after.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.stack(), 0, "nothing is left on the stack");
    assert_eq!(armed.disarm(), 0);
}

/// The engine keeps no memory of a play it took back: it lists the play again while its
/// lookahead calls it legal, so a player who always takes the same answers gets the same
/// questions each time (CR 734.1), and nothing piles up. The watch over whole games reports
/// such a repeat (`gx_policy::watch`); only a driver's cap ends it.
fn again_and_again(w: &mut World) {
    w.put(FIRST, BEAR);
    w.put(SECOND, BEAR);
    let d = w.step();
    let mut d = w.play_of(0, d);
    let (count, frame) = (d.count, d.frame);
    let armed = gx_alloc::check::arm();
    for n in 0..200 {
        let t = w.apply(&d, 1);
        is_target(&t, 2);
        w.book.gone.store(true, Ordering::Relaxed);
        d = w.apply(&t, 0);
        assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0), "time {n}");
        assert_eq!((d.count, d.frame), (count, frame), "time {n}");
        assert_eq!(w.stack(), 0);
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_cast_taken_back_two_hundred_times_leaves_the_same_question() {
    again_and_again(&mut World::new(SPELL));
}

#[test]
fn an_activation_taken_back_two_hundred_times_leaves_the_same_question() {
    let mut w = World::new(0);
    w.put(302, IDOL);
    again_and_again(&mut w);
}
