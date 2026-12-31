//! Differential executor oracle for `gx_prog::op::set_regs`.
//!
//! Runs each set-touching opcode's real `gx-core` executor with all six set registers (`s0..s5`)
//! present in the `Resolve` frame, and checks two invariants against `SetAccess`:
//! 1. **Writes**: with every set register pre-filled with a mark slot, no set register outside
//!    `access.writes` may change (including `ExecError::Choose { reg, .. }` which writes `s{reg}`).
//! 2. **Reads**: running twice from identical state—once with unread sets (`!access.reads & 0x3F`)
//!    empty and once with unread sets filled with mark slots—must produce the identical outcome
//!    (result, scalar registers, written set registers, pending/delayed/CE records, and card
//!    zones).
//!
//! Also verifies that the four historical table bugs (`Reflex`, `Surveil`, `Search`, `CopyOfCard`
//! and `ImpulseExile` `RESULT`) each turn the oracle red.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use gx_prog::delayed;
use gx_prog::filter::{Filter, SUBTYPE_CELLS, Subtypes, values};
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode, SetAccess, choose_hand, set_regs};
use gx_prog::side::Permit;
use gx_prog::spell::impulse_bits::window;
use gx_prog::spell::{On, Spell, Trigger};
use gx_state::event::emit::{
    COLLECT_NONE, MAX_SETS, NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set, set_tail,
};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const CARD: u16 = 1;
const ROUTINE: u16 = 100;
const TRIG_ROUTINE: u16 = 101;
const PART_CE: u8 = 0;
const PART_TRIG: u8 = 1;
const PERMIT_ID: u8 = 0;
const PERMITS: [Permit; 1] = [Permit::PLAIN];
const EMPTY_OPS: [gx_prog::op::d02_ir_program_filters::Op; 0] = [];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: 1 << 2, // Creature
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }

    fn subtypes(&self, _: u16, _: u8) -> Subtypes {
        [0; SUBTYPE_CELLS]
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, part: u8) -> Option<Part> {
        match part {
            PART_CE => Some(Part {
                layer: layer::L6,
                op: CeOp::AddKeywords,
                arg: 1,
                ext: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter::SELF,
            }),
            PART_TRIG => Some(Part {
                layer: layer::L6,
                op: CeOp::GrantTrigger,
                arg: u64::from(TRIG_ROUTINE),
                ext: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter::SELF,
            }),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == TRIG_ROUTINE).then_some(Trigger {
            on: On::Die,
            seat: 0,
            this: 0,
            filter: Filter::ANY,
            effect: Spell {
                ops: &EMPTY_OPS,
                ..Spell::EMPTY
            },
        })
    }

    fn permit(&self, at: u16) -> Option<&Permit> {
        PERMITS.get(usize::from(at))
    }

    fn permit_made(&self, _: u16, index: u8) -> Option<u16> {
        (index == PERMIT_ID).then_some(0)
    }

    fn side_flags(&self) -> u32 {
        gx_prog::side::flag(gx_prog::side::PERMIT)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    tail: usize,
    bf: [ObjRef; MAX_SETS],
    /// In every marked register beside its own card, and moved by no case: a register that is cleared is seen
    /// though its own card moved.
    still: ObjRef,
    lib0: ObjRef,
    stack_obj: ObjRef,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            tail: 0,
            bf: [ObjRef {
                slot: 0,
                incarnation: 0,
            }; MAX_SETS],
            still: ObjRef {
                slot: 0,
                incarnation: 0,
            },
            lib0: ObjRef {
                slot: 0,
                incarnation: 0,
            },
            stack_obj: ObjRef {
                slot: 0,
                incarnation: 0,
            },
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&[CARD; 12]; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for i in 0..MAX_SETS {
            w.bf[i] = w.creature((i % 2) as u8);
        }
        w.still = w.creature(0);
        let seg = zone::segment(
            &w.g.order,
            &w.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::library(0),
        );
        let lib_si = seg[0];
        w.lib0 = ObjRef {
            slot: lib_si,
            incarnation: w.g.slots[usize::from(lib_si)].incarnation,
        };
        w.push_resolve_frame();
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn creature(&mut self, seat: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(CARD) | (u32::from(seat) << 24));
            cx.emit_with(&ev, &[]).unwrap()
        })
    }

    fn push_resolve_frame(&mut self) {
        let source = self.bf[0];
        let slot = self.next;
        self.next += 1;
        let stack_obj = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::PushAbility, b)
                .with_seat(0)
                .with_a(slot)
                .with_b(source.to_u32())
                .with_c(u32::from(ROUTINE));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.stack_obj = stack_obj;
        let set_len = self.g.slots.len() / 8;
        let size = FrameResolve::SIZE + set_tail::SETS + MAX_SETS * set_len;
        self.tail = self.with(|cx| {
            let b = cx.batch().unwrap();
            let push = Event::new(K::FramePush, b)
                .with_a(NO_BODY)
                .with_c(frame_bytes(RESOLVE_KIND, size, 0));
            cx.emit_with(&push, &[]).unwrap();
            let top = usize::from(cx.g.control.top);
            let obj_ev = Event::new(K::FrameSet, b)
                .with_b(stack_obj.to_u32())
                .with_a(0)
                .with_c(frame_set((top + RESOLVE_OBJ) as u16, 4));
            cx.emit_with(&obj_ev, &[]).unwrap();
            let tail = top + FrameResolve::SIZE;
            let hdr: u64 = (MAX_SETS as u64) | (u64::from(COLLECT_NONE) << (8 * set_tail::COLLECT));
            let hdr_ev = Event::new(K::FrameSet, b)
                .with_b(hdr as u32)
                .with_a((hdr >> 32) as u32)
                .with_c(frame_set(tail as u16, 8));
            cx.emit_with(&hdr_ev, &[]).unwrap();
            tail
        });
    }

    fn set_bits(&mut self, reg: usize, slots: &[u16]) {
        let set_len = self.g.slots.len() / 8;
        let base = self.tail + set_tail::SETS + reg * set_len;
        let mut words = vec![0u64; set_len / 8];
        for &si in slots {
            words[usize::from(si) / 64] |= 1u64 << (si % 64);
        }
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (i, &w) in words.iter().enumerate() {
                if w != 0 {
                    let ev = Event::new(K::FrameSet, b)
                        .with_b(w as u32)
                        .with_a((w >> 32) as u32)
                        .with_c(frame_set((base + i * 8) as u16, 8));
                    cx.emit_with(&ev, &[]).unwrap();
                }
            }
        });
    }

    fn read_set(&self, reg: usize) -> Vec<u8> {
        let set_len = self.g.slots.len() / 8;
        let base = self.tail + set_tail::SETS + reg * set_len;
        self.g.frames[base..base + set_len].to_vec()
    }
}

