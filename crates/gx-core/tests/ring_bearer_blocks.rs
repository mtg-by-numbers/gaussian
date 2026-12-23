//! Ring-bearer blockability and per-pair cost tests (CR 701.54a, 701.54c, 509.1b).
//!
//! `blockable` must not scan `ce` and invoke `Program::part` for every
//! `(attacker, blocker)` pair where `blocker.power > attacker.power`.
//! Instead, `blockers()` collects the Ring-bearer set once per pass and returns
//! an empty set in O(1) when no Ring emblem exists in the command zone.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::cell::Cell;

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::combat::operand;
use gx_core::control::combat::require::RING_BEARER;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

const LEGENDARY_SUPERTYPE: u8 = 1 << 1;

type St = n4::Store;
type Dv = n4::Derived;

const SCOUT: u16 = 101;
const BRUTE: u16 = 102;
const MARKER: u16 = 103;

const NON_RING_ROUTINE: u16 = 900;
const RING_ROUTINE: u16 = 901;
const NON_RING_LINK: u16 = 1;

struct CountingProg {
    part_calls: Cell<u32>,
}

impl CountingProg {
    fn new() -> Self {
        Self {
            part_calls: Cell::new(0),
        }
    }

    fn reset(&self) {
        self.part_calls.set(0);
    }

    fn calls(&self) -> u32 {
        self.part_calls.get()
    }
}

impl Program for CountingProg {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            SCOUT => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
            }
            BRUTE => {
                f.types = CREATURE;
                (f.power, f.toughness) = (3, 3);
            }
            MARKER => {}
            _ => return Face::default(),
        }
        f
    }

    fn has_rules(&self) -> bool {
        true
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.part_calls.set(self.part_calls.get() + 1);
        match (routine, part) {
            (NON_RING_ROUTINE, 0) => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            (RING_ROUTINE, 0) => Some(Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddTypes,
                arg: u64::from(LEGENDARY_SUPERTYPE) << 16,
                p: RING_BEARER,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            (RING_ROUTINE, 1) => Some(Part {
                ext: 0,
                layer: layer::RULES,
                op: Op::Rule,
                arg: 0,
                p: RING_BEARER,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            _ => None,
        }
    }
}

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

struct W<'p> {
    prog: &'p CountingProg,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl<'p> W<'p> {
    fn new(prog: &'p CountingProg, seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            prog,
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
        let mut env = Env::new(&mut src, w.prog, &mut *w.x);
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
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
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

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut Self, &Decision) -> bool,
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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create_in(&mut self, card: u16, owner: u8, dest_zone: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(dest_zone, Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        self.create_in(card, owner, zone::battlefield(n4::N))
    }

    fn add_link(&mut self, owner: ObjRef, link: u16, value: u16) {
        let ev = Event::new(K::LinkSet, 0)
            .with_a(owner.to_u32())
            .with_b(u32::from(link) | (u32::from(value) << 16));
        self.em(ev);
    }

    fn set_ring_level(&mut self, seat: u8, level: u32) {
        let ev = Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(gx_state::facts::id::RING_LEVEL) | level << 8);
        self.em(ev);
    }

    fn add_effect(&mut self, scope: ObjRef, routine: u16, part: u8, ctl: u8, dur_kind: u8) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free effect record");
        let mut r = CeRecord {
            src: scope.to_u32(),
            scope: scope.to_u32(),
            routine,
            part,
            dur_kind,
            until: scope.to_u32(),
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let res = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &payload,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        res.unwrap();
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 32];
        let n = usize::from(d.count);
        assert!(n <= buf.len());
        let armed = gx_alloc::check::arm();
        for (i, dst) in buf[..n].iter_mut().enumerate() {
            *dst = self.code(d, i as u16);
        }
        assert_eq!(armed.disarm(), 0, "legal::nth allocated");
        buf[..n].to_vec()
    }

    fn fill(&mut self, d: &Decision) -> u32 {
        let armed = gx_alloc::check::arm();
        let n = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, self.prog, &mut *self.x);
            let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut *self.log,
                &mut env,
            );
            let f = cx.frame(d.frame).unwrap();
            legal::fill(&mut cx, f, d.kind)
        };
        assert_eq!(armed.disarm(), 0, "legal::fill allocated");
        n
    }

    fn attack_all(&mut self, attackers: &[ObjRef], def: u8) -> Decision {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &att in attackers {
            let want = code(class::ATTACK, operand(att.slot, u32::from(def)));
            let idx = self
                .codes(&d)
                .iter()
                .position(|&c| c == want)
                .expect("expected attack option") as u16;
            let Outcome::Decision(next_d) = self.apply(&d, idx) else {
                panic!("expected next DeclareAttackers decision");
            };
            d = next_d;
        }
        let o = if d.kind == DecisionKind::DeclareAttackers {
            let done_code = code(class::DONE, 0);
            let idx = self
                .codes(&d)
                .iter()
                .position(|&c| c == done_code)
                .expect("expected DONE") as u16;
            self.apply(&d, idx)
        } else {
            Outcome::Decision(d)
        };
        match self.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) {
            Outcome::Decision(d) => d,
            o => panic!("expected DeclareBlockers, got {o:?}"),
        }
    }
}

