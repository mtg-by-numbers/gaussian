//! A departure's staged rows, pinned (CR 800.4a; #466): the slot walks of
//! a departure stop at the store's slot high-water mark and its control
//! ends are walked once per batch, and neither changes a row, its order or
//! a skipped slot. Three shapes: a concession, a loss the `Sba` pass finds
//! (life 0, CR 704.5a) and a split departure (more own-zone cards than one
//! batch holds). Each pins the rows (kind, a, b, c) of the departure as a
//! count and an FNV-1a digest, recorded before the change. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};

type St = n4::Store;
type Dv = n4::Derived;

/// A 2/2 creature.
const BEAR: u16 = 101;
/// An Aura: "you control enchanted creature" (layer 2, CR 303.4e).
const TETHER: u16 = 102;
/// An artifact: "{T}: (nothing) to target creature", a stack ability.
const ZAP: u16 = 103;
/// A permanent that is no creature (its damage is only marked).
const PLAIN: u16 = 7;
const STEAL: u16 = 7;
const TETHER_R: u16 = 8;
const ZAP_R: u16 = 9;
use gx_compile::layout::types::CREATURE;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const TETHER_STATIC: [Static; 1] = [Static {
    routine: TETHER_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    ret: [Instr; 2],
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            BEAR => CREATURE,
            TETHER => 1 << 5,
            ZAP => 1,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            attach: if card == TETHER { attach::AURA } else { 0 },
            enchant: if card == TETHER { CREATURE } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == TETHER { &TETHER_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let filter = match (routine, i) {
            (STEAL, 0) => Filter::SELF,
            (TETHER_R, 0) => Filter::ATTACHED,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        })
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ZAP && i == 0).then(|| self.zap())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ZAP_R).then(|| self.zap())
    }
}

impl Book {
    fn zap(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret,
                routine: ZAP_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

struct Log {
    ev: [Event; 16384],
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
}

const DECK: [u16; 12] = [PLAIN; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 16384],
                n: 0,
            }),
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let d = w.to(|_, d| d.kind == DecisionKind::Priority);
        (w, d)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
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

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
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
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    /// Steps, then answers `pick` (else entry 0) until `stop` holds.
    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let mut o = self.step();
        for _ in 0..4000 {
            let d = decision(o);
            if stop(self, &d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        self.em_p(ev, &[])
    }

    fn em_p(&mut self, ev: Event, p: &[u16]) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, p).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// A resolved "gain control of `o`" effect (record `k`) controlled by
    /// `ctl` (613.1b).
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
        self.ce(k, &r);
    }

    fn ce(&mut self, k: u32, r: &CeRecord) {
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(r, &mut p));
        self.em_p(Event::new(K::CeAdd, 0).with_c(k), &p);
    }

    /// An "until end of turn" record `k` controlled by `ctl` (514.2).
    fn until_end_of_turn(&mut self, k: u32, ctl: u8) {
        let mut r = CeRecord {
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        self.ce(k, &r);
    }

    /// Passes priority until `o`'s store controller is `ctl` (the SBA
    /// hook's `follow::sync` ran, as in play) and seat `at` holds priority.
    fn synced(&mut self, o: ObjRef, ctl: u8, at: u8) -> Decision {
        let i = o.slot as usize;
        self.to(|w, d| {
            d.kind == DecisionKind::Priority && d.seat == at && w.g.slots[i].controller() == ctl
        })
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        assert_eq!(armed.disarm(), 0);
    }

    fn log_from(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(self.log.ev.len())]
    }
}

impl W {
    /// A card of `card` put into `z` owned by `owner`; `flags` 1 makes a token.
    fn put(&mut self, card: u16, owner: u8, z: u8, flags: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let to = pack_dest(z, Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24)
            .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Seat 1's board: two of seat 2's permanents it controls by two
    /// resolved control effects, a token of its own, a spell of its own on
    /// the stack, an "until end of turn" record of its own, and `extra`
    /// more cards in its library.
    fn board(&mut self, extra: usize) {
        let a = self.bf(BEAR, 2);
        let b = self.bf(BEAR, 2);
        self.steal(0, a, 1);
        self.steal(1, b, 1);
        self.put(BEAR, 1, zone::battlefield(n4::N), 1);
        self.put(BEAR, 2, zone::battlefield(n4::N), 1);
        self.put(PLAIN, 1, zone::stack(n4::N), 0);
        self.until_end_of_turn(2, 1);
        self.until_end_of_turn(3, 3);
        for _ in 0..extra {
            self.put(PLAIN, 1, zone::library(1), 0);
        }
        self.synced(b, 1, 0);
    }

    /// The departure's rows since `from` (from the first `SeatLeaves`, the
    /// kinds a departure stages) as a count and an FNV-1a digest over
    /// (kind, a, b, c, cause).
    fn digest(&self, from: usize) -> (usize, u64) {
        let rows = self.log_from(from);
        let at = rows
            .iter()
            .position(|e| e.event_kind() == Some(K::SeatLeaves))
            .expect("a SeatLeaves row");
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut n = 0;
        for e in &rows[at..] {
            let departure = matches!(
                e.event_kind(),
                Some(
                    K::SeatLeaves
                        | K::ZoneMove
                        | K::CeEnd
                        | K::PopStack
                        | K::TriggerPut
                        | K::DelayedEnd
                        | K::ShieldEnd
                        | K::TailOwed
                        | K::GameOver
                )
            );
            if !departure {
                continue;
            }
            n += 1;
            for x in [u32::from(e.kind), e.a, e.b, e.c(), u32::from(e.cause)] {
                for byte in x.to_le_bytes() {
                    h ^= u64::from(byte);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        (n, h)
    }
}

/// CR 800.4a: seat 1 concedes holding two of seat 2's permanents.
#[test]
fn a_concessions_rows_are_pinned() {
    let (mut w, _) = W::new(71);
    w.board(0);
    let from = w.log.n;
    w.concede(1 << 1);
    let got = w.digest(from);
    assert_eq!(got, CONCEDE);
}

/// CR 704.5a, 800.4a: seat 1 at 0 life leaves through the `Sba` pass.
#[test]
fn a_losses_rows_are_pinned() {
    let (mut w, _) = W::new(72);
    w.board(0);
    let from = w.log.n;
    w.em(Event::lose_life(0, 1, 40, 0));
    let armed = gx_alloc::check::arm();
    w.to(|w, d| d.kind == DecisionKind::Priority && w.g.regions().header.seat_fields[4] != 0);
    assert_eq!(armed.disarm(), 0);
    let got = w.digest(from);
    assert_eq!(got, LOSS);
}

/// CR 800.4a (13 "Split departure"): seat 1 concedes with 330 more library
/// cards, more than one batch holds.
#[test]
fn a_split_departures_rows_are_pinned() {
    let (mut w, _) = W::new(73);
    w.board(330);
    let from = w.log.n;
    w.concede(1 << 1);
    let rows = w.log_from(from);
    let owed = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::TailOwed))
        .count();
    assert_eq!(owed, 2, "set and cleared");
    let got = w.digest(from);
    assert_eq!(got, SPLIT);
}

// Recorded before #466's change, on the tree with UB-427b and I423b
// (7c23bffc, f7a8716f) over origin/main 0f4cff5d.
const CONCEDE: (usize, u64) = (19, 14_272_096_002_444_458_563);
const LOSS: (usize, u64) = (17, 11_639_080_508_948_744_179);
const SPLIT: (usize, u64) = (349, 3_567_693_402_689_622_455);
