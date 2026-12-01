//! The turn plan walk (`turn::plan_next`) over inserted steps and phases:
//! paired extra phases keep their order (CR 500.8), a step added inside an
//! inserted phase runs right after its step (500.9), nothing queued after a
//! skipped or dropped step runs (500.11, 508.8), and skip bits reach
//! inserted steps and phases too (500.11). REVIEW-224 F4 and F5;
//! docs/hld/04-control-stack.md "Turn sequencing". The walk is pure and
//! allocates nothing.

gx_alloc::install!();

use gx_core::control::step::{PHASE, id, phase};
use gx_core::control::turn::{ENTRY, LAST_NONE, Next, PSTEP, Plan, Pos, plan_next, skip};

const COMBAT: u8 = PHASE | phase::COMBAT;
const MAIN2: u8 = PHASE | phase::MAIN2;

fn plan(entries: &[(u8, u8)]) -> Plan {
    let mut inserted = [0u8; 16];
    for (i, &(e, after)) in entries.iter().enumerate() {
        inserted[2 * i] = e;
        inserted[2 * i + 1] = after;
    }
    Plan {
        skips: 0,
        n_ins: entries.len() as u8,
        inserted,
        no_first_draw: false,
        attackers: false,
    }
}

/// Who ran a pushed step: `None` for the base plan, else the entry.
fn owner(last: u8) -> Option<u8> {
    if last & PSTEP != 0 {
        Some((last >> 4) & 7)
    } else if last & ENTRY != 0 {
        Some(last & 7)
    } else {
        None
    }
}

/// Walks a whole turn: (step, owner) per push; a skip clears its bit and is
/// recorded as `(0xF0 | bit, None)`. `hook` may change the plan after each
/// push.
fn walk(p: &mut Plan, mut hook: impl FnMut(&mut Plan, u8)) -> Vec<(u8, Option<u8>)> {
    let mut pos = Pos {
        base: 0,
        last: LAST_NONE,
        done: 0,
        prog: 0,
    };
    let mut out = Vec::with_capacity(64);
    let armed = gx_alloc::check::arm();
    for _ in 0..64 {
        match plan_next(&mut pos, p) {
            Next::Push(s) => {
                out.push((s, owner(pos.last)));
                hook(p, s);
            }
            Next::Skip(bit) => {
                let shift = 3 * bit;
                let cur = (p.skips >> shift) & 7;
                p.skips = (p.skips & !(7 << shift)) | (cur.saturating_sub(1) << shift);
                out.push((0xF0 | bit, None));
            }
            Next::End => break,
        }
    }
    assert_eq!(armed.disarm(), 0);
    out
}

const C: [u8; 3] = [id::BEGIN_COMBAT, id::ATTACKERS, id::END_COMBAT];

fn base(steps: &[u8]) -> Vec<(u8, Option<u8>)> {
    steps.iter().map(|&s| (s, None)).collect()
}

fn by(e: u8, steps: &[u8]) -> Vec<(u8, Option<u8>)> {
    steps.iter().map(|&s| (s, Some(e))).collect()
}

/// Two "an additional combat phase followed by an additional main phase"
/// effects in the first main phase: the newest pair runs first, each main
/// phase right after its own combat (CR 500.8), then the base combat.
#[test]
fn paired_extra_phases_keep_their_order() {
    let mut p = plan(&[
        (COMBAT, id::MAIN1),
        (MAIN2, COMBAT),
        (COMBAT, id::MAIN1),
        (MAIN2, COMBAT),
    ]);
    let got = walk(&mut p, |_, _| {});
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    want.extend(by(2, &C));
    want.extend(by(3, &[id::MAIN2]));
    want.extend(by(0, &C));
    want.extend(by(1, &[id::MAIN2]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// A step added during an inserted combat phase, after its declare
/// attackers step, runs right after that step and the phase goes on
/// (CR 500.9); it is not dropped.
#[test]
fn a_step_added_inside_an_inserted_phase_runs_after_its_step() {
    let mut p = plan(&[(COMBAT, id::MAIN1)]);
    let got = walk(&mut p, |p, s| {
        if s == id::ATTACKERS && p.n_ins == 1 {
            p.inserted[2] = id::END_COMBAT;
            p.inserted[3] = id::ATTACKERS;
            p.n_ins = 2;
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    want.extend(by(0, &[id::BEGIN_COMBAT, id::ATTACKERS]));
    want.extend(by(1, &[id::END_COMBAT]));
    want.extend(by(0, &[id::END_COMBAT]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// A skipped draw step did not exist (CR 500.11): the upkeep queued after
/// it does not run. With no attackers the blockers and damage steps are
/// dropped (508.8), and a step queued after combat damage does not run.
#[test]
fn nothing_queued_after_a_step_that_did_not_happen_runs() {
    let mut p = plan(&[(id::UPKEEP, id::DRAW), (id::MAIN2, id::DAMAGE)]);
    p.skips = 1 << (3 * skip::DRAW);
    let got = walk(&mut p, |_, _| {});
    let mut want = base(&[id::UNTAP, id::UPKEEP]);
    want.push((0xF0 | skip::DRAW, None));
    want.extend(base(&[id::MAIN1]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// "Skip your next upkeep" set during the upkeep drops the next upkeep even
/// when it is an inserted one, and "skip your next combat phase" drops an
/// inserted combat phase before the base one (CR 500.11).
#[test]
fn skip_bits_reach_inserted_steps_and_phases() {
    let mut p = plan(&[(id::UPKEEP, id::DRAW), (COMBAT, id::MAIN1)]);
    let got = walk(&mut p, |p, s| {
        if s == id::UPKEEP && p.skips == 0 && p.n_ins == 2 {
            p.skips = (1 << (3 * skip::UPKEEP)) | (1 << (3 * skip::COMBAT));
            p.n_ins = 2;
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW]);
    want.push((0xF0 | skip::UPKEEP, None));
    want.extend(base(&[id::MAIN1]));
    want.push((0xF0 | skip::COMBAT, None));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}
