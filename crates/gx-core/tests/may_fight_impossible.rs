//! `CHOOSE_MAY` gating for an impossible guarded fight (CR 608.2d, 701.14b, 701.14c,
//! 701.14d, 115.1d): no question is posed when a fight cannot happen.

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::assemble;
use gx_state::event::{Event, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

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

const BEAR_CARD: u32 = 7;
const TRINKET_CARD: u32 = 8;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, p) = match u32::from(card) {
            TRINKET_CARD => (gx_compile::layout::types::ARTIFACT, 0),
            _ => (gx_compile::layout::types::CREATURE, 2),
        };
        Face {
            types,
            power: p,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<gx_view::ce::part::Part> {
        None
    }
}

const FIGHT: &str = "SET_OP s4, s4, #0\nSET_ADD s4, r0, #0\nSET_OP s5, s5, #0\n\
                     SET_ADD s5, r1, #0\nFIGHT_EACH s4, s5\n";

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

    fn bf_card(&mut self, card: u32) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card);
        self.emit_ev(&ev)
    }

    fn bf(&mut self) -> ObjRef {
        self.bf_card(BEAR_CARD)
    }

    fn leave(&mut self, o: ObjRef) {
        self.emit_ev(&Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::hand(0), Pos::Top),
            Cause::Effect,
        ));
    }

    /// Runs `CHOOSE_MAY` guarding `body` (`end` is the jump target). `dead`
    /// marks registers with no value (a target never chosen). Returns the
    /// answer register and whether damage was staged.
    fn run(&mut self, body: &str, end: u32, regs: [u32; 2], dead: u8) -> Result<(u32, u32), ExecError> {
        let text = format!(
            "CHOOSE_MAY r2, ctx.controller\nJUMP_IF_NOT r2, #{end}\n{body}RET"
        );
        let mut ops = [Op::ZERO; 16];
        let n = assemble(&text, &mut ops).unwrap();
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
                derive: PullCx::new(&Book, &mut *self.x),
            },
        );
        ex.regs.r[0] = regs[0];
        ex.regs.r[1] = regs[1];
        ex.regs.dead = dead;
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
        res.map(|_| (out, 0))
    }

    fn fight(&mut self, a: ObjRef, b: ObjRef, dead: u8) -> Result<(u32, u32), ExecError> {
        self.run(FIGHT, 7, [a.to_u32(), b.to_u32()], dead)
    }
}

fn asks(r: Result<(u32, u32), ExecError>) -> bool {
    matches!(r, Err(ExecError::Choose { reg: 2, .. }))
}

#[test]
fn no_target_chosen_poses_no_question() {
    let mut m = Mini::new();
    let a = m.bf();
    let b = m.bf();
    // "Up to one" target left unchosen: its register is dead.
    assert_eq!(m.fight(a, b, 0b10), Ok((0, 0)));
    assert_eq!(m.fight(a, b, 0b01), Ok((0, 0)));
}

#[test]
fn a_departed_object_poses_no_question() {
    let mut m = Mini::new();
    let (a, b, c) = (m.bf(), m.bf(), m.bf());
    m.leave(b);
    assert_eq!(m.fight(a, b, 0), Ok((0, 0)));
    m.leave(a);
    assert_eq!(m.fight(a, c, 0), Ok((0, 0)));
}

#[test]
fn an_object_that_is_no_creature_poses_no_question() {
    let mut m = Mini::new();
    let a = m.bf();
    let relic = m.bf_card(TRINKET_CARD);
    assert_eq!(m.fight(a, relic, 0), Ok((0, 0)));
    assert_eq!(m.fight(relic, a, 0), Ok((0, 0)));
}

#[test]
fn a_live_fight_still_asks() {
    let mut m = Mini::new();
    let (a, b) = (m.bf(), m.bf());
    assert!(asks(m.fight(a, b, 0)));
    // CR 701.14c: a creature told to fight itself is a legal choice.
    assert!(asks(m.fight(a, a, 0)));
}

#[test]
fn a_second_instruction_in_the_body_still_asks() {
    let mut m = Mini::new();
    let a = m.bf();
    let b = m.bf();
    m.leave(b);
    let body = format!("{FIGHT}SET_OP s4, s4, #0\n");
    assert!(asks(m.run(&body, 8, [a.to_u32(), b.to_u32()], 0)));
}
