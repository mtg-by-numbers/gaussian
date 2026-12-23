//! A split departure ends its shields in its first batch, before the
//! recipient ceases (CR 800.4a, 615.1, 400.7; 07 "Shield lifetime", #427):
//! a departure too large for one batch ceases the leaver's battlefield
//! objects in the first batch, so a shield on one of them must end there,
//! while its owner still resolves. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;

/// An invented 2/2.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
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

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision; seat 3's deck is
    /// `big` cards.
    fn new(seed: u64, big: usize) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let large = [1u16; 330];
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &large[..big]];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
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

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }
    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }

    fn shield(&mut self, k: usize, recipient: u32, source: u32) {
        self.g.shields[k] = Shield {
            recipient,
            source,
            remaining: 3,
            ..Shield::ZERO
        };
        self.g.shields_free[k / 32] &= !(1 << (k % 32));
    }

    fn shield_free(&self, k: usize) -> bool {
        self.g.shields_free[k / 32] & 1 << (k % 32) != 0
    }

    /// The `ShieldEnd` rows logged since `from`, by shield row.
    fn ends(&self, from: usize) -> [u8; 8] {
        let mut n = [0u8; 8];
        for e in &self.log.ev[from..self.log.n.min(8192)] {
            if e.event_kind() == Some(K::ShieldEnd)
                && let Some(c) = n.get_mut(e.c() as usize)
            {
                *c += 1;
            }
        }
        n
    }

    /// Whether a `TailOwed` row with `b = 1` (a split departure's first
    /// batch) was logged since `from`.
    fn split_since(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::TailOwed) && e.b == 1)
    }
}

/// Seat 3 (deck of `big` cards) loses with shield A on its creature (source
/// seat 0's) and shield B on seat 0's creature (source seat 3's). Returns
/// the world and the log row before the loss.
fn lose_with_shields(big: usize) -> (W, usize) {
    let mut w = W::new(23, big);
    let mine = w.create(BEAR, 0, 0);
    let theirs = w.create(BEAR, 3, 0);
    w.shield(0, theirs.to_u32(), mine.to_u32()); // A: recipient the leaver's
    w.shield(1, mine.to_u32(), theirs.to_u32()); // B: source the leaver's
    let from = w.log.n;
    w.em(Event::lose_life(0, 3, 20, 0));
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3));
    (w, from)
}

/// CR 800.4a, 615.1, 400.7 (#427): seat 3's departure does not fit one
/// batch (330 library cards against 320 staged rows), so its battlefield
/// creature ceases in the first batch; the shield on it ends there too,
/// once, and the shield its creature's effect made stays.
#[test]
fn a_split_departure_ends_the_shield_on_a_leavers_creature() {
    let (w, from) = lose_with_shields(330);
    assert!(
        w.split_since(from),
        "the departure took two or more batches"
    );
    assert!(w.shield_free(0), "A: its recipient ceased with its owner");
    assert!(!w.shield_free(1), "B: a leaver's resolved effect lasts");
    assert_eq!(w.ends(from)[..2], [1, 0], "A ends once, B never");
}

/// CR 800.4a, 615.1 (#427, the one-batch comparison): the same board with
/// a small deck is one batch; A ends and B stays.
#[test]
fn a_whole_departure_ends_the_shield_on_a_leavers_creature() {
    let (w, from) = lose_with_shields(12);
    assert!(!w.split_since(from), "one batch");
    assert!(w.shield_free(0), "A: its recipient ceased with its owner");
    assert!(!w.shield_free(1), "B: a leaver's resolved effect lasts");
    assert_eq!(w.ends(from)[..2], [1, 0], "A ends once, B never");
}
