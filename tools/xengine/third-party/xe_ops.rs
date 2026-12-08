//! The driver's measurement hooks (B3), for the engine-only instruction count and the copy, fork and undo
//! costs. Compiled only inside the engine's checkout on the quarantine box, like `xengine.rs`; gaussian's
//! driver has the same three wrappers and the same `--ops` rule (`crates/gx-bench/examples/xengine/xe_ops.rs`).
//!
//! - `xe_engine_step` wraps every call that moves the engine: the deal and each answer. Callgrind's
//!   `--toggle-collect='*xe_engine_step*'` counts the engine and nothing of the driver; DHAT's allocation
//!   stacks are split the same way (`tools/xengine/parity/matched.py dhat`).
//! - `--ops 25,50,75` stops each game at the first priority request posed once that share of its canonical
//!   decisions is made (its count read from a first, unmeasured play of the same game) and runs each op
//!   `--ops-reps` times (default 1000): `xe_op_copy` a whole copy (the engine's `Clone`, dropped),
//!   `xe_op_fork` the engine's search fork (dropped), `xe_op_undo` one rollback to the request after a pass
//!   was answered. The game then goes on from that request as it would have, so its trace is unchanged.
//!
//! Time is CPU time (`xe_files::cpu_ns`, as gaussian's driver reads it) around each op's loop: copy and fork
//! per op, undo with the pass answered before it. Callgrind's toggle on each op is the per-op count.

use std::hint::black_box;

use crate::xe_files::cpu_ns;

use third_party_engine::*;

/// Runs one call into the engine; the name is what Callgrind's toggle and the DHAT split look for.
#[inline(never)]
pub fn xe_engine_step<R>(f: impl FnOnce() -> R) -> R {
    f()
}

#[inline(never)]
fn xe_op_copy(game: &Game) {
    black_box(black_box(game).clone());
}

#[inline(never)]
fn xe_op_fork(game: &Game) {
    black_box(black_box(game).fork_for_search());
}

#[inline(never)]
fn xe_op_undo(game: &mut Game, at: tree::NodeId) {
    game.rollback(black_box(at));
}

/// The ops run's settings and totals: per op (copy, fork, undo) how many ran and their CPU nanoseconds.
pub struct Ops {
    pub at: Vec<u32>,
    pub reps: u32,
    pub n: [u64; 3],
    pub ns: [u64; 3],
}

fn since(t: Option<u64>) -> u64 {
    match (t, cpu_ns()) {
        (Some(a), Some(b)) => b.saturating_sub(a),
        _ => 0,
    }
}

impl Ops {
    /// `25,50,75`: each a share of the game's canonical decisions, 0 to 100.
    pub fn parse(s: &str, reps: u32) -> Result<Ops, String> {
        let at = s
            .split(',')
            .map(|p| p.trim().parse::<u32>().ok().filter(|&v| v <= 100).ok_or(format!("--ops {s}: percentages 0-100, comma-separated")))
            .collect::<Result<Vec<u32>, String>>()?;
        Ok(Ops { at, reps, n: [0; 3], ns: [0; 3] })
    }

    /// The canonical decision counts that stop a game of `total` canonical decisions, ascending.
    pub fn targets(&self, total: u32) -> Vec<u32> {
        let mut t: Vec<u32> = self.at.iter().map(|&p| (u64::from(total) * u64::from(p) / 100) as u32).collect();
        t.sort_unstable();
        t
    }

    /// Runs each op `reps` times on `game`, which waits on a priority request; leaves it waiting on that request.
    pub fn run(&mut self, game: &mut Game) -> Result<(), String> {
        let t = cpu_ns();
        for _ in 0..self.reps {
            xe_op_copy(game);
        }
        self.ns[0] += since(t);
        let t = cpu_ns();
        for _ in 0..self.reps {
            xe_op_fork(game);
        }
        self.ns[1] += since(t);
        let at = game.checkpoint();
        let t = cpu_ns();
        for _ in 0..self.reps {
            let r = game.pending().cloned().ok_or("ops: no request to undo past")?;
            game.answer(r.id, r.player, Answer::Pass).map_err(|Rejected(why)| format!("ops: pass refused: {why}"))?;
            xe_op_undo(game, at);
        }
        self.ns[2] += since(t);
        for n in self.n.iter_mut() {
            *n += u64::from(self.reps);
        }
        Ok(())
    }

    /// The stdout JSON's `ops` field.
    pub fn json(&self) -> String {
        let names = ["copy", "fork", "undo"];
        let parts: Vec<String> = (0..3).map(|i| format!("\"{}\":{{\"n\":{},\"cpu_ns\":{}}}", names[i], self.n[i], self.ns[i])).collect();
        format!(",\"ops\":{{{}}}", parts.join(","))
    }
}
