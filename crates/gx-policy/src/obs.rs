//! Generic observability sink and trace v2 records for decisions, evaluations,
//! and search.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! Everything a policy, evaluator, or search reports goes through one generic
//! [`Sink`] type parameter with a compile-time `const ON: bool` switch.
//! [`NoSink`] is a zero-sized type with `ON = false`, so `if K::ON { ... }`
//! compiles out completely when nobody observes, and nothing here touches any
//! core crate (`gx-state`, `gx-view`, `gx-core`, `gx-prog`).

pub mod records;
pub mod text;

use core::fmt;

use crate::seed::splitmix64;

pub use records::{
    ChildRec, DecisionRec, EvalRec, MAX_ROLLOUT_ANSWERS, MAX_VALUE_SEATS, Note, RolloutRec,
    SearchRec, ShadowRec, TimingRec, WorkRec, info_digest,
};

/// Generic sink for decision, evaluation, search, work, rollout, and shadow
/// records.
///
/// Callers gate record construction behind `if K::ON { ... }`. With [`NoSink`]
/// (`ON = false`), every call site eliminates the branch and record assembly
/// at compile time.
pub trait Sink {
    const ON: bool;
    fn decision(&mut self, _: &DecisionRec) {}
    fn eval(&mut self, _: &EvalRec) {}
    fn search(&mut self, _: &SearchRec) {}
    fn child(&mut self, _: &ChildRec) {}
    fn work(&mut self, _: &WorkRec) {}
    fn rollout(&mut self, _: &RolloutRec) {}
    fn shadow(&mut self, _: &ShadowRec) {}
}

impl<K: Sink> Sink for &mut K {
    const ON: bool = K::ON;

    fn decision(&mut self, r: &DecisionRec) {
        (**self).decision(r);
    }

    fn eval(&mut self, r: &EvalRec) {
        (**self).eval(r);
    }

    fn search(&mut self, r: &SearchRec) {
        (**self).search(r);
    }

    fn child(&mut self, r: &ChildRec) {
        (**self).child(r);
    }

    fn work(&mut self, r: &WorkRec) {
        (**self).work(r);
    }

    fn rollout(&mut self, r: &RolloutRec) {
        (**self).rollout(r);
    }

    fn shadow(&mut self, r: &ShadowRec) {
        (**self).shadow(r);
    }
}

/// Zero-sized sink that discards everything at compile time (`ON = false`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoSink;

impl Sink for NoSink {
    const ON: bool = false;
}

/// Deterministic `u64` sum counters over observed records (`ON = true`).
///
/// Each counter accumulates from one record kind so emitting `A`, `V`, `Q`,
/// and `W` for the same decision never double-counts:
/// - [`DecisionRec`] -> `decisions`
/// - [`EvalRec`] -> `evals`, `eval_rows` (`evals * batch.max(1)`)
/// - [`SearchRec`] -> `sims`, `nodes`, `rollout_decisions`, `batches`, `truncations`
/// - [`WorkRec`] -> `cells`, `macs`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Total decisions observed.
    pub decisions: u64,
    /// Total evaluator calls observed (`EvalRec::evals`).
    pub evals: u64,
    /// Total observation rows evaluated (`EvalRec::evals * batch.max(1)`).
    pub eval_rows: u64,
    /// Total evaluator batches submitted during search (`SearchRec::batches`).
    pub batches: u64,
    /// Total simulations completed (`SearchRec::sims_done`).
    pub sims: u64,
    /// Total search tree nodes expanded (`SearchRec::nodes`).
    pub nodes: u64,
    /// Total rollout decisions executed (`SearchRec::rollout_decisions`).
    pub rollout_decisions: u64,
    /// Total searches stopped early (`SearchRec::truncated`).
    pub truncations: u64,
    /// Total encoder cells written (`WorkRec::cells`).
    pub cells: u64,
    /// Total multiply-accumulate operations executed (`WorkRec::macs`).
    pub macs: u64,
}

impl Counters {
    /// Zeroed counters.
    pub const fn new() -> Self {
        Self {
            decisions: 0,
            evals: 0,
            eval_rows: 0,
            batches: 0,
            sims: 0,
            nodes: 0,
            rollout_decisions: 0,
            truncations: 0,
            cells: 0,
            macs: 0,
        }
    }
}

impl Sink for Counters {
    const ON: bool = true;

    fn decision(&mut self, _r: &DecisionRec) {
        self.decisions += 1;
    }

    fn eval(&mut self, r: &EvalRec) {
        self.evals += u64::from(r.evals);
        self.eval_rows += u64::from(r.evals) * u64::from(r.batch.max(1));
    }

    fn search(&mut self, r: &SearchRec) {
        self.sims += u64::from(r.sims_done);
        self.nodes += u64::from(r.nodes);
        self.rollout_decisions += u64::from(r.rollout_decisions);
        self.batches += u64::from(r.batches);
        self.truncations += u64::from(r.truncated);
    }

    fn work(&mut self, r: &WorkRec) {
        self.cells += r.cells;
        self.macs += r.macs;
    }
}

/// Formats each received record as one newline-terminated trace v2 TSV line
/// into a borrowed [`core::fmt::Write`] buffer (`ON = true`).
pub struct TraceSink<'b, W: fmt::Write> {
    out: &'b mut W,
    failed: bool,
}

