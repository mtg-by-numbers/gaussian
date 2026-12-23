//! The untap step reads control from layer 2 (CR 502.3, 613.1b; D12; REVIEW
//! F7): the active seat untaps the permanents it controls, simultaneously,
//! and "controls" is the layer-2 controller from `chars`, not the store's.
//! A permanent whose control effect gives it to the active seat untaps
//! although its store controller is another seat; one whose store controller
//! is the active seat but that a control effect has given away stays
//! tapped. Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::combat::require::{EXERT_LINK, OBJ_EXERT, OBJ_SKIP_UNTAP, OBJ_SKIP_YOUR_UNTAP, SKIP_UNTAP_BIT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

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
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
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
        let o = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        self.g.slots[o.slot as usize].set_controller(ctl);
        let tap = Event::tap(0, o.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &tap, &[]).unwrap();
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &p).unwrap();
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }

    fn bear(&mut self, ctl: u8, tapped: bool) -> ObjRef {
        let o = self.tapped_bear(ctl);
        if !tapped {
            let ev = Event::untap(0, o.to_u32());
            emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        }
        o
    }

    fn hand_card(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::hand(usize::from(owner)), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(BEAR) | u32::from(owner) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn tap(&mut self, o: ObjRef) {
        let ev = Event::tap(0, o.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn run(&mut self, text: &str, regs: &[u32]) {
        let mut ops = [ProgOp::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let mut src = StoreRng;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&PROG, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.run::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut src,
            &routine,
            100,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "exec allocated");
    }

    fn lock_skip_untap(&mut self, o: ObjRef) {
        self.run(
            &format!("DESIGNATE r0, #{OBJ_SKIP_UNTAP}, #0\nRET"),
            &[o.to_u32()],
        );
    }

    /// The object in `slot` now.
    fn now(&mut self, slot: u16) -> ObjRef {
        let incarnation = self.g.regions().slots[usize::from(slot)].incarnation;
        ObjRef { slot, incarnation }
    }

    fn lock_your_untap(&mut self, o: ObjRef, seat: u8) {
        self.run(
            &format!("DESIGNATE r0, #{OBJ_SKIP_YOUR_UNTAP}, #{seat}\nRET"),
            &[o.to_u32()],
        );
    }

    fn exert(&mut self, o: ObjRef, seat: u8) {
        self.run(
            &format!("DESIGNATE r0, #{OBJ_EXERT}, #{seat}\nRET"),
            &[o.to_u32()],
        );
    }

    fn exert_mask(&mut self, o: ObjRef) -> Option<u16> {
        let r = self.g.regions();
        gx_core::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .find(|rec| rec.owner == o.to_u32() && rec.link == EXERT_LINK)
            .map(|rec| rec.value)
    }

    fn first_priority(&mut self) -> Decision {
        let mut d = decision(self.step());
        for _ in 0..2000 {
            if d.kind == DecisionKind::Priority {
                return d;
            }
            d = decision(self.apply(&d));
        }
        panic!("no initial priority");
    }

    fn next_turn_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        let from = self.log.rows.len();
        let armed = gx_alloc::check::arm();
        for _ in 0..20_000 {
            let began = self.log.rows[from..]
                .iter()
                .any(|r| r.0 == K::TurnBegin as u8);
            let active = gx_core::control::step::active(&mut *self.g);
            if d.kind == DecisionKind::Priority && d.seat == seat && active == seat && began {
                assert_eq!(armed.disarm(), 0, "untap allocated");
                return d;
            }
            d = decision(self.apply(&d));
        }
        panic!("no next turn for seat {seat}");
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

/// CR 502.3, 611.2a: `OBJ_SKIP_UNTAP` follows layer-2 control changes in both
/// turn orders: passing the original controller's untap step leaves the lock
/// intact, the new controller's next untap step keeps the creature tapped and
/// consumes the lock, and the following untap step untaps it.
#[test]
fn skip_untap_follows_layer_two_controller_change() {
    let mut w = W::new();
    let d = w.first_priority();
    let (a, b, c) = (d.seat, (d.seat + 1) % 4, (d.seat + 2) % 4);
    let _ = a;

    let x = w.tapped_bear(b);
    w.lock_skip_untap(x);
    w.steal(0, x, c);
    let y = w.tapped_bear(c);
    w.lock_skip_untap(y);
    w.steal(1, y, b);
    let plain_b = w.tapped_bear(b);
    let plain_c = w.tapped_bear(c);

    let d = w.next_turn_priority(d, b);
    assert!(!w.tapped(plain_b), "unlocked permanent under B untaps");
    assert!(w.tapped(y), "new controller B skips untapping y");
    assert_eq!(w.exert_mask(y), None, "y's lock consumed on B's untap step");
    assert!(w.tapped(x), "x is controlled by C, stays tapped on B's turn");
    assert_eq!(
        w.exert_mask(x),
        Some(SKIP_UNTAP_BIT),
        "x's lock is not consumed on original controller B's untap step"
    );

    let d = w.next_turn_priority(d, c);
    assert!(!w.tapped(plain_c), "unlocked permanent under C untaps");
    assert!(w.tapped(x), "new controller C skips untapping x");
    assert_eq!(w.exert_mask(x), None, "x's lock consumed on C's untap step");

    let d = w.next_turn_priority(d, b);
    assert!(!w.tapped(y), "y untaps on B's following untap step");
    let _ = w.next_turn_priority(d, c);
    assert!(!w.tapped(x), "x untaps on C's following untap step");
}

/// CR 502.3, 611.2a, 701.43a: a per-seat exert mark clears on the exerting
/// seat's untap step and does not stop a new controller from untapping, while
/// `SKIP_UNTAP_BIT` on the same permanent survives until its current
/// controller's next untap step.
#[test]
fn exert_and_skip_untap_clear_independently_across_controller_change() {
    let mut w = W::new();
    let d = w.first_priority();
    let (b, c) = ((d.seat + 1) % 4, (d.seat + 2) % 4);

    let both = w.tapped_bear(b);
    w.exert(both, b);
    w.lock_skip_untap(both);
    w.steal(0, both, c);

    let exert_only = w.tapped_bear(b);
    w.exert(exert_only, b);
    w.steal(1, exert_only, c);

    assert_eq!(w.exert_mask(both), Some((1u16 << b) | SKIP_UNTAP_BIT));
    assert_eq!(w.exert_mask(exert_only), Some(1u16 << b));

    let d = w.next_turn_priority(d, b);
    assert_eq!(w.exert_mask(both), Some(SKIP_UNTAP_BIT));
    assert_eq!(w.exert_mask(exert_only), None);

    let d = w.next_turn_priority(d, c);
    assert!(!w.tapped(exert_only), "701.43a: exert does not bind C");
    assert!(w.tapped(both), "502.3: SKIP_UNTAP_BIT holds for C");
    assert_eq!(w.exert_mask(both), None);

    let _ = w.next_turn_priority(d, c);
    assert!(!w.tapped(both), "untaps on C's following untap step");
}

/// CR 502.3, 608.2b, 702.26b: `OBJ_SKIP_UNTAP` is idempotent, ignores
/// non-battlefield / phased-out / stale objects, and clears even if the locked
/// permanent is untapped during its controller's next untap step.
#[test]
fn skip_untap_edges_and_untapped_consumption() {
    let mut w = W::new();
    let d = w.first_priority();
    let b = (d.seat + 1) % 4;

    let live = w.bear(b, false);
    let hand = w.hand_card(b);
    let out = w.tapped_bear(b);
    w.run("PHASE_OUT r0\nRET", &[out.to_u32()]);

    w.lock_skip_untap(live);
    assert_eq!(w.exert_mask(live), Some(SKIP_UNTAP_BIT));

    let before = w.log.rows.iter().filter(|r| r.0 == K::LinkSet as u8).count();
    w.lock_skip_untap(live);
    let stale = ObjRef {
        slot: live.slot,
        incarnation: live.incarnation.wrapping_add(1),
    };
    for o in [hand, out, stale] {
        w.lock_skip_untap(o);
    }
    let after = w.log.rows.iter().filter(|r| r.0 == K::LinkSet as u8).count();
    assert_eq!(after, before, "duplicate and invalid targets emit no LinkSet");

    let d = w.next_turn_priority(d, b);
    assert_eq!(w.exert_mask(live), None);
    w.tap(live);
    let _ = w.next_turn_priority(d, b);
    assert!(!w.tapped(live), "consumed lock does not carry to a later untap");
}

/// CR 109.5, 502.3, 701.43a: one permanent exerted by B and locked by C for
/// "your next untap step": each bit holds in its own player's step only, and
/// using one up leaves the other. The lock is no exert: no `Act` row.
#[test]
fn two_players_locks_hold_and_clear_each_in_its_own_step() {
    let mut w = W::new();
    let d = w.first_priority();
    let (b, c) = ((d.seat + 1) % 4, (d.seat + 2) % 4);
    let acts = |w: &W| w.log.rows.iter().filter(|r| r.0 == K::Act as u8).count();

    let x = w.tapped_bear(b);
    w.exert(x, b);
    let before = acts(&w);
    w.lock_your_untap(x, c);
    assert_eq!(acts(&w), before, "a lock is not an exert");
    assert_eq!(w.exert_mask(x), Some(1 << b | 1 << c));
    // The other way round: locked by B, exerted by C, who takes it.
    let y = w.tapped_bear(b);
    w.lock_your_untap(y, b);
    w.exert(y, c);
    w.steal(0, y, c);

    let d = w.next_turn_priority(d, b);
    assert!(w.tapped(x), "B's exert holds in B's step");
    assert_eq!(w.exert_mask(x), Some(1 << c), "C's lock is left");
    assert_eq!(w.exert_mask(y), Some(1 << c), "B's lock is used up");

    let d = w.next_turn_priority(d, c);
    assert_eq!(w.exert_mask(x), None, "C's lock is used up under B's control");
    assert!(w.tapped(y), "C's exert holds in C's step");
    assert_eq!(w.exert_mask(y), None);

    let d = w.next_turn_priority(d, b);
    assert!(!w.tapped(x));
    let _ = w.next_turn_priority(d, c);
    assert!(!w.tapped(y));
}

/// "Your next untap step" (CR 109.5, 502.3) of a permanent that is not there:
/// one that left is a new object with no lock (400.7), and one phased out in
/// that step under another player's control comes back without it (702.26f).
/// One phased out under the locked player's control phases in first (502.1),
/// so the lock still holds it. A phased-out one cannot be locked (702.26b).
#[test]
fn a_your_untap_lock_ends_with_its_object_or_its_step() {
    let mut w = W::new();
    let d = w.first_priority();
    let (b, c) = ((d.seat + 1) % 4, (d.seat + 2) % 4);

    let gone = w.tapped_bear(b);
    w.lock_your_untap(gone, b);
    // It goes to B's hand and comes back, tapped: a new object.
    w.run("MOVE r0, #1, #0\nRET", &[gone.to_u32()]);
    let held = w.now(gone.slot);
    w.run("MOVE r0, #2, #0\nRET", &[held.to_u32()]);
    let back = w.now(gone.slot);
    assert_ne!(back.incarnation, gone.incarnation);
    w.tap(back);
    let away = w.tapped_bear(c);
    w.lock_your_untap(away, b);
    w.run("PHASE_OUT r0\nRET", &[away.to_u32()]);
    let own = w.tapped_bear(b);
    w.lock_your_untap(own, b);
    w.run("PHASE_OUT r0\nRET", &[own.to_u32()]);
    let out = w.tapped_bear(b);
    w.run("PHASE_OUT r0\nRET", &[out.to_u32()]);
    w.lock_your_untap(out, b);
    assert_eq!(w.exert_mask(out), None, "702.26b");

    let d = w.next_turn_priority(d, b);
    assert_eq!(w.exert_mask(gone), None, "400.7");
    assert!(!w.tapped(back), "400.7: a new object has no lock");
    assert_eq!(w.exert_mask(away), None, "702.26f: B's step is over");
    assert!(w.tapped(own), "502.1, 502.3: phased in, then not untapped");
    assert_eq!(w.exert_mask(own), None);
    assert!(!w.tapped(out));

    let _ = w.next_turn_priority(d, c);
    assert!(!w.tapped(away), "phased in with no lock");
}
