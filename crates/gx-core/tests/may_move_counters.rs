//! `CHOOSE_MAY` gating for impossible `MOVE_COUNTERS` (CR 122.5, 608.2d, 702.58a).

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::assemble;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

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

struct NoChance;
impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Ok(())
    }
}

struct Mini {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Mini {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        }
    }

    fn emit_ev(&mut self, ev: &Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut NoLog, ev, &[]).unwrap()
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(7 | u32::from(owner) << 24);
        self.emit_ev(&ev)
    }

    fn add_plus_one(&mut self, o: ObjRef, n: u32) {
        self.emit_ev(
            &Event::new(K::AddCounters, 0)
                .with_a(o.to_u32())
                .with_c(1 | (n << 8)),
        );
    }

    fn leave(&mut self, o: ObjRef, owner: usize) {
        self.emit_ev(&Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::hand(owner), Pos::Top),
            Cause::Effect,
        ));
    }

    fn phase_out(&mut self, o: ObjRef) {
        self.emit_ev(&Event::new(K::PhaseOut, 0).with_a(o.to_u32()));
    }

    fn run_may_move(&mut self, from: ObjRef, to: ObjRef) -> Result<u32, ExecError> {
        let text = "CHOOSE_MAY r2, ctx.controller\nJUMP_IF_NOT r2, #3\n\
                    MOVE_COUNTERS r0, r1, #257\nRET";
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap();
        let mut staged = [Event::ZERO; 16];
        let mut payload = [0u16; 32];
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[0] = from.to_u32();
        ex.regs.r[1] = to.to_u32();
        let res = ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut NoChance,
            &routine,
            16,
        );
        let out = ex.regs.r[2];
        assert_eq!(armed.disarm(), 0, "exec allocated");
        res.map(|_| out)
    }
}

#[test]
fn choose_may_skips_only_when_guarded_move_counters_is_impossible() {
    // Both live on battlefield and donor has a +1/+1 counter: poses FLOW choice.
    let mut m = Mini::new();
    let (a, b) = (m.bf(0), m.bf(0));
    m.add_plus_one(a, 1);
    assert!(matches!(
        m.run_may_move(a, b),
        Err(ExecError::Choose { reg: 2, .. })
    ));

    // Same object: impossible, skips without posing.
    assert_eq!(m.run_may_move(a, a), Ok(0));

    // Donor has no counters: impossible, skips without posing.
    let c = m.bf(0);
    assert_eq!(m.run_may_move(c, b), Ok(0));

    // Receiver phased out: impossible, skips without posing.
    m.phase_out(b);
    assert_eq!(m.run_may_move(a, b), Ok(0));

    // Receiver left the battlefield: impossible, skips without posing.
    let d = m.bf(0);
    m.leave(d, 0);
    assert_eq!(m.run_may_move(a, d), Ok(0));

    // Donor left the battlefield: impossible, skips without posing.
    let e = m.bf(0);
    m.leave(a, 0);
    assert_eq!(m.run_may_move(a, e), Ok(0));
}
