//! `CHOOSE_SEAT` over the mixed `OBJECT` choice frame (CR 608.2d, 102.3,
//! 800.4a, 101.4) at four seats. Every engine call runs armed with zero allocs.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::INSTANT;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const CARD_SPELL: u16 = 2;
const ROUTINE: u16 = 19;
const DECK: [u16; 16] = [1; 16];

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

struct Never;
impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct Book {
    ops: Vec<Op>,
    consts: Vec<u32>,
    regs: u8,
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.ops,
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, name) = if card == CARD_SPELL {
            (INSTANT, 100)
        } else {
            (0, u32::from(card))
        };
        Face {
            types,
            name,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == CARD_SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: NoLog,
    book: Book,
}

impl World {
    fn start(text: &str, consts: &[u32], sets: u8) -> Self {
        let mut buf = [Op::ZERO; 16];
        let n = assemble(text, &mut buf).expect("routine assembles") + 1;
        let book = Book {
            ops: buf[..n].to_vec(),
            consts: consts.to_vec(),
            regs: (sets << 4) | 4,
        };
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let (mut d, mut x, mut log) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO), NoLog);
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(&mut cx, &setup).unwrap();
        }
        Self { g, d, x, log, book }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn drive(&mut self, act: Option<(u32, u16)>) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = match act {
            None => {
                step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            }
            Some((tag, i)) => apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
                tag,
                i,
            ),
        }
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Outcome {
        self.drive(Some((d.tag, i)))
    }

    fn find(&self, d: &Decision, want: u32) -> Option<u16> {
        self.x.legal[..d.count as usize]
            .iter()
            .position(|&c| c == want)
            .map(|i| i as u16)
    }

    fn offered(&self, d: &Decision) -> Vec<u32> {
        self.x.legal[..d.count as usize].to_vec()
    }

    fn cast_and_resolve(&mut self, leave_seat: Option<u8>) -> Decision {
        let slot = self
            .g
            .slots
            .iter()
            .position(|s| s.zone == zone::NONE)
            .expect("free slot") as u16;
        let spell: ObjRef = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::hand(0), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(CARD_SPELL));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[spell.slot as usize].set_controller(0);
        if let Some(s) = leave_seat {
            self.with(|cx| assert!(game::leave(cx, 1 << s).unwrap()));
        }
        let want = code(
            class::CAST,
            gx_core::control::cast::operand(spell.slot, 0, 0),
        );
        let mut o = self.drive(None);
        let (d, cast_idx) = (0..2000)
            .find_map(|_| {
                let Outcome::Decision(cur) = o else {
                    panic!("unexpected outcome: {o:?}")
                };
                if cur.kind == DecisionKind::Priority
                    && cur.seat == 0
                    && let Some(i) = self.find(&cur, want)
                {
                    return Some((cur, i));
                }
                o = self.apply_armed(&cur, 0);
                None
            })
            .expect("spell castable");
        o = self.apply_armed(&d, cast_idx);
        for _ in 0..20 {
            let Outcome::Decision(cur) = o else {
                panic!("unexpected outcome: {o:?}")
            };
            let r = self.g.regions();
            let empty_stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty();
            if cur.kind != DecisionKind::Priority || empty_stack {
                return cur;
            }
            let pass = self.find(&cur, code(class::PASS, 0)).expect("pass");
            o = self.apply_armed(&cur, pass);
        }
        panic!("spell never resolved");
    }

    fn resolve_frame_at(&mut self) -> u16 {
        let r = self.g.regions();
        let mut at = r.control.top;
        for _ in 0..=u8::MAX {
            let Some(f) = frame_at(r.frames, r.control.used, at) else {
                break;
            };
            if f.kind == FrameKind::Resolve {
                return f.at;
            }
            if f.below == gx_state::event::emit::frame::NONE_BELOW {
                break;
            }
            at = f.below;
        }
        panic!("no Resolve frame on stack");
    }

    fn resolve_reg(&mut self, reg: usize) -> u32 {
        let off = usize::from(self.resolve_frame_at()) + offset_of!(FrameResolve, regs) + 4 * reg;
        u32::from_le_bytes(self.g.regions().frames[off..off + 4].try_into().unwrap())
    }

    fn resolve_set0(&mut self) -> Vec<u8> {
        let at = self.resolve_frame_at();
        let r = self.g.regions();
        let off = usize::from(at) + FrameResolve::SIZE + set_tail::SETS;
        r.frames[off..off + r.slots.len() / 8].to_vec()
    }
}

