//! The flush check over the pool: every compiled routine of every card of the
//! pinned release (spell, activated abilities, triggers, of every face) is
//! walked, and an op the engine refuses in an open batch (exec `NeedsFlush`)
//! that sits between `BATCH_OPEN` and `BATCH_CLOSE` is a finding, named by
//! Oracle id. The scan is linear over the ops, so a jump over the op does not
//! excuse it. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::{lower, ogram};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use std::collections::BTreeSet;

/// `MOVE` position code of "shuffled in" (gx-core `exec::codes::position`).
const SHUFFLED_IN: u16 = 2;

/// Whether the engine refuses `i` while a batch is open: the ops that call
/// `need_flush` (`gx-core/src/exec`), and the shuffled-in `MOVE`.
fn needs_flush(i: &Instr) -> bool {
    match i.op {
        Opcode::MoveSet
        | Opcode::CollectNext
        | Opcode::LinkedSet
        | Opcode::Delay
        | Opcode::Reflex
        | Opcode::Unearth
        | Opcode::Foretell
        | Opcode::Plot
        | Opcode::Meld
        | Opcode::ImpulseExile
        | Opcode::Shuffle
        | Opcode::Cast
        | Opcode::CopyStackObject
        | Opcode::CopyStackObjectSame
        | Opcode::CopyStackObjectTo
        | Opcode::CopyStackObjectExcept
        | Opcode::CopyCard
        | Opcode::CopyOfCard
        | Opcode::OrderCopies
        | Opcode::ChangeTargets
        | Opcode::MustChangeTarget
        | Opcode::Hideaway
        | Opcode::Hidden
        | Opcode::EndTurn
        | Opcode::EndCombat => true,
        Opcode::Move => matches!(i.args[1], Arg::Imm(z) if z >> 8 == SHUFFLED_IN && z & 0xFF == 0),
        _ => false,
    }
}

/// The ops of `ops` that need a flush while a batch is open, by opcode.
fn findings(ops: &[Op]) -> Vec<Opcode> {
    let mut open = false;
    let mut out = Vec::new();
    for o in ops {
        let i = Instr::decode(*o).expect("a compiled op decodes");
        match i.op {
            Opcode::BatchOpen => open = true,
            Opcode::BatchClose => open = false,
            _ if open && needs_flush(&i) => out.push(i.op),
            _ => {}
        }
    }
    out
}

#[test]
fn no_routine_meets_an_open_batch_it_needs_flushed() {
    let Some(dir) = ogram::default_dir() else {
        println!("flush pool: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    let mut bad = BTreeSet::new();
    for l in run.cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let Ok(rows) = gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, &st)
        else {
            continue;
        };
        for r in &rows {
            let routines = std::iter::once(&r.ops)
                .chain(r.abilities.iter().map(|a| &a.ops))
                .chain(r.triggers.iter().map(|t| &t.ops));
            for ops in routines {
                for op in findings(ops) {
                    bad.insert(format!("{} {op:?}", l.oracle_id));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} op(s) meet an open batch they need flushed (Oracle id, op):\n{}",
        bad.len(),
        bad.iter().cloned().collect::<Vec<_>>().join("\n")
    );
}
