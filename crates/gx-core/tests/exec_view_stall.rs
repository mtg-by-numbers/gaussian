//! View-pool capacity stalls during `exec` ops surface as counted `Capacity::View`
//! stalls (issue #481 item 1; `docs/hld/04-control-stack.md`).
//!
//! Each test constructs a minimal `n4::Store` with a battlefield permanent whose
//! layer-4 `AddSubtypes` static overflows `ChEntry`'s subtype cells, so any stale
//! `pull(ViewId::Chars)` fails with `DeriveError::Capacity(ViewId::Chars)`.
//! Every op under test runs armed with zero allocations and must return an
//! `ExecError` that `control::exec_error` maps to a `Capacity::View` stall.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::{StepError, exec_error, is_stall};
use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_prog::filter::{self as pf, Atom, Filter as ProgFilter, SUBTYPE_CELLS, Subtypes, prop};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose, SourceFlag, emit, stack_word};
use gx_state::journal::{Capacity, CapacityExceeded, Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer};
use gx_view::derive::{DeriveError, PullCx, ViewId};

const OVERFLOW_CARD: u16 = 1;
const PLAIN_CARD: u16 = 2;

const OVERFLOW_STATICS: [Static; 1] = [Static {
    routine: 1,
    parts: 2,
    zones: 0,
}];

/// Program whose `OVERFLOW_CARD` fills all subtype cells on its base face and
/// carries a layer-4 `AddSubtypes` static adding one more subtype, provoking
/// `DeriveError::Capacity(ViewId::Chars)` on any stale `chars` pull.
struct OverflowProgram;