#[derive(PartialEq, Eq, Debug)]
struct Outcome {
    choose_reg: Option<u8>,
    regs: [u32; 8],
    written_sets: Vec<Vec<u8>>,
    pending_count: usize,
    pending_groups: Vec<u16>,
    delayed_count: usize,
    delayed_named: Vec<u32>,
    targets_pool: Vec<ObjRef>,
    ce_count: usize,
    ce_locked: Vec<[u32; 20]>,
    zones: [u8; 3],
}

struct Case {
    name: &'static str,
    ins: Instr,
    follow: Vec<Instr>,
    consts: Vec<u32>,
    regs: [u32; 8],
    aux: u32,
    /// Set registers pinned to their marks in both read-oracle runs (e.g. `s0` carrying the
    /// choice answer back into a resumed `Surveil`).
    pin_mask: u8,
}

impl Case {
    fn one(name: &'static str, ins: Instr) -> Self {
        Self {
            name,
            ins,
            follow: Vec::new(),
            consts: Vec::new(),
            regs: [0; 8],
            aux: 0,
            pin_mask: 0,
        }
    }
}

fn run_case(case: &Case, mark_mask: u8, writes_mask: u8) -> (Outcome, u8) {
    let mut w = World::new();
    let zones_before: Vec<u8> = w.g.slots.iter().map(|s| s.zone).collect();
    let mut before = Vec::with_capacity(MAX_SETS);
    for r in 0..MAX_SETS {
        if mark_mask & (1u8 << r) != 0 {
            if r == 0 {
                w.set_bits(r, &[w.bf[r].slot, w.still.slot, w.lib0.slot]);
            } else {
                w.set_bits(r, &[w.bf[r].slot, w.still.slot]);
            }
        }
        before.push(w.read_set(r));
    }
    let mut ops = Vec::with_capacity(2 + case.follow.len());
    ops.push(case.ins.encode().expect("encodes"));
    for f in &case.follow {
        ops.push(f.encode().expect("follow encodes"));
    }
    ops.push(
        Instr {
            op: Opcode::Ret,
            args: [Arg::None; 3],
        }
        .encode()
        .unwrap(),
    );
    let routine = Routine {
        ops: &ops,
        consts: &case.consts,
    };
    let mut ctx = Context::seats(0, w.g.turn_plan.active);
    ctx.slots[OpCtx::Source as usize] = w.stack_obj.to_u32();
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 64];
    let (choose_reg, out_regs) = {
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *w.x),
            },
        );
        ex.sets = Some(w.tail as u16);
        ex.regs = Regs {
            r: case.regs,
            dead: 0,
        };
        ex.aux = case.aux;
        let res = ex.run::<J, (), St, StoreRng>(
            &mut *w.g,
            &mut *w.d,
            &mut (),
            &mut StoreRng,
            &routine,
            64,
        );
        let choose_reg = match res {
            Ok(_) => None,
            Err(ExecError::Choose { reg, .. }) => Some(reg),
            Err(e) => panic!("{}: unexpected exec error: {e:?}", case.name),
        };
        (choose_reg, ex.regs.r)
    };
    let mut changed = choose_reg.map_or(0u8, |r| 1u8 << r);
    let mut written_sets = Vec::new();
    for (r, prev) in before.iter().enumerate() {
        let now = w.read_set(r);
        // Ignore bits cleared only by gx-state's stale-slot sweep when a card moved zones.
        let mut expected_swept = prev.clone();
        for (si, &zb) in zones_before.iter().enumerate() {
            if w.g.slots[si].zone != zb {
                expected_swept[si / 8] &= !(1u8 << (si % 8));
            }
        }
        if now != expected_swept {
            changed |= 1u8 << r;
        }
        if writes_mask & (1u8 << r) != 0 && choose_reg != Some(r as u8) {
            written_sets.push(now);
        }
    }
    let pending_count =
        w.g.pending_free
            .iter()
            .map(|x| x.count_zeros() as usize)
            .sum();
    let delayed_count =
        w.g.delayed_free
            .iter()
            .map(|x| x.count_zeros() as usize)
            .sum();
    let ce_count = w.g.ce_free.iter().map(|x| x.count_zeros() as usize).sum();
    let pending_groups = w.g.pending.iter().map(|p| p.group_at).collect();
    let delayed_named = w.g.delayed.iter().map(|d| d.named).collect();
    let targets_pool = w.g.targets.to_vec();
    let ce_locked = w.g.locked.to_vec();
    let zones = [
        w.g.slots[usize::from(w.bf[0].slot)].zone,
        w.g.slots[usize::from(w.bf[1].slot)].zone,
        w.g.slots[usize::from(w.lib0.slot)].zone,
    ];
    let out = Outcome {
        choose_reg,
        regs: out_regs,
        written_sets,
        pending_count,
        pending_groups,
        delayed_count,
        delayed_named,
        targets_pool,
        ce_count,
        ce_locked,
        zones,
    };
    (out, changed)
}

