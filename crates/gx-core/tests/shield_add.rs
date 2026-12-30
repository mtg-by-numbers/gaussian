//! `replace::add_event` and `ShieldAdd` through `act` (CR 615.1a, 615.7; 07
//! "Shields"): `add_event` picks the lowest free shield row, stages the 8-word
//! record, and `act` installs it so a subsequent `DamageDealt` batch prevents
//! damage through the existing `ShieldUse` path. Every engine call runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::replace::{self, result};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, SHIELD_PLAIN};
use gx_state::event::emit::{SHIELD_WORDS, shield_flag};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{ReplDef, class, filter, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

/// CR 615.1a, 615.7: `add_event` picks the lowest free row, `act` commits the
/// `ShieldAdd`, and a subsequent `DamageDealt` batch prevents damage and
/// reduces `remaining` (then frees the row when spent).
#[test]
fn add_event_picks_the_lowest_free_row_and_the_shield_prevents() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.seats[0].life = 20;
    g.seats[1].life = 20;

    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let src = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, bf, Cause::Create).with_b(1),
        &[],
    )
    .unwrap();

    let armed = gx_alloc::check::arm();

    // First shield takes row 0; second takes row 1.
    let placeholder = Shield {
        recipient: 0,
        source: src.to_u32(),
        remaining: 1,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS + 2];
    let ev0 = replace::add_event(&*g, &placeholder, &mut words, 0, 0).expect("row 0");
    assert_eq!(ev0.c(), 0);
    let mut pcx = PullCx::new(&Cards, &mut *x);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[ev0], &[], &words)
        .expect("act add row 0");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));

    let ev1 = replace::add_event(&*g, &placeholder, &mut words, 0, 0).expect("row 1");
    assert_eq!(ev1.c(), 1);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[ev1], &[], &words)
        .expect("act add row 1");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));

    // Free row 0 so the lowest free row is 0 again, while row 1 remains used.
    let end0 = Event::new(K::ShieldEnd, 0).with_c(0);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[end0], &[], &[])
        .expect("act end row 0");

    // Stage the prevention shield for seat 1 (remaining 5) at non-zero offset 2.
    let sh = Shield {
        recipient: 1,
        source: src.to_u32(),
        remaining: 5,
        bits_controller: 1,
        ..Shield::ZERO
    };
    let add = replace::add_event(&*g, &sh, &mut words, 2, 0).expect("lowest free row 0");
    assert_eq!(add.c(), 0, "picks lowest free row");
    assert_eq!(add.a, 2, "carries payload offset");
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[add], &[], &words)
        .expect("act add shield");
    assert!(matches!(out, Acted::Done { emitted: 1, .. }));
    assert!(g.shields[0] == sh);
    assert_eq!(g.shields_free[0] & 1, 0);

    // Deal 3 damage to seat 1: all 3 prevented, remaining falls to 2.
    let hit3 = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(1)
        .with_c(3);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit3], &[], &[])
        .expect("act hit 3");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 20, "all 3 damage prevented");
    assert_eq!(g.shields[0].remaining, 2, "remaining lowered by 3");
    assert_eq!(g.shields_free[0] & 1, 0, "shield still live");

    // Deal 4 more damage to seat 1: 2 prevented, 2 dealt, shield freed and zeroed.
    let hit4 = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(1)
        .with_c(4);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit4], &[], &[])
        .expect("act hit 4");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 18, "2 damage prevented, 2 dealt");
    assert_ne!(g.shields_free[0] & 1, 0, "spent shield freed");
    assert!(g.shields[0] == Shield::ZERO, "freed row zeroed");

    assert_eq!(armed.disarm(), 0);
}

/// When every shield row is in use (or the staging buffer is too short),
/// `add_event` returns `None`.
#[test]
fn a_full_pool_makes_no_event() {
    let mut g = Box::new(St::EMPTY);
    let sh = Shield {
        recipient: 0,
        remaining: 3,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS];
    let armed = gx_alloc::check::arm();
    // Short staging slice returns None even with free rows.
    assert_eq!(
        replace::add_event(&*g, &sh, &mut words[..SHIELD_WORDS - 1], 0, 0),
        None
    );
    assert_eq!(replace::add_event(&*g, &sh, &mut words, 1, 0), None);
    // Full pool returns None.
    g.shields_free.fill(0);
    assert_eq!(replace::add_event(&*g, &sh, &mut words, 0, 0), None);
    assert_eq!(armed.disarm(), 0);
}

const R_RESOLVES: u16 = 1;
const R_DIES: u16 = 2;

struct ReclaimProg;

impl Program for ReclaimProg {
    fn face(&self, card: u16, _: u8) -> Face {
        Cards.face(card, 0)
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_repl_routines(&self) -> bool {
        true
    }
    fn repl_routine_at(&self, rid: u16, idx: u16) -> Option<ReplDef> {
        if idx != 0 {
            return None;
        }
        let qualifier = match rid {
            R_RESOLVES => qual::RESOLVED,
            R_DIES => qual::ANY,
            _ => return None,
        };
        Some(ReplDef {
            kind: K::ZoneMove,
            zq: ZoneClass::ToGraveyard.bit(),
            qualifier,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, routine::ZONE_EXILE),
            affected: filter::SELF,
            source: filter::ANY,
        })
    }
}

#[derive(Default)]
struct EvLog(Vec<Event>);

