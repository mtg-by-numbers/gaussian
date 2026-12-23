//! `Choose` frame object operands use `OBJECT_BASE + slot` (`16 + slot`),
//! matching targets and activation costs (owner decision 11-30, #642 option A,
//! #771). Bare slots below `OBJECT_BASE` are rejected with `OutOfRange`.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::choose;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: NoLog,
}

impl World {
    /// Four-seat game driven to seat 0's first priority decision.
    fn started(seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: NoLog,
        };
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
            .unwrap();
        });
        let mut o = w.step_once();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return (w, d);
            }
            o = w.apply_idx(&d, 0);
        }
        panic!("seat 0 never received priority");
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step_once(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
    }

    fn apply_idx(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn move_slot(&mut self, slot: u16, dest_zone: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let inc = cx.g.regions().slots[usize::from(slot)].incarnation;
            let o = ObjRef {
                slot,
                incarnation: inc,
            };
            let to = pack_dest(dest_zone, Pos::Bottom);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])
                .unwrap();
        });
    }

    fn listed(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            (0..u32::from(d.count))
                .filter_map(|i| gx_core::legal::nth(cx, f, d.kind, i))
                .collect()
        })
    }

    fn pose_choose(&mut self, prio: &Decision, kind: u8, min: u8, max: u8) -> Decision {
        self.with(|cx| {
            let step_at = cx.frame(prio.frame).unwrap().below;
            cx.answer(prio.frame, 0).unwrap();
            choose::push(
                cx,
                &choose::Spec {
                    kind,
                    seat: 0,
                    min,
                    max,
                    apnap: false,
                    dest: step_at,
                    reg: 0,
                },
            )
            .unwrap();
        });
        let Outcome::Decision(d) = self.step_once() else {
            panic!("expected choose decision");
        };
        assert_eq!(d.kind, DecisionKind::Choose);
        d
    }
}

/// Hand choice with candidates in slots 3 and 5: lists `CHOOSE | 19` and
/// `CHOOSE | 21` (and `DONE` once `min` picks are made); bare `CHOOSE | 3`
/// is `Err(StepError::OutOfRange)`; `CHOOSE | 19` picks slot 3.
#[test]
fn hand_choice_lists_object_base_and_rejects_bare_slot() {
    let (mut w, prio) = World::started(11);
    let current_hand: Vec<u16> = w.g.zone_slots(zone::hand(0)).to_vec();
    for slot in current_hand {
        w.move_slot(slot, zone::library(0));
    }
    w.move_slot(3, zone::hand(0));
    w.move_slot(5, zone::hand(0));

    let armed = gx_alloc::check::arm();
    let d1 = w.pose_choose(&prio, choose::kind::HAND, 1, 2);
    let mut buf = [0u32; 4];
    let n = {
        let mut s = gx_core::legal::Sink::all(&mut buf);
        w.with(|cx| {
            let f = cx.frame(d1.frame).unwrap();
            gx_core::legal::enumerate(cx, f, d1.kind, &mut s);
        });
        s.count() as usize
    };
    let rejected = w.with(|cx| {
        let f = cx.frame(d1.frame).unwrap();
        choose::resume(cx, f, d1, code(class::CHOOSE, 3))
    });
    let picked = w.with(|cx| {
        let f = cx.frame(d1.frame).unwrap();
        choose::resume(cx, f, d1, code(class::CHOOSE, OBJECT_BASE + 3))
    });
    let Outcome::Decision(d2) = w.step_once() else {
        panic!("expected second pick decision");
    };
    let mut buf2 = [0u32; 4];
    let n2 = {
        let mut s = gx_core::legal::Sink::all(&mut buf2);
        w.with(|cx| {
            let f = cx.frame(d2.frame).unwrap();
            gx_core::legal::enumerate(cx, f, d2.kind, &mut s);
        });
        s.count() as usize
    };
    let done_idx = buf2[..n2]
        .iter()
        .position(|&c| c == code(class::DONE, 0))
        .expect("DONE offered after min pick") as u16;
    let after = w.apply_idx(&d2, done_idx);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        &buf[..n],
        &[
            code(class::CHOOSE, OBJECT_BASE + 3),
            code(class::CHOOSE, OBJECT_BASE + 5),
        ],
        "hand choice must list slot + OBJECT_BASE (19, 21)"
    );
    assert_eq!(
        rejected,
        Err(StepError::OutOfRange),
        "bare slot 3 must be rejected as OutOfRange"
    );
    assert_eq!(picked, Ok(()));
    assert_eq!(
        &buf2[..n2],
        &[code(class::CHOOSE, OBJECT_BASE + 5), code(class::DONE, 0)],
        "after picking slot 3, only slot 5 (21) and DONE remain"
    );
    assert!(matches!(
        after,
        Outcome::Decision(d) if d.kind == DecisionKind::Priority
    ));
    assert_eq!(w.g.zone_slots(zone::graveyard(0)), &[3]);
    assert_eq!(w.g.zone_slots(zone::hand(0)), &[5]);
}

/// Permanent choice with candidates in slots 3 and 5: lists `CHOOSE | 19` and
/// `CHOOSE | 21` (and `DONE` once `min` picks are made); bare `CHOOSE | 3`
/// is `Err(StepError::OutOfRange)`; `CHOOSE | 19` picks slot 3.
#[test]
fn permanent_choice_lists_object_base_and_rejects_bare_slot() {
    let (mut w, prio) = World::started(13);
    w.move_slot(3, zone::battlefield(4));
    w.move_slot(5, zone::battlefield(4));
    w.g.slots[3].set_controller(0);
    w.g.slots[5].set_controller(0);

    let d1 = w.pose_choose(&prio, choose::kind::PERMANENT, 1, 2);
    let listed1 = w.listed(&d1);
    assert_eq!(
        listed1,
        vec![
            code(class::CHOOSE, OBJECT_BASE + 3),
            code(class::CHOOSE, OBJECT_BASE + 5),
        ],
        "permanent choice must list slot + OBJECT_BASE (19, 21)"
    );

    let armed = gx_alloc::check::arm();
    let rejected = w.with(|cx| {
        let f = cx.frame(d1.frame).unwrap();
        choose::resume(cx, f, d1, code(class::CHOOSE, 3))
    });
    let picked = w.with(|cx| {
        let f = cx.frame(d1.frame).unwrap();
        choose::resume(cx, f, d1, code(class::CHOOSE, OBJECT_BASE + 3))
    });
    let Outcome::Decision(d2) = w.step_once() else {
        panic!("expected second pick decision");
    };
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        rejected,
        Err(StepError::OutOfRange),
        "bare slot 3 must be rejected as OutOfRange"
    );
    assert_eq!(picked, Ok(()));
    let listed2 = w.listed(&d2);
    assert_eq!(
        listed2,
        vec![code(class::CHOOSE, OBJECT_BASE + 5), code(class::DONE, 0)],
        "after picking slot 3, only slot 5 (21) and DONE remain"
    );
    let done_idx = listed2
        .iter()
        .position(|&c| c == code(class::DONE, 0))
        .unwrap() as u16;
    let after = w.apply_idx(&d2, done_idx);
    assert!(matches!(
        after,
        Outcome::Decision(d) if d.kind == DecisionKind::Priority
    ));
    assert_eq!(w.g.zone_slots(zone::graveyard(0)), &[3]);
    assert_eq!(w.g.zone_slots(zone::battlefield(4)), &[5]);
}
