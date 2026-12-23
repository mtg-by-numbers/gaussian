//! `GET` of `prop::LIFE` (`#6`) for departed and live seats (CR 119.1, 800.4i):
//! a departed seat retains and reports its last-known life total before
//! leaving — positive after concession, or negative after losing via life loss
//! — while a live seat reports its current life total. Runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::n4;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

struct EmptyBook;

impl Program for EmptyBook {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct Log;

impl FullLog for Log {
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

struct NoChance;

impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        for s in 0..4 {
            g.seats[s].life = 40;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
        }
    }

    fn leave(&mut self, seat: u8) {
        let ev = Event::new(EventKind::SeatLeaves, 0).with_b(1u32 << seat);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log, &ev, &[]).expect("seat leaves");
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<[u32; 8], ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let ctx = Context::seats(0, 0);
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&EmptyBook, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut self.g,
            &mut self.d,
            &mut Log,
            &mut NoChance,
            &routine,
            1000,
        );
        let out = ex.regs.r;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| out)
    }
}

/// CR 800.4i: `GET` of `LIFE` on a seat that conceded at 33 life returns 33,
/// and passing it to `GAIN_LIFE` gains 33 life.
#[test]
fn conceded_seat_reports_last_known_positive_life() {
    let mut w = World::new();
    w.g.seats[1].life = 33;
    w.leave(1);
    assert_eq!(w.g.seats[1].life, 33, "store retains departed life");
    let text = format!(
        "GET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nRET",
        prop::LIFE
    );
    let r = w.run(&text, &[1]).unwrap();
    assert_eq!(r[1], 33, "GET LIFE returns last-known life 33");
    assert_eq!(w.g.seats[0].life, 73, "controller gains 33 life (40 -> 73)");
}

/// CR 800.4i, 107.1b: `GET` of `LIFE` on a seat that lost at -3 life preserves
/// the signed two's-complement value for comparisons (`LT`/`LE`), while
/// `GAIN_LIFE` clamps negative amounts to 0.
#[test]
fn departed_seat_with_negative_life_preserves_signed_value() {
    let mut w = World::new();
    w.g.seats[1].life = -3;
    w.leave(1);
    assert_eq!(w.g.seats[1].life, -3, "store retains negative life");
    let text = format!(
        "GET r1, r0, #{}\nLT r2, r1, #0\nLE r3, r1, r4\nGAIN_LIFE ctx.controller, r1\nRET",
        prop::LIFE
    );
    let r = w.run(&text, &[1, 0, 0, 0, (-3i32) as u32]).unwrap();
    assert_eq!(r[1] as i32, -3, "GET LIFE preserves -3");
    assert_eq!(r[2], 1, "-3 < 0");
    assert_eq!(r[3], 1, "-3 <= -3");
    assert_eq!(w.g.seats[0].life, 40, "negative gain clamps to 0");
}

/// CR 119.1: a live seat reports its current life total.
#[test]
fn live_seat_reports_current_life() {
    let mut w = World::new();
    let text = format!(
        "GET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nRET",
        prop::LIFE
    );
    let r = w.run(&text, &[2]).unwrap();
    assert_eq!(r[1], 40, "live seat 2 has 40 life");
    assert_eq!(w.g.seats[0].life, 80, "controller gains 40 life (40 -> 80)");
}