/// CR 701.54c per-pair cost: with `has_rules()` true, two live non-Ring
/// `CeRecord`s, no Ring emblem, three 2/2 attackers and three 3/3 blockers,
/// enumerating `DeclareBlockers` must call `Program::part()` 0 times.
#[test]
fn block_enumeration_skips_part_when_no_ring_emblem_exists() {
    let prog = CountingProg::new();
    let mut w = W::new(&prog, 1);
    let act_seat = w.active();
    let def_seat = (act_seat + 1) % 4;

    let a0 = w.create(SCOUT, act_seat);
    let a1 = w.create(SCOUT, act_seat);
    let a2 = w.create(SCOUT, act_seat);
    let b0 = w.create(BRUTE, def_seat);
    let b1 = w.create(BRUTE, def_seat);
    let b2 = w.create(BRUTE, def_seat);

    // Two live non-Ring CeRecords scoped to attacking creatures, no Ring emblem.
    w.add_effect(a0, NON_RING_ROUTINE, 0, act_seat, dur::END_OF_TURN);
    w.add_effect(a1, NON_RING_ROUTINE, 0, act_seat, dur::END_OF_TURN);

    let d = w.attack_all(&[a0, a1, a2], def_seat);
    assert_eq!(d.seat, def_seat);

    prog.reset();
    let got = w.codes(&d);
    let calls = prog.calls();
    assert_eq!(
        calls, 0,
        "DeclareBlockers enumeration must call part() 0 times without a Ring emblem, called {calls}"
    );

    // All 9 pairs + DONE are legal when no Ring-bearer exists.
    assert_eq!(got.len(), 10);
    for blk in [b0, b1, b2] {
        for row in 0..3u32 {
            assert!(
                got.contains(&code(class::BLOCK, operand(blk.slot, row))),
                "expected blocker {:?} to block row {row}",
                blk
            );
        }
    }
    assert!(got.contains(&code(class::DONE, 0)));

    // Also stays at 0 when a non-Ring LinkSet record exists (no Ring emblem).
    w.add_link(a0, NON_RING_LINK, 1);
    prog.reset();
    let fill_n = w.fill(&d);
    assert_eq!(fill_n, 10);
    assert_eq!(
        prog.calls(),
        0,
        "non-Ring LinkSet must not trigger ce scan in blockers()"
    );
}

/// Control (CR 701.54a, 701.54c): with a live Ring emblem in the command zone
/// and one Ring-bearer among three attackers, no greater-power creature can
/// block the Ring-bearer, an equal-power creature can, every bigger blocker
/// can still block the non-bearers, and a single `legal::fill` scans `ce` once
/// rather than per `(attacker, blocker)` pair.
#[test]
fn ring_bearer_cannot_be_blocked_by_greater_power_and_scans_ce_once() {
    let prog = CountingProg::new();
    let mut w = W::new(&prog, 2);
    let act_seat = w.active();
    let def_seat = (act_seat + 1) % 4;

    let bearer = w.create(SCOUT, act_seat);
    let plain1 = w.create(SCOUT, act_seat);
    let plain2 = w.create(SCOUT, act_seat);
    let b0 = w.create(BRUTE, def_seat);
    let b1 = w.create(BRUTE, def_seat);
    let b2 = w.create(BRUTE, def_seat);
    let equal_b = w.create(SCOUT, def_seat);

    // Ring level fact on the active seat + two-part Ring-bearer effect on `bearer`,
    // plus two non-Ring CeRecords on the non-bearer attackers.
    w.set_ring_level(act_seat, 1);
    w.add_effect(bearer, RING_ROUTINE, 0, act_seat, dur::WHILE_CONTROLLED);
    w.add_effect(bearer, RING_ROUTINE, 1, act_seat, dur::WHILE_CONTROLLED);
    w.add_effect(plain1, NON_RING_ROUTINE, 0, act_seat, dur::END_OF_TURN);
    w.add_effect(plain2, NON_RING_ROUTINE, 0, act_seat, dur::END_OF_TURN);

    let d = w.attack_all(&[bearer, plain1, plain2], def_seat);
    assert_eq!(d.seat, def_seat);

    // Single pass: `blockers()` scans live `ce` once (at most 4 records), never per pair.
    prog.reset();
    let fill_n = w.fill(&d);
    let fill_calls = prog.calls();
    assert!(
        fill_calls <= 4,
        "ring_bearers() must scan live ce at most once per blockers() pass, got {fill_calls}"
    );

    let got = w.codes(&d);
    assert_eq!(got.len(), fill_n as usize);

    // Greater-power blockers (3/3) cannot block the 2/2 Ring-bearer (row 0),
    // but can block the non-bearers (rows 1 and 2).
    for blk in [b0, b1, b2] {
        assert!(
            !got.contains(&code(class::BLOCK, operand(blk.slot, 0))),
            "bigger blocker {:?} must not block Ring-bearer (CR 701.54c)",
            blk
        );
        assert!(
            got.contains(&code(class::BLOCK, operand(blk.slot, 1))),
            "bigger blocker {:?} must be able to block non-bearer 1",
            blk
        );
        assert!(
            got.contains(&code(class::BLOCK, operand(blk.slot, 2))),
            "bigger blocker {:?} must be able to block non-bearer 2",
            blk
        );
    }
    // Equal-power blocker (2/2) can block the 2/2 Ring-bearer and both non-bearers.
    for row in 0..3u32 {
        assert!(
            got.contains(&code(class::BLOCK, operand(equal_b.slot, row))),
            "equal-power blocker must be able to block row {row} (CR 701.54c)"
        );
    }
    assert!(got.contains(&code(class::DONE, 0)));
}
