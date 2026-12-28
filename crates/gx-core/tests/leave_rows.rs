//! Departure rows guard (#466; docs/hld/13-multiplayer.md "Leave", CR 800.4a):
//! the exact rows of three four-seat departures (kind, cause, operands and
//! batch of every row from the concession on) are pinned, so the staging
//! of a departure (one walk over the owned objects, one pass over the `ce`
//! records) changes no row: (a) no stolen permanent; (b) a stolen permanent
//! whose control effect ends with the leaver and a permanent the leaver
//! controls that stays exiled (800.4a's "then"); (c) a leaver with more
//! own-zone cards than one batch holds (split, `TailOwed` set then cleared).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

/// Invented cards: a 2/2; routine [`STEAL`] gives control to its controller.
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
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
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
}

static PROG: Cards = Cards;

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
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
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
        let decks: [&[u16]; 4] = [&DECK; 4];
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
        let mut o = w.step();
        for _ in 0..200 {
            match o {
                Outcome::Decision(d) if d.kind != DecisionKind::Priority => o = w.apply(&d, 0),
                _ => break,
            }
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &gx_core::control::Decision, i: u16) -> Outcome {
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

    /// Seats `mask` concede (CR 104.3a) through `control::game::leave`.
    fn leave(&mut self, mask: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, mask).unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts a bear into zone `z` owned by `owner`, its store controller `ctl`.
    fn create_in(&mut self, z: u8, owner: u8, ctl: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(BEAR as u32 | (owner as u32) << 24)
            .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(ctl);
        r
    }

    fn create(&mut self, owner: u8, ctl: u8) -> ObjRef {
        self.create_in(zone::battlefield(n4::N), owner, ctl, 0)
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    /// The layer-2 controller of `o` (D12).
    fn controller(&mut self, o: ObjRef) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        gx_view::chars::get(&self.d.view(), o.slot as usize)
            .unwrap()
            .controller()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }

    /// FNV-1a over every row from `from` on, with the row count and the
    /// number of distinct batches.
    fn digest(&self, from: usize) -> (usize, usize, u64) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut batches: Vec<u16> = Vec::new();
        for e in &self.log.ev[from..self.log.n] {
            for v in [
                u64::from(e.kind),
                u64::from(e.cause),
                u64::from(e.batch),
                u64::from(e.a),
                u64::from(e.b),
                u64::from(e.c[0]),
                u64::from(e.c[1]),
                u64::from(e.c[2]),
            ] {
                h = (h ^ v).wrapping_mul(0x0100_0000_01b3);
            }
            if !batches.contains(&e.batch) {
                batches.push(e.batch);
            }
        }
        (self.log.n - from, batches.len(), h)
    }

    fn concede(&mut self, s: u8) -> (usize, usize, u64) {
        let from = self.log.n;
        let armed = gx_alloc::check::arm();
        assert!(self.leave(1 << s));
        assert_eq!(armed.disarm(), 0);
        assert_eq!(self.left(), 1 << s);
        self.digest(from)
    }

    /// Settles the store controller with layer 2 (the SBA hook's sync).
    fn settle(&mut self, o: ObjRef, ctl: u8) {
        let mut out = self.step();
        for _ in 0..8 {
            if self.g.slots[o.slot as usize].controller() == ctl {
                break;
            }
            let Outcome::Decision(d) = out else { break };
            out = self.apply(&d, 0);
        }
        assert_eq!(self.g.slots[o.slot as usize].controller(), ctl, "synced");
    }
}

/// (a) Seat 1 concedes owning a creature and its 12 cards, no stolen permanent.
#[test]
fn departure_rows_without_a_stolen_permanent() {
    let mut w = W::new(11);
    w.create(1, 1);
    w.create(1, 1);
    w.create(2, 2);
    let got = w.concede(1);
    assert_eq!(got, EXPECT_A, "rows (count, batches, digest)");
}

/// (b) Seat 1 controls seat 2's creature through a control effect that ends
/// with it (it returns, 800.4a), and seat 3's creature that it is lent.
#[test]
fn departure_rows_with_a_returning_and_a_lent_permanent() {
    let mut w = W::new(11);
    w.create(1, 1);
    let stolen = w.create(2, 2);
    w.steal(0, stolen, 1);
    let lent = w.create(3, 1);
    assert_eq!(w.controller(stolen), 1, "613.1b");
    w.settle(stolen, 1);
    let got = w.concede(1);
    assert_eq!(w.zone(stolen), zone::battlefield(n4::N));
    assert_eq!(w.zone(lent), zone::exile(n4::N));
    assert_eq!(got, EXPECT_B, "rows (count, batches, digest)");
}

/// (c) More own-zone cards than one batch holds: a split departure.
#[test]
fn departure_rows_of_a_split_departure() {
    let mut w = W::new(13);
    w.next = 100;
    for _ in 0..370 {
        w.create_in(zone::library(1), 1, 1, 0);
    }
    w.create(1, 1);
    let stolen = w.create(2, 2);
    w.steal(0, stolen, 1);
    w.create(3, 1);
    let got = w.concede(1);
    let owed = w.g.regions().header.seat_fields[7] & (1 << 3);
    assert_eq!(owed, 0, "TailOwed cleared by the last batch");
    assert_eq!(got, EXPECT_C, "rows (count, batches, digest)");
}

/// CR 708.9 (#7906): the move that ends a card its owner had face down names the card, on the
/// battlefield and on the stack; so does a foretold card's (CR 702.143f). A face-up creature's, a token's and
/// a hidden card's do not, and another player's
/// face-down card, which the leaver controls, is exiled and known to all.
#[test]
fn a_departure_names_what_its_owner_had_face_down() {
    let mut w = W::new(11);
    let down = w.create(1, 1);
    let spell = w.create_in(zone::stack(n4::N), 1, 1, 0);
    let up = w.create(1, 1);
    let hand = w.create_in(zone::hand(1), 1, 1, 0);
    let exile = zone::exile(n4::N);
    let [foretold, kept] = [0; 2].map(|_| w.create_in(exile, 1, 1, 0));
    let mark = u32::from(gx_core::marks::link::FORETOLD) | 1 << 16;
    w.em(Event::new(K::LinkSet, 0).with_a(foretold.to_u32()).with_b(mark));
    let token = w.create_in(zone::battlefield(n4::N), 1, 1, 1);
    let lent = w.create(3, 1);
    for o in [down, spell, lent, foretold, kept, token] {
        w.em(Event::new(K::TurnFaceDown, 0).with_a(o.to_u32()));
    }
    let from = w.log.n;
    w.concede(1);
    let b = |o: ObjRef| {
        let gone = |e: &&Event| e.event_kind() == Some(K::ZoneMove) && e.a == o.to_u32();
        w.log.ev[from..w.log.n].iter().find(gone).expect("a move").b
    };
    assert_eq!((b(down), b(spell)), (u32::from(BEAR), u32::from(BEAR)));
    assert_eq!((b(foretold), b(kept)), (u32::from(BEAR), 0), "CR 702.143f, 406.3");
    assert_eq!((b(up), b(hand), b(token)), (0, 0, 0), "a token has no card to show");
    let s = &w.g.slots[usize::from(lent.slot)];
    assert_eq!((s.zone, s.known), (zone::exile(n4::N), 0b1111));
}

const EXPECT_A: (usize, usize, u64) = (20, 3, 15_082_699_979_223_790_034);
const EXPECT_B: (usize, usize, u64) = (23, 4, 10_065_039_943_200_301_401);
const EXPECT_C: (usize, usize, u64) = (393, 4, 6_392_476_996_050_327_409);
