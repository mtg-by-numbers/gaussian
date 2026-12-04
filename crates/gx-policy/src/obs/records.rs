//! Typed, `Copy`, fixed-size observability records.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); trace v2
//! record grammar in [`crate::obs::text`] and `gx_oracle::trace`.
//!
//! Every record is a plain `Copy` value with fixed arrays so building and
//! passing a record allocates nothing. None of these records ever enter a
//! parity trace's rolling digest (`D`, `S`, and `E` lines only).

use crate::{Info, Tier};

/// Maximum rollout answers carried by one [`RolloutRec`].
pub const MAX_ROLLOUT_ANSWERS: usize = 64;

/// Maximum seats carried by a value vector (`value[..seats]`).
pub const MAX_VALUE_SEATS: usize = 8;

/// What a [`crate::Policy`] can report about its last `choose` call.
///
/// Returned by [`crate::Policy::note`], which is non-generic so `Policy`
/// remains object safe (`dyn Policy`). Policies without an evaluator return
/// [`Note::NONE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// Evaluator calls made during the decision.
    pub evals: u16,
    /// Batch size used (`1` for unbatched).
    pub batch: u16,
    /// Dispatch level that ran (`0` for scalar / none).
    pub level: u8,
    /// Per-relative-seat value estimates in Q16 fixed point (`65_536` = certain win).
    pub value: [i32; MAX_VALUE_SEATS],
    /// Number of valid entries in `value` (`0..=8`).
    pub seats: u8,
    /// Top-1 and top-2 action logits in Q16 fixed point.
    pub top: [i32; 2],
    /// Bitmask of populated flags ([`Note::HAS_EVAL`], [`Note::INEXACT`]).
    pub has: u8,
}

impl Note {
    /// Empty note: no evaluator ran, deterministic (`exact = true`), level `0`.
    pub const NONE: Note = Note {
        evals: 0,
        batch: 0,
        level: 0,
        value: [0; MAX_VALUE_SEATS],
        seats: 0,
        top: [0; 2],
        has: 0,
    };

    /// Flag bit in [`Note::has`]: the policy ran an evaluation (`V` record).
    pub const HAS_EVAL: u8 = 1 << 0;

    /// Flag bit in [`Note::has`]: the decision used an inexact (e.g. float)
    /// evaluator rather than the integer determinism contract.
    pub const INEXACT: u8 = 1 << 1;

    /// Flag bit in [`Note::has`]: a fixed board table overflowed and the
    /// policy answered with its fallback (HB2).
    pub const OVERFLOW: u8 = 1 << 2;

    /// Returns `true` when this note carries an evaluation to emit as an
    /// [`EvalRec`].
    pub const fn has_eval(&self) -> bool {
        (self.has & Self::HAS_EVAL) != 0
    }

    /// Returns `true` when the decision obeyed the integer determinism
    /// contract.
    pub const fn is_exact(&self) -> bool {
        (self.has & Self::INEXACT) == 0
    }
}

impl Default for Note {
    fn default() -> Self {
        Self::NONE
    }
}

/// Per-decision policy record (`A` line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecisionRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Answering seat (absolute).
    pub seat: u8,
    /// Policy name (`Info::name`).
    pub policy: &'static str,
    /// Deterministic policy digest (info plus net/encoder hash when present).
    pub digest: u64,
    /// Chosen native action index.
    pub native: u16,
    /// Number of legal options offered.
    pub n: u16,
    /// Dispatch level that ran (`0` for scalar / none).
    pub level: u8,
    /// `true` when the decision obeyed the integer determinism contract.
    pub exact: bool,
}

/// Per-decision evaluator summary record (`V` line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvalRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Evaluator calls made for this decision.
    pub evals: u16,
    /// Batch size used (`1` for unbatched).
    pub batch: u16,
    /// Top-1 and top-2 action logits in Q16 fixed point.
    pub top: [i32; 2],
    /// Per-relative-seat value estimates in Q16 fixed point.
    pub value: [i32; MAX_VALUE_SEATS],
    /// Number of valid entries in `value` (`0..=8`).
    pub seats: u8,
}

impl EvalRec {
    /// Valid slice of per-seat Q16 values (`value[..seats]`).
    pub fn values(&self) -> &[i32] {
        let n = usize::from(self.seats).min(MAX_VALUE_SEATS);
        &self.value[..n]
    }
}

