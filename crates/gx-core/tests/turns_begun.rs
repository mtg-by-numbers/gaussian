//! The turns-begun seat fact (CR 500.1; D-ARCH1 row 4) and the cast
//! restriction that reads it (CR 601.3): each of a seat's own turn begins adds
//! one to `seat_facts[seat].turns_taken`; a `TurnBegin` a replacement drops
//! (CR 614.10) is no beginning, so it counts nothing; and a rollback across a
//! turn begin restores the count it had before.
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts").

gx_alloc::install!();

use gx_compile::layout::types::ENCHANTMENT;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::casting::Casting;
use gx_prog::spell::Spell;
use gx_state::event::{Event, EventKind as K, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::repl_index;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// A stand-in permanent whose controller's opponents' `TurnBegin` is dropped
/// (CR 614.10, 500.7).
const G_HALT: u16 = 2;
/// A stand-in instant whose face has a turn bound: cast only from its caster's
/// fourth turn on (CR 601.3, 117.1a).
const G_FUTURE: u16 = 3;

const DECK: [u16; 20] = [G_FUTURE; 20];

/// The one casting record of `G_FUTURE`.
const FUTURE: [Casting; 1] = [Casting {
    min_turns: 4,
    ..Casting::NONE
}];

const G_HALT_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::TurnBegin,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::CANT,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::DROP, 0),
    affected: repl_index::filter::OPPONENT,
    source: repl_index::filter::ANY,
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            G_HALT => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            G_FUTURE => Face {
                types: gx_compile::layout::types::SORCERY,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == G_FUTURE).then_some(Spell::EMPTY)
    }

    fn has_casting(&self) -> bool {
        true
    }

    fn casting(&self, card: u16, _face: u8) -> &[Casting] {
        if card == G_FUTURE { &FUTURE } else { &[] }
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _face: u8) -> &[repl_index::ReplDef] {
        if card == G_HALT { &G_HALT_DEFS } else { &[] }
    }
}

/// A `Full` log that keeps every row (allocated before any arming).
struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            ev: Box::new([Event::ZERO; 8192]),
            n: 0,
        }
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.n < self.ev.len() {
            self.ev[self.n] = *ev;
            self.n += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log::new(),
            book: Book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(500));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
            .unwrap()
    }

    /// Answers every decision with entry 0 until `stop` holds at one, which is
    /// returned unanswered.
    fn drive(&mut self, stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let d = decision(self.step());
        self.resume(d, stop)
    }

    /// [`Self::drive`] from a decision a previous stop left unanswered: it is
    /// applied (entry 0) before the loop, so the store never skips it.
    fn resume(
        &mut self,
        mut d: Decision,
        mut stop: impl FnMut(&St, &Decision) -> bool,
    ) -> Decision {
        for _ in 0..20_000 {
            if stop(&self.g, &d) {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("the stop never held");
    }

    /// The seat facts record's `turns_taken` (layouts/01-seat-facts.toml).
    fn count(&self, seat: u8) -> u16 {
        self.g.seat_facts[usize::from(seat)].turns_taken
    }

    /// Puts `card` onto the battlefield controlled by `seat`.
    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let bf = zone::battlefield(4);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 500.1: the first turn begin writes the starting seat's count as 1 and
/// leaves every other seat at 0.
#[test]
fn the_first_turn_begin_counts_one_turn() {
    let mut w = World::new();
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.turn_no == 1);
    let s0 = w.g.turn_plan.active;
    assert_eq!(w.count(s0), 1, "seat {s0} after its first turn begins");
    for s in 0..4u8 {
        if s != s0 {
            assert_eq!(w.count(s), 0, "seat {s} has not begun a turn");
        }
    }
}

/// CR 500.1: each seat's own turn begins counts for that seat only.
#[test]
fn each_seats_own_turn_begins_counts_one() {
    let mut w = World::new();
    let mut d = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.turn_no == 1);
    let s0 = w.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    d = w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s1 && g.turn_plan.turn_no == 2
    });
    assert_eq!(w.count(s0), 1, "seat {s0} after its first turn");
    assert_eq!(w.count(s1), 1, "seat {s1} after its first turn");
    w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s0 && g.turn_plan.turn_no == 5
    });
    assert_eq!(w.count(s0), 2, "seat {s0} after its second turn");
    assert_eq!(w.count(s1), 1, "seat {s1} after one turn");
}

/// CR 614.10: a `TurnBegin` a replacement drops is no beginning, so its seat's
/// count does not move; the turn that does begin counts once.
#[test]
fn a_dropped_turn_begin_counts_nothing() {
    let mut w = World::new();
    let mut d = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.turn_no == 1);
    let s0 = w.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    let last = (s0 + 3) % 4;
    // Reach the end of the first round, then make s1 control the permanent:
    // its opponents include s0, whose next turn is the one dropped.
    d = w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == last && g.turn_plan.turn_no == 4
    });
    w.put(G_HALT, s1);
    let before: Vec<u16> = (0..4u8).map(|s| w.count(s)).collect();
    assert_eq!(before, vec![1, 1, 1, 1], "one turn each in the first round");
    // The dropped s0 turn does not move the turn number, so s1's second turn is
    // still turn 5.
    w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s1 && g.turn_plan.turn_no == 5
    });
    assert_eq!(w.count(s0), 1, "a dropped TurnBegin is no turn begun");
    assert_eq!(w.count(s1), 2, "the turn that did begin counts once");
    let after: u16 = (0..4u8).map(|s| w.count(s)).sum();
    assert_eq!(
        after,
        before.iter().sum::<u16>() + 1,
        "the dropped turn counted nothing; only the one that began counted"
    );
}

/// D6: a rollback across a turn begin restores the count it had before.
#[test]
fn a_rollback_across_a_turn_begin_restores_the_count() {
    let mut w = World::new();
    let mut d = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.turn_no == 1);
    let s0 = w.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    d = w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s1 && g.turn_plan.turn_no == 2
    });
    assert_eq!(w.count(s0), 1);
    let mark = open_mark::<J, dyn FullLog, St>(&mut *w.g, &w.log).unwrap();
    w.resume(d, |g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s0 && g.turn_plan.turn_no == 5
    });
    assert_eq!(w.count(s0), 2, "the turn begin counted");
    rollback::<J, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, mark, &mut [], &[]).unwrap();
    assert_eq!(w.count(s0), 1, "the rollback restored the prior count");
}

/// CR 601.3, 117.1a: a face with a turn bound is not castable until its
/// caster's own turns begun reach the bound.
#[test]
fn a_turn_bound_refuses_the_cast_until_the_count_reaches_it() {
    let mut w = World::new();
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.turn_no == 1);
    let seat = w.g.turn_plan.active;
    let slot = zone::segment(
        &w.g.order,
        &w.g.zones,
        &n4::ZONE_HEADER_IDX,
        zone::hand(usize::from(seat)),
    )[0];
    let castable =
        |w: &mut World| w.with(|cx| gx_core::control::cast::castable(cx, seat, slot).unwrap());
    w.g.seat_facts[usize::from(seat)].turns_taken = 3;
    assert!(!castable(&mut w), "turns_taken 3 is below its fourth turn");
    w.g.seat_facts[usize::from(seat)].turns_taken = 4;
    assert!(castable(&mut w), "from its fourth turn on it is castable");
}
