//! CR 107.1b: a number used as an amount is 0 when a calculation makes it negative.
//! Every op that reads an amount (`gx_prog::op::AMOUNTS`) runs with -1 and with the lowest
//! number on a four-seat board and does nothing: no object moves, no counter, life or damage
//! changes, no event, no stall. An op with a `val` operand on neither list fails, so a new op
//! cannot be forgotten.

gx_alloc::install!();

use gx_state::event::emit::{RESOLVE_KIND, set_tail};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{AMOUNTS, NOT_AMOUNTS, Opcode, Slot, TABLE, amount_operand, assemble};
use gx_state::event::{Event, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

/// Where the one set register's tail sits in the frame bytes.
const SETS: u16 = 0;

type St = n4::Store;
type Dv = n4::Derived;

#[derive(Default)]
struct Rows(u32);

impl FullLog for Rows {
    fn append(&mut self, _ev: &Event) {
        self.0 += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

struct Tape;

impl ChanceSource for Tape {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _purpose: Purpose, _bound: u32) -> Result<u32, ChanceError> {
        Ok(0)
    }
    fn shuffle(&mut self, _order: &mut [u16]) -> Result<(), ChanceError> {
        Ok(())
    }
}

/// No card, and one permission to play a card that any routine makes: the ops that exile a card for a
/// player name it.
struct OnePermission;

impl Program for OnePermission {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn subtypes(&self, _: u16, _: u8) -> gx_prog::filter::Subtypes {
        [0; gx_prog::filter::SUBTYPE_CELLS]
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn permit_made(&self, _: u16, index: u8) -> Option<u16> {
        (index == 0).then_some(0)
    }
    fn permit(&self, at: u16) -> Option<&gx_prog::side::Permit> {
        (at == 0).then_some(&gx_prog::side::Permit::PLAIN)
    }
}

struct Board {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Board {
    /// Four seats, each with a library of five, a hand of two and a graveyard card; seat 0
    /// has a damaged permanent that carries counters.
    fn new() -> (Self, ObjRef) {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        for s in 0..4 {
            g.seats[s].life = 20;
        }
        let mut b = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        };
        for s in 0..4u8 {
            for _ in 0..5 {
                b.card(s, zone::library(s as usize));
            }
            for _ in 0..2 {
                b.card(s, zone::hand(s as usize));
            }
            b.card(s, zone::graveyard(s as usize));
        }
        let perm = b.card(0, zone::battlefield(4));
        b.g.slots[perm.slot as usize].damage = 3;
        b.g.control.used = 1024;
        b.g.frames[usize::from(SETS)] = RESOLVE_KIND;
        b.g.frames[usize::from(SETS) + set_tail::K] = 1;
        b.run("ADD_COUNTERS r1, #9, #3\nRET", &[0, perm.to_u32()], 3)
            .unwrap();
        (b, perm)
    }

    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(7 | (owner as u32) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Rows::default(), &ev, &[]).unwrap()
    }

    /// Runs `text` with `r0 = amount` and the rest of `regs`; returns the rows emitted.
    fn run(&mut self, text: &str, regs: &[u32], amount: u32) -> Result<u32, ExecError> {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let (mut staged, mut payload) = ([Event::ZERO; 64], [0u16; 128]);
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&OnePermission, &mut *self.x),
            },
        );
        ex.sets = Some(SETS);
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.r[0] = amount;
        let mut log = Rows::default();
        ex.run::<Full, dyn FullLog, St, Tape>(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut Tape,
            &routine,
            1000,
        )?;
        Ok(log.0)
    }

    /// Everything an amount could change.
    fn snapshot(&self) -> Vec<u64> {
        let mut v = Vec::new();
        for s in &self.g.slots[..usize::from(self.next)] {
            v.extend([
                u64::from(s.zone),
                u64::from(s.incarnation),
                u64::from(s.damage),
                u64::from(s.counters_0),
                u64::from(s.counters_1),
                u64::from(s.counters_2),
            ]);
        }
        for s in &self.g.seats[..4] {
            v.extend([s.life as u64, s.poison as u64, s.rad as u64, s.energy as u64]);
        }
        v
    }
}