/// Per-decision search summary record (`Q` line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Simulation budget requested.
    pub budget_sims: u32,
    /// Simulations completed.
    pub sims_done: u32,
    /// Tree nodes allocated / expanded.
    pub nodes: u32,
    /// Maximum tree depth reached.
    pub max_depth: u16,
    /// Total rollout decisions taken across simulations.
    pub rollout_decisions: u32,
    /// Evaluator calls made during search.
    pub evals: u32,
    /// Evaluator batches submitted during search.
    pub batches: u32,
    /// `true` if a stop condition ended search early (fallback to prior).
    pub truncated: bool,
    /// Stop reason code (`0` = budget exhausted).
    pub stop: u8,
    /// Search root seed.
    pub seed: u64,
}

/// Per-child search summary record (`K` line, top-k root children).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Rank among reported children (`0` = best).
    pub rank: u16,
    /// Legal-list option index.
    pub option: u16,
    /// Canonical action `u64` (`0` when not mapped).
    pub action: u64,
    /// Simulation visits to this child.
    pub visits: u32,
    /// Mean backed-up value in Q16 fixed point.
    pub mean_q16: i32,
    /// Prior value / probability in Q16 fixed point.
    pub prior_q16: i32,
}

/// Deterministic work counters (`W` line; never wall time or host instructions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Encoder cells written.
    pub cells: u64,
    /// Multiply-accumulate operations executed.
    pub macs: u64,
    /// Kernel calls executed.
    pub kernel_calls: u64,
}

/// Verbose rollout trace record (`R` line): one simulation's answers (up to 64).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RolloutRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Simulation index within the search.
    pub sim: u32,
    /// Number of valid answers in `answers` (`0..=64`).
    pub len: u8,
    /// Native action indices taken during the rollout (`answers[..len]`).
    pub answers: [u16; MAX_ROLLOUT_ANSWERS],
}

impl RolloutRec {
    /// Builds a [`RolloutRec`] by copying up to [`MAX_ROLLOUT_ANSWERS`] items
    /// from `src`.
    pub fn from_slice(g: u32, k: u32, sim: u32, src: &[u16]) -> Self {
        let mut answers = [0u16; MAX_ROLLOUT_ANSWERS];
        let n = src.len().min(MAX_ROLLOUT_ANSWERS);
        answers[..n].copy_from_slice(&src[..n]);
        Self {
            g,
            k,
            sim,
            len: n as u8,
            answers,
        }
    }

    /// Valid slice of rollout answers (`answers[..len]`).
    pub fn answers_slice(&self) -> &[u16] {
        let n = usize::from(self.len).min(MAX_ROLLOUT_ANSWERS);
        &self.answers[..n]
    }
}

/// Shadow-policy comparison record (`H` line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Name of the shadow policy.
    pub policy: &'static str,
    /// Native action index chosen by the shadow policy.
    pub chosen: u16,
    /// Deciding seat's value estimate in Q16 fixed point (`0` when none).
    pub value: i32,
    /// `true` when the shadow policy chose the same action as the primary policy.
    pub agree: bool,
}

/// Driver-only wall-clock timing record (`T` line).
///
/// Never emitted by any library crate and excluded from every digest and
/// rolling hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingRec {
    /// Game index.
    pub g: u32,
    /// Decision ordinal.
    pub k: u32,
    /// Elapsed nanoseconds measured by the driver.
    pub nanos: u64,
}

/// FNV-1a 64-bit offset basis (shared with `gx-encode::schema` and
/// `gx-oracle::canon`).
const FNV1A_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64-bit prime.
const FNV1A_PRIME: u64 = 0x0000_0100_0000_01b3;

const fn fnv1a_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(FNV1A_PRIME);
        i += 1;
    }
    h
}

/// Deterministic FNV-1a 64-bit digest of a policy's [`Info`].
///
/// Allocates nothing and runs in constant time over the policy's static
/// metadata.
pub const fn info_digest(info: &Info) -> u64 {
    let tier = match info.tier {
        Tier::Baseline => 0u8,
        Tier::Experimental => 1u8,
    };
    let h = fnv1a_bytes(FNV1A_OFFSET, info.name.as_bytes());
    let tail = [
        0xff,
        tier,
        info.needs_autopay as u8,
        info.needs_chars as u8,
        (info.memory_bytes & 0xff) as u8,
        (info.memory_bytes >> 8) as u8,
    ];
    fnv1a_bytes(h, &tail)
}