impl Program for OverflowProgram {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        if card == OVERFLOW_CARD {
            core::array::from_fn(|i| (i + 1) as u16)
        } else {
            [0; SUBTYPE_CELLS]
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == OVERFLOW_CARD {
            &OVERFLOW_STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == 1 && part < 2 {
            Some(Part {
                ext: 0,
                layer: layer::L4,
                op: CeOp::AddSubtypes,
                arg: if part == 0 {
                    5 | 6 << 16 | 7 << 32 | 8 << 48
                } else {
                    9
                },
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter::SELF,
            })
        } else {
            None
        }
    }
}

struct Quiet;

impl FullLog for Quiet {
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

fn create_on_zone(g: &mut n4::Store, d: &mut n4::Derived, card: u16, seat: u8, zn: u8) -> ObjRef {
    let slot = (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("a free slot") as u32;
    let to = pack_dest(zn, Pos::Top);
    let ev = Event::zone_move(1, slot, to, Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    let mut log = Quiet;
    let o = emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("create emits");
    g.slots[o.slot as usize].set_controller(seat);
    o
}

/// Builds a two-seat store with one `OVERFLOW_CARD` creature on the battlefield
/// under seat 0 and a stale (`ZERO`) derived buffer.
fn world() -> (Box<n4::Store>, Box<n4::Derived>, Box<Scratch>, ObjRef) {
    let mut g = Box::new(n4::Store::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.turn_plan.active = 0;
    let obj = create_on_zone(&mut g, &mut d, OVERFLOW_CARD, 0, zone::battlefield(4));
    // Sanity check: pulling Chars from this world produces a Capacity stall.
    assert_eq!(
        gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars),
        Err(DeriveError::Capacity(ViewId::Chars)),
    );
    (g, d, x, obj)
}

fn encode_filter(f: &ProgFilter) -> Vec<u32> {
    let mut buf = [0u32; 32];
    let n = f.encode(&mut buf);
    buf[..n].to_vec()
}

fn run_ops(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    ops: &[Instr],
    consts: &[u32],
    setup: impl FnOnce(&mut Exec<'_>),
) -> Result<Done, ExecError> {
    let mut words: Vec<Op> = ops.iter().map(|i| i.encode().expect("encodes")).collect();
    words.push(Op::ZERO);
    let routine = Routine {
        ops: &words,
        consts,
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let armed = gx_alloc::check::arm();
    let res = {
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&OverflowProgram, &mut *x),
            },
        );
        setup(&mut ex);
        ex.run::<Full, dyn FullLog, n4::Store, Never>(g, d, &mut Quiet, &mut Never, &routine, 16)
    };
    assert_eq!(armed.disarm(), 0, "exec run must not allocate");
    res
}

fn check_view_stall(res: Result<Done, ExecError>, want_pc: u16, label: &str) {
    let err = match res {
        Err(e) => e,
        Ok(done) => panic!("{label}: expected view capacity stall, got Ok({done:?})"),
    };
    let step = exec_error(err, want_pc);
    assert!(
        is_stall(&step),
        "{label}: expected counted stall, got {step:?} from {err:?}"
    );
    assert!(
        matches!(
            step,
            StepError::Stall(CapacityExceeded {
                what: Capacity::View,
                ..
            })
        ),
        "{label}: expected Capacity::View stall, got {step:?} from {err:?}"
    );
}

/// Site `choice.rs:175` (`passes`): `TEST` surfaces a view capacity stall.
#[test]
fn a_stall_in_filter_choose_is_counted() {
    let (mut g, mut d, mut x, obj) = world();
    let consts = encode_filter(&ProgFilter::ANY);
    let ops = [Instr::new(
        Opcode::Test,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::Reg(1),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |ex| {
        ex.regs.r[1] = obj.to_u32();
    });
    check_view_stall(res, 0, "TEST");
}

/// Site `each.rs:87` (`first_match`): `FOR_EACH_OBJ`, `COUNT`, and `NEXT`
/// surface a view capacity stall.
#[test]
fn a_stall_in_each_first_match_is_counted() {
    let consts = encode_filter(&ProgFilter::ANY);

    let (mut g, mut d, mut x, _) = world();
    let ops = [Instr::new(
        Opcode::ForEachObj,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::Imm(1),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |_| {});
    check_view_stall(res, 0, "FOR_EACH_OBJ");

    let (mut g, mut d, mut x, _) = world();
    let ops = [Instr::new(
        Opcode::Count,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |_| {});
    check_view_stall(res, 0, "COUNT");

    let (mut g, mut d, mut x, obj) = world();
    let ops = [
        Instr::new(Opcode::ForEachObj, Arg::Reg(0), Arg::Imm(0), Arg::Imm(2)),
        Instr::new(Opcode::Next, Arg::Imm(0), Arg::None, Arg::None),
    ];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |ex| {
        ex.pc = 1;
        ex.regs.r[0] = obj.to_u32();
    });
    check_view_stall(res, 1, "NEXT");
}

/// Site `each.rs:182` (`group_member_passes`): filtered `EVENT_GROUP` loops in
/// `FOR_EACH_OBJ` and `COUNT` surface a view capacity stall.
#[test]
fn a_stall_in_each_group_member_is_counted() {
    let mut filtered_group = ProgFilter::EVENT_GROUP;
    filtered_group.atoms[1] = Atom {
        kind: pf::atom::POWER,
        cmp: pf::cmp::GE,
        value: 1,
        clauses: 0xff,
    };
    filtered_group.atoms_n = 2;
    let consts = encode_filter(&filtered_group);

    let (mut g, mut d, mut x, obj) = world();
    g.targets[0] = obj;
    let group = stack_word::at(0, 1);

    let ops = [Instr::new(
        Opcode::ForEachObj,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::Imm(1),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |ex| {
        ex.group = Some(group);
    });
    check_view_stall(res, 0, "FOR_EACH_OBJ (event group)");

    let ops = [Instr::new(
        Opcode::Count,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |ex| {
        ex.group = Some(group);
    });
    check_view_stall(res, 0, "COUNT (event group)");
}

/// Site `each.rs:445` (`get`): `GET` of a layer-derived property surfaces a
/// view capacity stall.
#[test]
fn a_stall_in_get_property_is_counted() {
    let (mut g, mut d, mut x, obj) = world();
    let ops = [Instr::new(
        Opcode::Get,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::Imm(u16::from(prop::POWER)),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[1] = obj.to_u32();
    });
    check_view_stall(res, 0, "GET power");
}

/// Site `enter_blocking.rs:69`: `ENTER_BLOCKING` surfaces a view capacity stall.
#[test]
fn a_stall_in_enter_blocking_is_counted() {
    let (mut g, mut d, mut x, blocker) = world();
    let attacker = create_on_zone(&mut g, &mut d, PLAIN_CARD, 1, zone::battlefield(4));
    // Declare `attacker` attacking seat 0 so `attacker_row` finds it.
    let ev = Event::new(K::DeclareAttacker, 2)
        .with_a(attacker.to_u32())
        .with_b(0)
        .with_seat(1)
        .with_c(1)
        .with_flags(1);
    let mut log = Quiet;
    emit::<Full, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).expect("declare attacker emits");

    let ops = [Instr::new(
        Opcode::EnterBlocking,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[0] = blocker.to_u32();
        ex.regs.r[1] = attacker.to_u32();
    });
    check_view_stall(res, 0, "ENTER_BLOCKING");
}

/// Site `query.rs:38` (`query_entry`): `HAS_SUBTYPE`, `NAME_SHARES`,
/// `NAMES_DISTINCT`, `BASE_PT`, and `TARGETS_ANY` surface a view capacity stall.
#[test]
fn a_stall_in_query_is_counted() {
    let consts = encode_filter(&ProgFilter::ANY);

    let (mut g, mut d, mut x, obj) = world();
    let ops = [Instr::new(
        Opcode::HasSubtype,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::Imm(1),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[1] = obj.to_u32();
    });
    check_view_stall(res, 0, "HAS_SUBTYPE");

    let (mut g, mut d, mut x, obj) = world();
    let ops = [Instr::new(
        Opcode::NameShares,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::Reg(2),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[1] = obj.to_u32();
        ex.regs.r[2] = obj.to_u32();
    });
    check_view_stall(res, 0, "NAME_SHARES");

    let (mut g, mut d, mut x, _) = world();
    let ops = [Instr::new(
        Opcode::NamesDistinct,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |_| {});
    check_view_stall(res, 0, "NAMES_DISTINCT");

    let (mut g, mut d, mut x, _) = world();
    let ops = [Instr::new(
        Opcode::CountDistinct,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::Imm(0),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |_| {});
    check_view_stall(res, 0, "COUNT_DISTINCT");

    let (mut g, mut d, mut x, obj) = world();
    let ops = [Instr::new(
        Opcode::BasePt,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::Imm(0),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[1] = obj.to_u32();
    });
    check_view_stall(res, 0, "BASE_PT");

    let (mut g, mut d, mut x, obj) = world();
    let spell = create_on_zone(&mut g, &mut d, PLAIN_CARD, 0, zone::stack(4));
    g.targets[0] = obj;
    g.regions().slots[usize::from(spell.slot)].targets_at = stack_word::at(0, 1);
    let ops = [Instr::new(
        Opcode::TargetsAny,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::Imm(0),
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &consts, |ex| {
        ex.regs.r[1] = spell.to_u32();
    });
    check_view_stall(res, 0, "TARGETS_ANY");
}

/// Site `turns.rs:330` (`look`): `ENTER_ATTACKING` surfaces a view capacity stall.
#[test]
fn a_stall_in_turns_look_is_counted() {
    let (mut g, mut d, mut x, obj) = world();
    let ops = [Instr::new(
        Opcode::EnterAttacking,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[0] = obj.to_u32();
        ex.regs.r[1] = 1;
    });
    check_view_stall(res, 0, "ENTER_ATTACKING");
}

/// Site `attach.rs` (`attach_step`): `ATTACH_TO` surfaces a view capacity
/// stall instead of reading stale `chars` entries (#1338 item 8).
#[test]
fn a_stall_in_attach_is_counted() {
    let (mut g, mut d, mut x, host) = world();
    let gear = create_on_zone(&mut g, &mut d, PLAIN_CARD, 0, zone::battlefield(4));
    let ops = [Instr::new(
        Opcode::AttachTo,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[0] = gear.to_u32();
        ex.regs.r[1] = host.to_u32();
    });
    check_view_stall(res, 0, "ATTACH_TO");
}

/// Site `game_end.rs` (`exchange_life`): the replacement index's refresh
/// surfaces a view capacity stall, not a staging one (#1338 item 9).
#[test]
fn a_stall_in_exchange_life_is_counted() {
    let (mut g, mut d, mut x, _) = world();
    g.seats[0].life = 20;
    g.seats[1].life = 7;
    let ops = [Instr::new(
        Opcode::ExchangeLife,
        Arg::Reg(0),
        Arg::Reg(1),
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[0] = 0;
        ex.regs.r[1] = 1;
    });
    check_view_stall(res, 0, "EXCHANGE_LIFE");
}

/// Site `game_end.rs` (`lose_game`): a live seat's loss surfaces a view
/// capacity stall, not a staging one (#1338 item 9).
#[test]
fn a_stall_in_lose_game_is_counted() {
    let (mut g, mut d, mut x, _) = world();
    let ops = [Instr::new(
        Opcode::LoseGame,
        Arg::Reg(0),
        Arg::None,
        Arg::None,
    )];
    let res = run_ops(&mut g, &mut d, &mut x, &ops, &[], |ex| {
        ex.regs.r[0] = 1;
    });
    check_view_stall(res, 0, "LOSE_GAME");
}