fn bounds_word(min: u8, max: u8) -> u32 {
    (u32::from(min) << 8) | (u32::from(max) << 16)
}

fn run_exec(ops: &[Op], consts: &[u32], dead: u8) -> (Result<(), ExecError>, [u32; 8]) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let routine = Routine { ops, consts };
    let (mut staged, mut payload) = ([Event::ZERO; 8], [0u16; 8]);
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.regs.dead = dead;
    let res = ex
        .run::<Full, dyn FullLog, St, Never>(&mut g, &mut d, &mut NoLog, &mut Never, &routine, 16)
        .map(|_| ());
    (res, ex.regs.r)
}

fn enc(op: Opcode, a: Arg, b: Arg, c: Arg) -> Op {
    Instr::new(op, a, b, c).encode().unwrap()
}

fn c(n: u32) -> u32 {
    code(class::CHOOSE, n)
}

fn done_code() -> u32 {
    code(class::DONE, 0)
}

#[test]
fn poses_one_pick_list_of_the_candidate_seats() {
    let text = "LOAD r2, k0\nADD r2, ctx.controller, r2\nCHOOSE_SEAT r0, #12, r2\nRET";
    let mut w = World::start(text, &[bounds_word(0, 255)], 0);
    let d = w.cast_and_resolve(None);
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    assert_eq!(w.offered(&d), vec![c(2), c(3), done_code()]);
    let r = w.g.regions();
    let f = frame_at(r.frames, r.control.used, r.control.top).expect("top frame");
    assert_eq!(f.kind, FrameKind::Choose);
    let sb = r.slots.len().div_ceil(8).next_multiple_of(8);
    let off = usize::from(f.at) + FrameChoose::SIZE;
    assert!(r.frames[off..off + 2 * sb].iter().all(|&b| b == 0));
}

#[test]
fn delivers_the_picks_as_a_seat_mask_and_keeps_s0() {
    let text = "SET_ADD s0, ctx.self, #0\nLOAD r2, k0\nADD r2, ctx.controller, r2\n\
                CHOOSE_SEAT r0, #12, r2\nCHOOSE_MAY r3, ctx.controller\nRET";
    let mut w = World::start(text, &[bounds_word(0, 255)], 1);
    let d = w.cast_and_resolve(None);
    let before_s0 = w.resolve_set0();
    assert!(before_s0.iter().any(|&b| b != 0), "s0 preloaded");
    let pick_p4 = w.find(&d, c(3)).expect("p4 offered");
    let Outcome::Decision(d2) = w.apply_armed(&d, pick_p4) else {
        panic!("expected pick or DONE");
    };
    assert_eq!(w.offered(&d2), vec![c(2), done_code()]);
    let done = w.find(&d2, done_code()).expect("DONE offered");
    let Outcome::Decision(after) = w.apply_armed(&d2, done) else {
        panic!("expected CHOOSE_MAY");
    };
    assert_eq!(after.kind, DecisionKind::Choose);
    assert_eq!(w.resolve_reg(0), 1 << 3);
    assert_eq!(w.resolve_set0(), before_s0, "s0 must be untouched");
}