fn check_access(case: &Case, access: SetAccess) -> Result<(), String> {
    let all = (1u8 << MAX_SETS) - 1;
    // 1. Writes check: fill all 6 sets with marks; nothing outside `access.writes` may change.
    let (_, changed) = run_case(case, all, access.writes);
    let unexpected = changed & !access.writes;
    if unexpected != 0 {
        return Err(format!(
            "{}: wrote set(s) {unexpected:#04x} outside declared writes {:#04x}",
            case.name, access.writes
        ));
    }
    // 2. Reads check: toggle unread sets (0 vs marks); observable outcome must be identical.
    let (a, _) = run_case(case, access.reads | case.pin_mask, access.writes);
    let (b, _) = run_case(case, all, access.writes);
    if a != b {
        return Err(format!(
            "{}: outcome depended on set(s) outside declared reads {:#04x}\n  empty:  {a:?}\n  marked: {b:?}",
            case.name, access.reads
        ));
    }
    Ok(())
}

fn any_filter_consts() -> Vec<u32> {
    let mut w = [0u32; 8];
    let n = Filter::ANY.encode(&mut w);
    w[..n].to_vec()
}

fn direct_cases(w: &World) -> Vec<Case> {
    let mut cases = vec![
        Case::one(
            "CountSet s2",
            Instr {
                op: Opcode::CountSet,
                args: [Arg::Reg(0), Arg::Imm(2), Arg::Imm(0)],
            },
        ),
        Case::one(
            "ForEachIn s2",
            Instr {
                op: Opcode::ForEachIn,
                args: [Arg::Reg(0), Arg::Imm(2), Arg::Imm(1)],
            },
        ),
        Case::one(
            "FightEach s1, s2",
            Instr {
                op: Opcode::FightEach,
                args: [Arg::Imm(1), Arg::Imm(2), Arg::None],
            },
        ),
        Case::one(
            "SetOp CLEAR s2",
            Instr {
                op: Opcode::SetOp,
                args: [Arg::Imm(2), Arg::Imm(2), Arg::Imm(0)],
            },
        ),
        Case::one(
            "SetOp COPY s2 <- s4",
            Instr {
                op: Opcode::SetOp,
                args: [Arg::Imm(2), Arg::Imm(4), Arg::Imm(1)],
            },
        ),
        Case::one(
            "SetOp UNION s2 |= s4",
            Instr {
                op: Opcode::SetOp,
                args: [Arg::Imm(2), Arg::Imm(4), Arg::Imm(2)],
            },
        ),
        Case::one(
            "MoveSet s1",
            Instr {
                op: Opcode::MoveSet,
                args: [Arg::Imm(1), Arg::Imm(4), Arg::Imm(1)],
            },
        ),
        Case::one(
            "CopyCard s2",
            Instr {
                op: Opcode::CopyCard,
                args: [Arg::Imm(2), Arg::Imm(1), Arg::Reg(0)],
            },
        ),
        // Bug 4a: CopyOfCard adds to s2 (reads AND writes s2).
        Case::one(
            "CopyOfCard s2",
            Instr {
                op: Opcode::CopyOfCard,
                args: [Arg::Imm(2), Arg::Imm(CARD), Arg::Reg(0)],
            },
        ),
    ];
    let mut in_set = Case::one(
        "InSet s3",
        Instr {
            op: Opcode::InSet,
            args: [Arg::Reg(0), Arg::Imm(3), Arg::Reg(1)],
        },
    );
    in_set.regs[1] = w.bf[3].to_u32();
    cases.push(in_set);
    let mut set_add = Case::one(
        "SetAdd s3",
        Instr {
            op: Opcode::SetAdd,
            args: [Arg::Imm(3), Arg::Reg(1), Arg::Imm(0)],
        },
    );
    set_add.regs[1] = w.bf[4].to_u32();
    cases.push(set_add);
    cases.push(Case::one(
        "TakeTop s4",
        Instr {
            op: Opcode::TakeTop,
            args: [Arg::Imm(4), Arg::Reg(0), Arg::Imm(1)],
        },
    ));
    let mut collect = Case::one(
        "CollectNext s1 split",
        Instr {
            op: Opcode::CollectNext,
            args: [Arg::Imm(1 | 0x40), Arg::None, Arg::None],
        },
    );
    collect.follow.push(Instr {
        op: Opcode::Move,
        args: [Arg::Reg(1), Arg::Imm(4), Arg::Imm(1)],
    });
    collect.regs[1] = w.bf[1].to_u32();
    cases.push(collect);
    cases
}

