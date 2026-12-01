//! The untap step reads control from layer 2 (CR 502.3, 613.1b; D12; REVIEW
//! F7): the active seat untaps the permanents it controls, simultaneously,
//! and "controls" is the layer-2 controller from `chars`, not the store's.
//! A permanent whose control effect gives it to the active seat untaps
//! although its store controller is another seat; one whose store controller
//! is the active seat but that a control effect has given away stays
//! tapped. Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != BEAR {
            return Face::default();
        }
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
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
}

static PROG: Cards = Cards;

struct Log {
    rows: Vec<(u8, u32, u8)>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        // Reserved up front, so armed runs never grow it.
        if self.rows.len() < self.rows.capacity() {
            self.rows.push((ev.kind, ev.a, ev.batch as u8));
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u32,
}

const DECK: [u16; 30] = [1; 30];

impl W {
    fn new() -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                rows: Vec::with_capacity(8192),
            },
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            0,
        )
        .unwrap()
    }

    /// A tapped bear on the battlefield, owned and (in the store) controlled
    /// by `ctl`.
    fn tapped_bear(&mut self, ctl: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(BEAR) | u32::from(ctl) << 24);
        let o = emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        self.g.slots[o.slot as usize].set_controller(ctl);
        let tap = Event::tap(0, o.to_u32());
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &tap, &[]).unwrap();
        o
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &p).unwrap();
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 502.3, 613.1b: seat B's untap step, with a tapped bear B's control
/// effect gave it (its store controller is seat C) and a tapped bear B owns
/// that a control effect of seat C took. The first untaps, the second stays
/// tapped, and a tapped bear of seat C's own stays tapped through B's step.
#[test]
fn the_untap_step_reads_the_layer_two_controller() {
    let mut w = W::new();
    let mut d = decision(w.step());
    for _ in 0..2000 {
        if d.kind == DecisionKind::Priority {
            break;
        }
        d = decision(w.apply(&d));
    }
    // Seat A has the first turn; seat B's is next, then seat C's.
    let a = d.seat;
    let b = (a + 1) % 4;
    let c = (a + 2) % 4;
    let gained = w.tapped_bear(c);
    w.steal(0, gained, b);
    let given = w.tapped_bear(b);
    w.steal(1, given, c);
    let plain = w.tapped_bear(c);
    let from = w.log.rows.len();
    let armed = gx_alloc::check::arm();
    // Pass until seat B's turn (the second) reaches its first priority.
    let mut turns = 0;
    for _ in 0..10_000 {
        if d.kind == DecisionKind::Priority {
            let began = w.log.rows[from..]
                .iter()
                .filter(|r| r.0 == K::TurnBegin as u8)
                .count();
            if began > turns {
                turns = began;
            }
            if turns == 1 {
                break;
            }
        }
        d = decision(w.apply(&d));
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(d.seat, b, "seat B's turn");
    let untapped: Vec<u32> = w.log.rows[from..]
        .iter()
        .filter(|r| r.0 == K::Untap as u8)
        .map(|r| r.1)
        .collect();
    assert_eq!(
        untapped,
        vec![gained.to_u32()],
        "only the bear B controls in layer 2 untaps"
    );
    assert!(!w.tapped(gained), "502.3: controlled through layer 2");
    assert!(w.tapped(given), "502.3: B's by the store, C's by layer 2");
    assert!(w.tapped(plain), "502.3: not B's, not untapped");
}