#[test]
fn exactly_one_has_no_done_until_picked() {
    let text = "LOAD r2, k0\nADD r2, ctx.controller, r2\n\
                CHOOSE_SEAT r0, #12, r2\nCHOOSE_MAY r3, ctx.controller\nRET";
    let mut w = World::start(text, &[bounds_word(1, 1)], 0);
    let d = w.cast_and_resolve(None);
    assert_eq!(w.offered(&d), vec![c(2), c(3)]);
    let pick_p3 = w.find(&d, c(2)).expect("p3 offered");
    let Outcome::Decision(after) = w.apply_armed(&d, pick_p3) else {
        panic!("expected CHOOSE_MAY");
    };
    assert_eq!(w.offered(&after), vec![c(0), c(1)]);
    assert_eq!(w.resolve_reg(0), 1 << 2);
}

#[test]
fn an_eliminated_seat_is_never_a_candidate() {
    let text = "LOAD r2, k0\nADD r2, ctx.controller, r2\nCHOOSE_SEAT r0, #12, r2\nRET";
    let mut w = World::start(text, &[bounds_word(0, 255)], 0);
    let d = w.cast_and_resolve(Some(2));
    assert_eq!(w.offered(&d), vec![c(3), done_code()]);
}

#[test]
fn no_candidate_no_decision() {
    let text = "LOAD r0, #7\nLOAD r2, k0\nADD r2, ctx.controller, r2\n\
                CHOOSE_SEAT r0, #0, r2\nCHOOSE_MAY r3, ctx.controller\nRET";
    let mut w = World::start(text, &[bounds_word(0, 255)], 0);
    let d = w.cast_and_resolve(None);
    assert_eq!(w.offered(&d), vec![c(0), c(1)]);
    assert_eq!(w.resolve_reg(0), 0);
}

#[test]
fn inside_a_batch_refuses() {
    let ops = [
        enc(Opcode::BatchOpen, Arg::None, Arg::None, Arg::None),
        enc(
            Opcode::ChooseSeat,
            Arg::Reg(0),
            Arg::Imm(12),
            Arg::Ctx(OpCtx::Controller),
        ),
        Op::ZERO,
    ];
    assert_eq!(run_exec(&ops, &[], 0).0, Err(ExecError::BatchNested(1)));
}

#[test]
fn apnap_all_seats_refuses_with_operand() {
    let ops = [
        enc(Opcode::Load, Arg::Reg(2), Arg::Const(0), Arg::None),
        enc(Opcode::ChooseSeat, Arg::Reg(0), Arg::Imm(12), Arg::Reg(2)),
        Op::ZERO,
    ];
    let want = Err(ExecError::Operand {
        pc: 1,
        op: Opcode::ChooseSeat,
    });
    assert_eq!(run_exec(&ops, &[255 | bounds_word(0, 255)], 0).0, want);
}

#[test]
fn register_cands_max_zero_and_dead_who() {
    let text = "LOAD r1, #12\nLOAD r2, k0\nADD r2, ctx.controller, r2\nCHOOSE_SEAT r0, r1, r2\nRET";
    let mut w = World::start(text, &[bounds_word(0, 255)], 0);
    let d = w.cast_and_resolve(None);
    assert_eq!(w.offered(&d), vec![c(2), c(3), done_code()]);

    let text0 = "LOAD r0, #9\nLOAD r1, #12\nLOAD r2, k0\nADD r2, ctx.controller, r2\n\
                 CHOOSE_SEAT r0, r1, r2\nCHOOSE_MAY r3, ctx.controller\nRET";
    let mut w2 = World::start(text0, &[bounds_word(0, 0)], 0);
    let d2 = w2.cast_and_resolve(None);
    assert_eq!(w2.offered(&d2), vec![c(0), c(1)]);
    assert_eq!(w2.resolve_reg(0), 0);

    let ops = [
        enc(Opcode::Load, Arg::Reg(0), Arg::Imm(7), Arg::None),
        enc(Opcode::ChooseSeat, Arg::Reg(0), Arg::Imm(12), Arg::Reg(2)),
        Op::ZERO,
    ];
    let (res, regs) = run_exec(&ops, &[], 1 << 2);
    assert!(res.is_ok(), "dead who register must skip: {res:?}");
    assert_eq!(regs[0], 0);
}