impl FullLog for EvLog {
    fn append(&mut self, ev: &Event) {
        self.0.push(*ev);
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.0.len() as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.0.truncate(m.ring_tail as usize);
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

fn fill_shields(g: &mut St, first: &[Shield]) {
    let plain = Shield {
        recipient: 0,
        remaining: 3,
        ..Shield::ZERO
    };
    for k in 0..g.shields.len() {
        g.shields[k] = first.get(k).copied().unwrap_or(plain);
        g.shields_free[k / 32] &= !(1 << (k % 32));
    }
}

fn run_shields(
    g: &mut St,
    d: &mut Dv,
    log: &mut (dyn FullLog + 'static),
    ops: &[Instr],
) -> Result<(), ExecError> {
    let mut x = Box::new(Scratch::ZERO);
    let mut words: Vec<Op> = ops.iter().map(|i| i.encode().expect("encodes")).collect();
    words.push(Op::ZERO);
    let routine = Routine {
        ops: &words,
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 32];
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&ReclaimProg, &mut *x),
        },
    );
    ex.run::<Full, dyn FullLog, St, NoChance>(g, d, log, &mut NoChance, &routine, 20)
        .map(|_| ())
}

/// CR 400.7, 608.2n, 614.1a: on a full shield table, two `SHIELD` ops in one batch reclaim two
/// distinct dead `body_resolves` rows with `ShieldEnd` before `ShieldAdd` of each row, leave all
/// other shields intact, and roll back cleanly to the exact prior table.
#[test]
fn full_table_reclaims_gone_spell_rows_in_order_and_rolls_back() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut log = EvLog::default();
    g.header.seat_fields[0] = 4;

    let dead = |slot: u16| Shield {
        recipient: ObjRef {
            slot,
            incarnation: 1,
        }
        .to_u32(),
        remaining: 0xFFFF,
        rider: R_RESOLVES,
        flags: shield_flag::BODY,
        ..Shield::ZERO
    };
    fill_shields(&mut g, &[dead(10), dead(11)]);
    let before_rows = g.shields;
    let before_free = g.shields_free;

    let sh = Instr::new(
        Opcode::Shield,
        Arg::Imm(1),
        Arg::Imm(5),
        Arg::Imm(SHIELD_PLAIN),
    );
    let ops = [
        Instr::new(Opcode::BatchOpen, Arg::None, Arg::None, Arg::None),
        sh,
        sh,
        Instr::new(Opcode::BatchClose, Arg::None, Arg::None, Arg::None),
    ];
    let h = open_mark::<Full, dyn FullLog, St>(&mut g, &log).expect("mark");
    run_shields(&mut g, &mut d, &mut log, &ops).expect("reclaims rows 0 and 1");

    let seq: Vec<(K, u32, u16)> = log
        .0
        .iter()
        .filter_map(|e| {
            let k = e.event_kind()?;
            matches!(k, K::ShieldEnd | K::ShieldAdd).then_some((k, e.c(), e.batch))
        })
        .collect();
    assert_eq!(seq.len(), 4, "{seq:?}");
    let b = seq[0].2;
    assert_eq!(
        seq,
        vec![
            (K::ShieldEnd, 0, b),
            (K::ShieldAdd, 0, b),
            (K::ShieldEnd, 1, b),
            (K::ShieldAdd, 1, b),
        ]
    );
    assert_eq!(g.shields[0].remaining, 5);
    assert_eq!(g.shields[1].remaining, 5);
    assert_eq!(&g.shields[2..], &before_rows[2..]);

    rollback::<Full, dyn FullLog, St>(&mut g, &mut d, &mut log, h, &mut [], &[]).expect("rollback");
    assert_eq!(g.shields, before_rows, "rollback restores prior rows");
    assert_eq!(g.shields_free, before_free, "rollback restores free mask");
}

/// CR 400.7, 608.2n: a live `body_resolves` row (spell still on the stack) and a dead row of
/// another kind (`qual::ANY`) are never reclaimed; when no gone-spell row exists, `ExecStaging`
/// stays an error.
#[test]
fn full_table_never_frees_live_spell_or_other_shield_kind() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut log = EvLog::default();
    g.header.seat_fields[0] = 4;

    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let live_spell = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, stack, Cause::Create).with_b(1),
        &[],
    )
    .unwrap();
    let live_row = Shield {
        recipient: live_spell.to_u32(),
        remaining: 0xFFFF,
        rider: R_RESOLVES,
        flags: shield_flag::BODY,
        ..Shield::ZERO
    };
    let other_dead = Shield {
        recipient: ObjRef {
            slot: 12,
            incarnation: 1,
        }
        .to_u32(),
        remaining: 0xFFFF,
        rider: R_DIES,
        flags: shield_flag::BODY,
        ..Shield::ZERO
    };
    fill_shields(&mut g, &[live_row, other_dead]);
    let ops = [Instr::new(
        Opcode::Shield,
        Arg::Imm(1),
        Arg::Imm(5),
        Arg::Imm(SHIELD_PLAIN),
    )];
    let err = run_shields(&mut g, &mut d, &mut log, &ops).expect_err("must stall");
    assert!(matches!(err, ExecError::Staging(_)), "{err:?}");
    assert_eq!(g.shields[0], live_row);
    assert_eq!(g.shields[1], other_dead);
}