impl<'b, W: fmt::Write> TraceSink<'b, W> {
    /// Wraps `out` to receive TSV lines.
    pub fn new(out: &'b mut W) -> Self {
        Self { out, failed: false }
    }

    /// Returns `true` if any write to the underlying buffer returned an error.
    pub const fn failed(&self) -> bool {
        self.failed
    }

    /// Releases the borrowed writer.
    pub fn into_inner(self) -> &'b mut W {
        self.out
    }

    /// Driver-only helper to append a `T` timing line. Timing lines are never
    /// emitted by library code and are excluded from every digest and rolling
    /// hash.
    pub fn write_timing(&mut self, r: &TimingRec) {
        self.emit(|w| text::write_timing(w, r));
    }

    fn emit(&mut self, f: impl FnOnce(&mut W) -> fmt::Result) {
        if f(self.out).is_err() || self.out.write_char('\n').is_err() {
            self.failed = true;
        }
    }
}

impl<W: fmt::Write> Sink for TraceSink<'_, W> {
    const ON: bool = true;

    fn decision(&mut self, r: &DecisionRec) {
        self.emit(|w| text::write_decision(w, r));
    }

    fn eval(&mut self, r: &EvalRec) {
        self.emit(|w| text::write_eval(w, r));
    }

    fn search(&mut self, r: &SearchRec) {
        self.emit(|w| text::write_search(w, r));
    }

    fn child(&mut self, r: &ChildRec) {
        self.emit(|w| text::write_child(w, r));
    }

    fn work(&mut self, r: &WorkRec) {
        self.emit(|w| text::write_work(w, r));
    }

    fn rollout(&mut self, r: &RolloutRec) {
        self.emit(|w| text::write_rollout(w, r));
    }

    fn shadow(&mut self, r: &ShadowRec) {
        self.emit(|w| text::write_shadow(w, r));
    }
}

/// Deterministic decision-level sampler wrapping another [`Sink`].
///
/// Forwards all records of decision `k` when `every > 0` and
/// `splitmix64(seed ^ salt ^ k) % every == 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sampled<K> {
    pub inner: K,
    pub seed: u64,
    pub every: u32,
    pub salt: u64,
}

impl<K> Sampled<K> {
    /// Builds a deterministic sampler forwarding roughly `1 / every` decisions.
    pub const fn new(inner: K, seed: u64, every: u32, salt: u64) -> Self {
        Self {
            inner,
            seed,
            every,
            salt,
        }
    }

    /// Returns `true` when decision `k` is selected (`false` when `every == 0`).
    pub const fn takes(&self, k: u32) -> bool {
        if self.every == 0 {
            return false;
        }
        splitmix64(self.seed ^ self.salt ^ (k as u64)).is_multiple_of(self.every as u64)
    }
}

impl<K: Sink> Sink for Sampled<K> {
    const ON: bool = K::ON;

    fn decision(&mut self, r: &DecisionRec) {
        if K::ON && self.takes(r.k) {
            self.inner.decision(r);
        }
    }

    fn eval(&mut self, r: &EvalRec) {
        if K::ON && self.takes(r.k) {
            self.inner.eval(r);
        }
    }

    fn search(&mut self, r: &SearchRec) {
        if K::ON && self.takes(r.k) {
            self.inner.search(r);
        }
    }

    fn child(&mut self, r: &ChildRec) {
        if K::ON && self.takes(r.k) {
            self.inner.child(r);
        }
    }

    fn work(&mut self, r: &WorkRec) {
        if K::ON && self.takes(r.k) {
            self.inner.work(r);
        }
    }

    fn rollout(&mut self, r: &RolloutRec) {
        if K::ON && self.takes(r.k) {
            self.inner.rollout(r);
        }
    }

    fn shadow(&mut self, r: &ShadowRec) {
        if K::ON && self.takes(r.k) {
            self.inner.shadow(r);
        }
    }
}

/// Fan-out sink forwarding every record to both `a` and `b`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tee<A, B> {
    pub a: A,
    pub b: B,
}

impl<A, B> Tee<A, B> {
    /// Combines two sinks into one.
    pub const fn new(a: A, b: B) -> Self {
        Self { a, b }
    }
}

impl<A: Sink, B: Sink> Sink for Tee<A, B> {
    const ON: bool = A::ON || B::ON;

    fn decision(&mut self, r: &DecisionRec) {
        if A::ON {
            self.a.decision(r);
        }
        if B::ON {
            self.b.decision(r);
        }
    }

    fn eval(&mut self, r: &EvalRec) {
        if A::ON {
            self.a.eval(r);
        }
        if B::ON {
            self.b.eval(r);
        }
    }

    fn search(&mut self, r: &SearchRec) {
        if A::ON {
            self.a.search(r);
        }
        if B::ON {
            self.b.search(r);
        }
    }

    fn child(&mut self, r: &ChildRec) {
        if A::ON {
            self.a.child(r);
        }
        if B::ON {
            self.b.child(r);
        }
    }

    fn work(&mut self, r: &WorkRec) {
        if A::ON {
            self.a.work(r);
        }
        if B::ON {
            self.b.work(r);
        }
    }

    fn rollout(&mut self, r: &RolloutRec) {
        if A::ON {
            self.a.rollout(r);
        }
        if B::ON {
            self.b.rollout(r);
        }
    }

    fn shadow(&mut self, r: &ShadowRec) {
        if A::ON {
            self.a.shadow(r);
        }
        if B::ON {
            self.b.shadow(r);
        }
    }
}
