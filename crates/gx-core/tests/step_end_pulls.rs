//! step-end-pulls: a step end with live `ce` records pulls the `chars`
//! view only when one of them reads it, the layer-2 controller of "for as
//! long as you control" (CR 611.2b, 514.2; D12; #392). Every other
//! duration reads the record and the store alone, so a stale `chars`
//! stays stale through the watch. Design: docs/hld/06-layers.md
//! "Durations".

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::end_durations;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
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

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 301;
const ROUTINE: u16 = 9;
/// A record routine with no layer part (a duration only).
const PLAIN_R: u16 = 100;
/// "Gain control of it" to the effect's controller (layer 2, 613.1b).
const SEIZE_R: u16 = 7;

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

struct Log {
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, _ev: &Event) {
        self.n += 1;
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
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
    fn new() -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(392));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log { n: 0 }),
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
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
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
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
    fn put(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let bf = zone::battlefield(n4::N);
        let ev = Event::zone_move(0, slot as u32, pack_dest(bf, Pos::Top), Cause::Create)
            .with_b(CARD as u32 | (owner as u32) << 24);
        let r = emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Record `k`: `routine` scoped to `o`, controlled by `ctl`, lasting `kind`.
    fn add(&mut self, k: u32, o: ObjRef, routine: u16, ctl: u8, kind: u8) {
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
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    fn live(&self, k: usize) -> bool {
        self.g.ce_free[k / 32] & (1 << (k % 32)) == 0
    }

    fn chars_fresh(&self) -> bool {
        fresh_by_mask(&*self.d, ViewId::Chars)
    }

    /// Pulls `chars` so that it is current.
    fn refresh(&mut self) {
        self.with(|cx| cx.pull(ViewId::Chars).unwrap());
        assert!(self.chars_fresh(), "a pull leaves chars fresh");
    }

    /// Runs the step end at `at` under the top frame.
    fn end(&mut self, at: Point) -> bool {
        self.with(|cx| {
            let f = cx.top().expect("a frame").at;
            end_durations(cx, f, at).unwrap()
        })
    }
}

/// CR 514.2, 611.2b (#392): with one live "until end of turn" record and no
/// "for as long as you control" record, a step begins without pulling
/// `chars` (the record does not end there), and the cleanup ends it.
#[test]
fn a_step_end_with_no_controlled_record_reads_no_chars() {
    let (mut w, d) = W::new();
    let a = w.put(d.seat);
    w.add(0, a, PLAIN_R, d.seat, dur::END_OF_TURN);
    w.refresh();
    w.put(d.seat);
    assert!(!w.chars_fresh(), "a new creature leaves chars stale");
    let armed = gx_alloc::check::arm();
    assert!(!w.end(Point::StepBegins(3)));
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(0), "until end of turn does not end as a step begins");
    assert!(!w.chars_fresh(), "the step end did not pull chars");
    assert!(!w.end(Point::Check));
    assert!(!w.chars_fresh(), "nor did the check");
    assert!(!w.end(Point::Cleanup));
    assert!(!w.live(0), "the cleanup ends it (514.2)");
}

/// CR 611.2b, 613.1b (D12): a live "for as long as you control" record
/// makes the step end pull `chars`, and it ends at the check once a layer-2
/// effect gives the creature to another seat, which only a current `chars`
/// shows (the store's controller is unchanged). With the pull skipped the
/// watch reads the stale controller and the record stays.
#[test]
fn a_controlled_record_pulls_chars_and_ends_when_control_changes() {
    let (mut w, d) = W::new();
    let s = d.seat;
    let other = (s + 1) % 4;
    let a = w.put(s);
    w.add(0, a, PLAIN_R, s, dur::WHILE_CONTROLLED);
    w.add(1, a, PLAIN_R, s, dur::END_OF_TURN);
    assert!(!w.end(Point::Check));
    assert!(w.live(0), "still controlled");
    assert!(w.chars_fresh(), "the record reads chars, so it was pulled");
    w.add(2, a, SEIZE_R, other, dur::INDEFINITE);
    assert!(!w.chars_fresh(), "the control effect leaves chars stale");
    assert_eq!(w.g.slots[a.slot as usize].controller(), s);
    assert!(!w.end(Point::Check));
    assert!(!w.live(0), "control changed: the record ends (611.2b)");
    assert!(w.live(1), "until end of turn stays");
    assert!(w.live(2), "the control effect stays");
}
