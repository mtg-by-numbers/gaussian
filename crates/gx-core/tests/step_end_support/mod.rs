//! Shared harness for `step_end_pulls` and `step_end_counts`: a four-seat
//! game at its first priority decision, creatures, `ce` records and the
//! step end run under the top frame (06 "Durations"; #392).

#![allow(dead_code)]

use std::sync::LazyLock;

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::end_durations;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::Point;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{ViewId, fresh_by_mask};

pub type St = n4::Store;
pub type Dv = n4::Derived;

const CARD: u16 = 301;
const ROUTINE: u16 = 9;
/// A record routine with no layer part (a duration only).
pub const PLAIN_R: u16 = 100;
/// "Gain control of it" to the effect's controller (layer 2, 613.1b).
pub const SEIZE_R: u16 = 7;

struct Book;

fn spell() -> Spell<'static> {
    let mut cost = [0u8; 8];
    cost[GENERIC] = 2;
    Spell {
        cost,
        timing: Timing::Instant,
        regs: 1,
        routine: ROUTINE,
        ..Spell::EMPTY
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == SEIZE_R && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

pub struct Log {
    n: usize,
    /// `ClearDamage` rows appended.
    pub clears: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        self.n += 1;
        if ev.kind == K::ClearDamage as u8 {
            self.clears += 1;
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

pub struct W {
    pub g: Box<St>,
    pub d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    pub fn new() -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(392));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log { n: 0, clears: 0 }),
            next: 500,
        };
        let deck = [CARD; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let mut o = w.step();
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return (w, d);
            }
            o = w.apply(&d, 0);
        }
        panic!("no priority decision");
    }

    pub fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// A creature owned and controlled by `owner` on the battlefield.
    pub fn put(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let bf = zone::battlefield(n4::N);
        let ev = Event::zone_move(0, slot as u32, pack_dest(bf, Pos::Top), Cause::Create)
            .with_b(CARD as u32 | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Moves `o` to its owner's graveyard: a new object (CR 400.7).
    pub fn destroy(&mut self, o: ObjRef) {
        let gy = pack_dest(zone::graveyard(0), Pos::Top);
        let ev = Event::zone_move(0, o.to_u32(), gy, Cause::Destroy);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
    }

    /// Record `k`: `routine` scoped to `o`, controlled by `ctl`, lasting `kind`.
    pub fn add(&mut self, k: u32, o: ObjRef, routine: u16, ctl: u8, kind: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine,
            dur_kind: kind,
            until: o.to_u32(),
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    pub fn live(&self, k: usize) -> bool {
        self.g.ce_free[k / 32] & (1 << (k % 32)) == 0
    }

    pub fn chars_fresh(&self) -> bool {
        fresh_by_mask(&*self.d, ViewId::Chars)
    }

    /// Pulls `chars` so that it is current.
    pub fn refresh(&mut self) {
        self.with(|cx| cx.pull(ViewId::Chars).unwrap());
        assert!(self.chars_fresh(), "a pull leaves chars fresh");
    }

    /// Runs the step end at `at` under the top frame.
    /// `ClearDamage` rows logged so far.
    pub fn clears(&self) -> usize {
        self.log.clears
    }

    /// Answers `d` and every later decision with its first entry until the
    /// turn number passes `turn` (the cleanup of that turn has run).
    pub fn past_turn(&mut self, d: Decision, turn: u32) -> Decision {
        let mut o = self.apply(&d, 0);
        for _ in 0..2000 {
            let d = decision(o);
            if self.g.turn_plan.turn_no > turn {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("the turn did not end");
    }

    /// Marks `n` damage on `o` through `emit` (CR 120.3).
    pub fn hurt(&mut self, o: ObjRef, n: u32) {
        let ev = Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
    }

    pub fn end(&mut self, at: Point) -> bool {
        self.with(|cx| {
            let f = cx.top().expect("a frame").at;
            end_durations(cx, f, at).unwrap()
        })
    }
}