fn indirect_cases() -> Vec<Case> {
    let any = any_filter_consts();
    let mut cases = Vec::new();
    // Bug 1: Reflex reading s2 (operand b = #3 = 2 + 1).
    cases.push(Case::one(
        "Reflex along s2",
        Instr {
            op: Opcode::Reflex,
            args: [
                Arg::Imm(delayed::PART | u16::from(PART_TRIG)),
                Arg::Imm(3),
                Arg::None,
            ],
        },
    ));
    // Bug 2: Surveil with high-byte collect register s2 (operand c = 3 << 8), resuming with 1 card.
    let mut surveil = Case::one(
        "Surveil collect s2",
        Instr {
            op: Opcode::Surveil,
            args: [Arg::Reg(0), Arg::Imm(1), Arg::Imm(3 << 8)],
        },
    );
    surveil.aux = u32::from_le_bytes([1, u8::MAX, 0, 0]);
    surveil.pin_mask = 1 << 0;
    cases.push(surveil);
    // Bug 3: Search with counts in r3 always writes s0 (not s3).
    let mut search = Case::one(
        "Search counts in r3",
        Instr {
            op: Opcode::Search,
            args: [Arg::Reg(3), Arg::Imm(0), Arg::Reg(0)],
        },
    );
    search.consts = any.clone();
    search.regs[3] = 1;
    cases.push(search);
    // Bug 4b: ImpulseExile with CHOOSE (reads s0) + RESULT s2 (adds to s2 -> reads & writes s2).
    let win =
        window::CHOOSE.put(1) | window::RESULT.put(3) | window::PERMIT.put(u16::from(PERMIT_ID));
    cases.push(Case::one(
        "ImpulseExile CHOOSE + RESULT s2",
        Instr {
            op: Opcode::ImpulseExile,
            args: [Arg::Reg(0), Arg::Imm(1), Arg::Imm(win)],
        },
    ));
    cases.push(Case::one(
        "AddEffect locked s2",
        Instr {
            op: Opcode::AddEffect,
            args: [
                Arg::Imm((3 << 8) | u16::from(PART_CE)),
                Arg::Reg(0),
                Arg::Imm(0),
            ],
        },
    ));
    let key_held = delayed::HELD | (2 << delayed::HELD_SHIFT);
    cases.push(Case::one(
        "Delay HELD s2",
        Instr {
            op: Opcode::Delay,
            args: [
                Arg::Imm(u16::from(PART_TRIG)),
                Arg::Imm(delayed::PROGRAM),
                Arg::Imm(key_held),
            ],
        },
    ));
    let mut rand_among = Case::one(
        "ChooseRandom AMONG s2",
        Instr {
            op: Opcode::ChooseRandom,
            args: [Arg::Reg(2), Arg::Imm(0), Arg::Reg(1)],
        },
    );
    rand_among.regs[1] = choose_hand::pack(1, 1, choose_hand::AMONG);
    cases.push(rand_among);
    let mut count_d = Case::one(
        "CountDistinct s2",
        Instr {
            op: Opcode::CountDistinct,
            args: [
                Arg::Reg(0),
                Arg::Imm(0),
                Arg::Imm(values::over(values::CARD_TYPES, 2)),
            ],
        },
    );
    count_d.consts = any.clone();
    cases.push(count_d);
    let mut choose_obj = Case::one(
        "ChooseObj s2",
        Instr {
            op: Opcode::ChooseObj,
            args: [Arg::Reg(2), Arg::Imm(0), Arg::Reg(0)],
        },
    );
    choose_obj.consts = any.clone();
    cases.push(choose_obj);
    let mut choose_objs = Case::one(
        "ChooseObjs s0",
        Instr {
            op: Opcode::ChooseObjs,
            args: [Arg::Reg(3), Arg::Imm(0), Arg::Reg(0)],
        },
    );
    choose_objs.consts = any;
    cases.push(choose_objs);
    cases
}

