//! CR 205.4e: `exec`'s `CAST` op asks whether the routine's controller
//! controls a phased-in legendary creature or planeswalker by pulling `chars`.
//! A view-pool capacity stall there is a counted `Capacity::View` stall, never
//! a silent "no legend" that drops the candidate (#1398 item 16; `docs/hld/
//! 04-control-stack.md` "Failure modes"; D5).
//!
//! The world is the capacity-stall harness's (`common::view_stall`): one
//! battlefield permanent whose layer-4 `AddSubtypes` static overflows
//! `ChEntry`'s subtype cells, so any stale `Pull(ViewId::Chars)` fails. The
//! routine's one set register holds the slot of a legendary sorcery, so
//! `CAST` reaches the legend check before it casts anything. Every engine
//! call runs armed with zero allocations.

gx_alloc::install!();

mod common;

use common::view_stall::{
    LEGEND_SORCERY_CARD, Never, OVERFLOW_CARD, OverflowProgram, Quiet, assert_chars_overflow,
    base_world, create_in,
};
use gx_core::control::{StepError, exec_error, is_stall};
use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::Event;
use gx_state::event::emit::{RESOLVE_KIND, set_tail};
use gx_state::journal::{Capacity, CapacityExceeded, Full};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::derive::PullCx;

/// Writes a `Resolve` tail head at frame byte 0 with one set register (`k`
/// = 1) holding `spell`'s slot, and returns the tail head's offset (what
/// `resolve.rs` puts in `Exec::sets`).
fn set_tail_head(g: &mut n4::Store, spell: ObjRef) -> u16 {
    g.frames[0] = RESOLVE_KIND;
    g.frames[set_tail::K] = 1;
    let at = set_tail::SETS + usize::from(spell.slot) / 8;
    g.frames[at] |= 1 << (spell.slot % 8);
    0
}

/// Runs `CAST s0, #0, #65535` — the whole set, no flags, no mana-value cap —
/// over the frame tail at `sets`.
fn run_cast(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    sets: u16,
) -> Result<Done, ExecError> {
    let ops = [Instr::new(
        Opcode::Cast,
        Arg::Imm(0),
        Arg::Imm(0),
        Arg::Imm(u16::MAX),
    )];
    let mut words: Vec<Op> = ops.iter().map(|i| i.encode().expect("encodes")).collect();
    words.push(Op::ZERO);
    let routine = Routine {
        ops: &words,
        consts: &[],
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
        ex.sets = Some(sets);
        ex.run::<Full, Quiet, n4::Store, Never>(g, d, &mut Quiet, &mut Never, &routine, 16)
    };
    assert_eq!(armed.disarm(), 0, "exec run must not allocate");
    res
}

/// Site `sets.rs` (`controls_legend`): a `CAST` of a legendary sorcery whose
/// `chars` pull stalls returns a counted `Capacity::View` stall, not
/// `Ok(false)` and a skipped candidate.
#[test]
fn a_stall_in_the_cast_legend_check_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _overflow = create_in(&mut g, &mut d, OVERFLOW_CARD, 0, zone::battlefield(4));
    let spell = create_in(&mut g, &mut d, LEGEND_SORCERY_CARD, 0, zone::hand(0));
    assert_chars_overflow(&g, &mut d, &mut x);
    let sets = set_tail_head(&mut g, spell);

    let res = run_cast(&mut g, &mut d, &mut x, sets);
    let err = match res {
        Err(e) => e,
        Ok(done) => panic!("expected a view capacity stall, got Ok({done:?})"),
    };
    let step = exec_error(err, 0);
    assert!(
        is_stall(&step),
        "expected a counted stall, got {step:?} from {err:?}"
    );
    assert!(
        matches!(
            step,
            StepError::Stall(CapacityExceeded {
                what: Capacity::View,
                ..
            })
        ),
        "expected Capacity::View, got {step:?} from {err:?}"
    );
    // The stall happens before the cast: the candidate is still in the set.
    assert!(
        g.frames[set_tail::SETS + usize::from(spell.slot) / 8] & (1 << (spell.slot % 8)) != 0,
        "the candidate stays in the set"
    );
}