/// The routine that runs each op with its amount in `r0` (`r1` the damaged permanent).
fn texts(op: Opcode) -> &'static [&'static str] {
    match op {
        Opcode::Discard => &["DISCARD ctx.controller, r0, #0"],
        Opcode::Mill => &["MILL ctx.controller, r0"],
        Opcode::Draw => &["DRAW ctx.controller, r0"],
        Opcode::Scry => &["SCRY ctx.controller, r0, ctx.controller"],
        Opcode::Surveil => &["SURVEIL ctx.controller, r0"],
        Opcode::TakeTop => &["TAKE_TOP s0, ctx.controller, r0"],
        Opcode::AddCounters => &["ADD_COUNTERS r1, #9, r0", "ADD_COUNTERS r2, #1, r0"],
        Opcode::RemoveCounters => &["REMOVE_COUNTERS r1, #9, r0"],
        Opcode::GainLife => &["GAIN_LIFE ctx.controller, r0"],
        Opcode::LoseLife => &["LOSE_LIFE ctx.controller, r0"],
        Opcode::PayLife => &["PAY_LIFE ctx.controller, r0"],
        Opcode::RemoveDamage => &["REMOVE_DAMAGE r1, r0"],
        Opcode::DealDamage => &["DEAL_DAMAGE r1, r2, r0", "DEAL_DAMAGE r1, r1, r0"],
        Opcode::DealDamageUnpreventable => {
            &["DEAL_DAMAGE_UNPREVENTABLE r1, r2, r0", "DEAL_DAMAGE_UNPREVENTABLE r1, r1, r0"]
        }
        Opcode::DealDamageExcess => &["DEAL_DAMAGE_EXCESS r1, r1, r0"],
        Opcode::ImpulseExile => &["IMPULSE_EXILE ctx.controller, r0, #0"],
        Opcode::Roll => &["ROLL r3, r0, ctx.controller"],
        Opcode::Shield => &["SHIELD r1, r0, #128"],
        Opcode::CopyCard => &["SET_ADD s0, r1, #0\nCOPY_CARD s0, r0, ctx.controller"],
        _ => &[],
    }
}

/// The rows a run emits even when its amount is 0: the card is put in the set register, and that
/// register keeps the copies alone, so the card goes from it (CR 707.12). No other op writes one.
fn rows_of_none(op: Opcode) -> u32 {
    if op == Opcode::CopyCard { 2 } else { 0 }
}

/// Every op with a `val` operand is an amount or says why it is not; the amount's operand is a `val`.
#[test]
fn every_val_op_is_on_a_list() {
    for row in TABLE.iter().filter(|r| r.has(Slot::Val)) {
        let amount = amount_operand(row.code);
        let other = NOT_AMOUNTS.iter().any(|(o, _)| *o == row.code);
        assert!(
            amount.is_some() != other,
            "{} takes a val operand: put it on exactly one of AMOUNTS and NOT_AMOUNTS (gx-prog op/amount.rs)",
            row.name
        );
    }
    for &(op, i) in &AMOUNTS {
        let row = TABLE.iter().find(|r| r.code == op).unwrap();
        assert_eq!(row.slots[i], Slot::Val, "{}: operand {i} is not a val", row.name);
        assert!(!texts(op).is_empty(), "{} has no run in this test", row.name);
    }
    for &(op, _) in &NOT_AMOUNTS {
        let row = TABLE.iter().find(|r| r.code == op).unwrap();
        assert!(row.has(Slot::Val), "{} has no val operand", row.name);
    }
}

/// What a run did: its result, the rows emitted, and the board after.
fn outcome(op: Opcode, text: &str, amount: u32) -> (String, bool) {
    let (mut b, perm) = Board::new();
    let before = b.snapshot();
    let r = b.run(&format!("{text}\nRET"), &[0, perm.to_u32(), 1], amount);
    let quiet = r.as_ref().ok().is_none_or(|&n| n == rows_of_none(op)) && b.snapshot() == before;
    (format!("{r:?}"), quiet)
}

/// CR 107.1b: -1 and the lowest number are 0: the same run as 0, which moves nothing, emits
/// nothing and stalls nowhere.
#[test]
fn a_negative_amount_does_nothing() {
    let mut bad = Vec::new();
    for &(op, _) in &AMOUNTS {
        for text in texts(op) {
            let (zero, quiet) = outcome(op, text, 0);
            if !quiet {
                bad.push(format!("{text} with 0 changed the board: {zero}"));
            }
            for amount in [u32::MAX, i32::MIN as u32] {
                let (got, quiet) = outcome(op, text, amount);
                if got != zero || !quiet {
                    bad.push(format!("{text} with {}: {got}, 0 gives {zero}", amount as i32));
                }
            }
        }
    }
    assert!(bad.is_empty(), "a negative amount was not 0 (CR 107.1b): {bad:#?}");
}

/// The control: with 1 every run is accepted by the interpreter, so a refusal above is the amount's.
#[test]
fn a_positive_amount_is_accepted() {
    let mut bad = Vec::new();
    for &(op, _) in &AMOUNTS {
        for text in texts(op) {
            let (mut b, perm) = Board::new();
            let r = b.run(&format!("{text}\nRET"), &[0, perm.to_u32(), 1], 1);
            // A choice the player owes (a discard, a scry) is the op working.
            if r.is_err() && !matches!(r, Err(ExecError::Choose { .. })) {
                bad.push(format!("{text}: {r:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