fn build_cases() -> Vec<Case> {
    let w = World::new();
    let mut all = direct_cases(&w);
    all.extend(indirect_cases());
    all
}

/// Set-touching opcodes not directly runnable through the single-op `Exec::run` fixture, with
/// the reason each is skipped here:
/// - `LookArrange`, `DieExile`, `ReturnEndStep`: unbuilt stubs returning `ExecError::Unsupported`.
/// - `Hideaway`, `LinkedSet`, `RunWord`, `KeywordsOf`, `Cast`, `ChooseHand`, `Scry`, `Manifest`:
///   require external link rows, stack target words, keyword-set tables, or a `Choose` frame
///   round-trip; their `set_regs` rows are covered by unit tests in `gx_prog::op::sets::tests`
///   and the compile-time `Slot::Set` check in `gx_prog::op::sets::SET_KIND`.
const _UNRUNNABLE_WITH_REASON: [Opcode; 11] = [
    Opcode::LookArrange,
    Opcode::DieExile,
    Opcode::ReturnEndStep,
    Opcode::Hideaway,
    Opcode::LinkedSet,
    Opcode::RunWord,
    Opcode::KeywordsOf,
    Opcode::Cast,
    Opcode::ChooseHand,
    Opcode::Scry,
    Opcode::Manifest,
];

