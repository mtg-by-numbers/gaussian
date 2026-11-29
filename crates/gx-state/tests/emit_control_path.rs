//! The control-only emit path (03 "Control-only emit", D4, D7; P5 (a)):
//! for each of the six control kinds, accepted and refused, with no mark,
//! under an `Undo` mark and under `Full`, `emit_control` leaves the store,
//! `derived` (dirty bits and generations) and the log byte-equal to `emit`.
//! Other kinds pass through to `emit` unchanged.

gx_alloc::install!();

use gx_state::event::emit::{CONTROL_KINDS, NO_BODY, frame_bytes, frame_set, set_decision};
use gx_state::event::{Event, EventKind as K, emit, emit_control, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// A log that keeps the last 64 rows and their count.
#[derive(Clone, PartialEq, Debug)]
struct Rows {
    n: usize,
    last: [[u8; 16]; 64],
}

impl FullLog for Rows {
    fn append(&mut self, ev: &Event) {
        self.last[self.n % 64] = ev.to_bytes();
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    for i in 0..4u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b((100 + i) | (i << 24));
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    for (size, kind) in [(80, 1), (16, 2), (16, 3), (24, 4)] {
        let ev = Event::new(K::FramePush, 1)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0));
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    (g, d)
}

/// The control events, refused ones included (past `used`, a bad seat).
fn events() -> [Event; 13] {
    let (a, b) = set_decision(1, 2, 3, 0, 112, 5);
    [
        Event::new(K::FrameSet, 2)
            .with_b(7)
            .with_c(frame_set(120, 2)),
        Event::new(K::FrameSet, 2)
            .with_b(9)
            .with_a(3)
            .with_c(frame_set(128, 8)),
        Event::new(K::FrameSet, 2).with_c(frame_set(4000, 4)),
        Event::new(K::SetDecision, 2).with_a(a).with_b(b),
        Event::new(K::SetDecision, 2).with_a(9).with_b(b),
        Event::new(K::ChoiceMade, 2)
            .with_a(1)
            .with_b(0x0102_0304)
            .with_c(116),
        Event::new(K::ChoiceMade, 2).with_c(3000),
        Event::new(K::PriorityTo, 2).with_seat(3),
        Event::new(K::PriorityTo, 2).with_seat(9),
        Event::new(K::FramePush, 2)
            .with_a(0)
            .with_c(frame_bytes(5, 16, 1)),
        Event::new(K::FramePop, 2),
        Event::new(K::FramePop, 2),
        Event::new(K::Tap, 2).with_a(
            ObjRef {
                slot: 1,
                incarnation: 1,
            }
            .to_u32(),
        ),
    ]
}

fn run<J: Journal>(mark: bool, control: bool) -> (Box<St>, Box<Dv>, Rows, [bool; 13]) {
    let (mut g, mut d) = game();
    let mut log = Rows {
        n: 0,
        last: [[0; 16]; 64],
    };
    let payload = [0x1111u16, 0x2222, 0x3333, 0x4444];
    let h = mark.then(|| open_mark::<J, Rows, St>(&mut g, &log).unwrap());
    let mut ok = [false; 13];
    let armed = gx_alloc::check::arm();
    for (i, ev) in events().iter().enumerate() {
        let r = if control {
            emit_control::<J, Rows, St>(&mut g, &mut d, &mut log, ev, &payload)
        } else {
            emit::<J, Rows, St>(&mut g, &mut d, &mut log, ev, &payload)
        };
        ok[i] = r.is_ok();
    }
    assert_eq!(armed.disarm(), 0, "no allocation");
    if let Some(h) = h {
        let mut keeps = [Event::ZERO; 2];
        rollback::<J, Rows, St>(&mut g, &mut d, &mut log, h, &mut keeps, &[]).unwrap();
    }
    (g, d, log, ok)
}

fn same<J: Journal>(mark: bool) {
    let (g0, d0, l0, ok0) = run::<J>(mark, false);
    let (g1, d1, l1, ok1) = run::<J>(mark, true);
    assert_eq!(ok0, ok1, "the same events are refused");
    assert!(ok0.iter().filter(|&&x| x).count() >= 8, "most events apply");
    assert!(*g0 == *g1, "store bytes equal (mark {mark})");
    assert!(d0.dirty == d1.dirty, "dirty bits equal (mark {mark})");
    assert!(
        d0.generations == d1.generations,
        "generations equal (mark {mark})"
    );
    assert_eq!(l0, l1, "log rows equal (mark {mark})");
}

#[test]
fn emit_control_equals_emit() {
    assert_eq!(CONTROL_KINDS.count_ones(), 6);
    same::<NoJournal>(false);
    same::<Undo>(false);
    same::<Undo>(true);
    same::<Full>(false);
    same::<Full>(true);
}