#[test]
fn set_regs_table_matches_executors() {
    for case in build_cases() {
        let access = set_regs(&case.ins);
        if let Err(msg) = check_access(&case, access) {
            panic!("{msg}");
        }
    }
}

#[test]
fn wrong_rows_for_the_four_bugs_turn_the_oracle_red() {
    let cases = build_cases();
    let find = |name: &str| cases.iter().find(|c| c.name == name).expect(name);

    // 1. Reflex with reads: 0 (old bug).
    assert!(check_access(find("Reflex along s2"), SetAccess::NONE).is_err());

    // 2. Surveil with writes: bit(0) only (old bug).
    assert!(
        check_access(
            find("Surveil collect s2"),
            SetAccess {
                reads: 0,
                writes: 1 << 0
            }
        )
        .is_err()
    );

    // 3. Search with writes: bit(3) (args[0] counts reg, old bug) instead of bit(0).
    assert!(
        check_access(
            find("Search counts in r3"),
            SetAccess {
                reads: 1 << 1,
                writes: 1 << 3
            }
        )
        .is_err()
    );

    // 4a. CopyOfCard with reads: 0 (write-only, old bug).
    assert!(
        check_access(
            find("CopyOfCard s2"),
            SetAccess {
                reads: 0,
                writes: 1 << 2
            }
        )
        .is_err()
    );

    // 4b. ImpulseExile RESULT with reads: bit(0) only (missing read of s2, old bug).
    assert!(
        check_access(
            find("ImpulseExile CHOOSE + RESULT s2"),
            SetAccess {
                reads: 1 << 0,
                writes: 1 << 2
            }
        )
        .is_err()
    );
}
