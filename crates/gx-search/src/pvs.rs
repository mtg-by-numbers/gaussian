//! `gx-search::pvs`: PIMC Principal Variation Search for deep tactical lines.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod trigger;
pub mod tt;

pub use trigger::{TacticalTrigger, TriggerConfig, TriggerReason, should_deepen};
pub use tt::{Bound, PvsTt, TtEntry, position_key};

use gx_core::control::Decision;
use gx_encode::facts::CardFacts;
use gx_encode::view::{Board, Pending, SeatView};
use gx_infer::model::{Heads, Model, Out as ModelOut, Scratch as InferScratch, Shape};
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use crate::determinise::{Dv, St};
use crate::eval::Evaluator;
use crate::sim::leaf::{self, Leaf, POT};

pub const MAX_DEPTH: usize = 32;
pub const MAX_ROOT_SCORES: usize = 64;
pub const SCORE_WIN: i32 = 30_000;
pub const SCORE_MATE_THRESH: i32 = 29_000;
pub const SCORE_MAX_EVAL: i32 = 28_000;
pub const SCORE_INF: i32 = 31_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PvsConfig {
    pub max_depth: u8,
    pub q_max_depth: u8,
    pub node_budget: u64,
    pub worlds: u32,
    pub max_branch: u16,
    pub q_max_branch: u16,
    pub aspiration_window: i32,
    pub use_tt: bool,
    pub use_pvs: bool,
    pub skip_mana_abilities: bool,
    pub exact_root_scores: bool,
}

impl Default for PvsConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}
impl PvsConfig {
    pub const DEFAULT: Self = Self {
        max_depth: 6,
        q_max_depth: 10,
        node_budget: 4_096,
        worlds: 4,
        max_branch: 12,
        q_max_branch: 4,
        aspiration_window: 1_500,
        use_tt: true,
        use_pvs: true,
        skip_mana_abilities: true,
        exact_root_scores: false,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RootScore {
    pub action: u16,
    pub code: u32,
    pub score: i32,
    pub votes: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PvsStats {
    pub nodes: u64,
    pub qnodes: u64,
    pub tt_hits: u64,
    pub beta_cutoffs: u64,
    pub forced_exts: u64,
    pub max_depth_reached: u8,
    pub worlds_searched: u32,
    pub worlds_refused: u32,
    pub stopped: bool,
}

impl PvsStats {
    pub const fn total_nodes(&self) -> u64 {
        self.nodes + self.qnodes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PvsOutcome {
    pub best_action: u16,
    pub best_code: u32,
    pub best_score: i32,
    pub root_scores: [RootScore; MAX_ROOT_SCORES],
    pub root_len: u16,
    pub stats: PvsStats,
}

impl PvsOutcome {
    pub fn scores(&self) -> &[RootScore] {
        &self.root_scores[..usize::from(self.root_len)]
    }
}

pub struct EvalCtx<'a> {
    pub g: &'a mut St,
    pub d: &'a mut Dv,
    pub x: &'a mut Scratch,
    pub program: &'a dyn Program,
}

pub trait PvsEval {
    fn eval_value(&mut self, cx: &mut EvalCtx<'_>, root_seat: u8) -> i32;
    fn eval_prior(
        &mut self,
        _cx: &mut EvalCtx<'_>,
        _d: &Decision,
        _c: &[u32],
        _o: &mut [i32],
    ) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LeafEval(pub Leaf);

impl PvsEval for LeafEval {
    fn eval_value(&mut self, cx: &mut EvalCtx<'_>, root_seat: u8) -> i32 {
        let v = leaf::value_with(cx.g, cx.d, cx.program, cx.x, self.0);
        q16_to_q15(v.get(usize::from(root_seat)).copied().unwrap_or(0))
    }
}

impl PvsEval for Evaluator {
    fn eval_value(&mut self, cx: &mut EvalCtx<'_>, root_seat: u8) -> i32 {
        let v = self.value(cx.g, cx.d, cx.program, cx.x, root_seat);
        q16_to_q15(v.get(usize::from(root_seat)).copied().unwrap_or(0))
    }
    fn eval_prior(
        &mut self,
        cx: &mut EvalCtx<'_>,
        d: &Decision,
        c: &[u32],
        out: &mut [i32],
    ) -> bool {
        let Ok(l) = self.logits((cx.g, cx.d, cx.x), cx.program, d, c, None) else {
            return false;
        };
        let n = l.len().min(out.len()).min(c.len());
        out[..n].copy_from_slice(&l[..n]);
        !c.is_empty() && n == c.len()
    }
}

type HeadLoc = Option<(usize, usize, usize)>;

/// Zero-allocation fused `eval_view` adapter for `gx_infer::model::Model`.
pub struct ModelEval<'a>(
    &'a dyn Model,
    Option<&'a CardFacts>,
    InferScratch,
    Vec<i32>,
    HeadLoc,
    HeadLoc,
);

impl<'a> ModelEval<'a> {
    pub fn new(m: &'a dyn Model, facts: Option<&'a CardFacts>) -> Self {
        let info = m.info();
        let f = |n, sh| {
            info.head(n)
                .filter(|&i| info.heads[i].shape == sh)
                .map(|i| (i, info.offset(i), usize::from(info.heads[i].len)))
        };
        let mut sc = InferScratch::default();
        sc.fit(info);
        Self(
            m,
            facts,
            sc,
            vec![0; info.out_cells()],
            f("value", Shape::Seat),
            f("policy", Shape::Option),
        )
    }

    fn run(
        &mut self,
        cx: &mut EvalCtx<'_>,
        seat: u8,
        pend: Option<(&Decision, &[u32])>,
        want: Heads,
    ) -> Option<usize> {
        chars::pull(&*cx.g, cx.d, &cx.program, cx.x).ok()?;
        let vr = gx_view::derive::Buffer::view(&*cx.d);
        let mut sv = SeatView::new(Board::new(cx.g, Some(vr)), seat);
        if let Some(f) = self.1 {
            sv = sv.with_facts(f);
        }
        let p = pend.map(|(d, c)| {
            let p = Pending::of(d, c)
                .with_names(cx.program.choosable_names())
                .with_name_count(cx.program.name_count());
            self.1.map_or(p, |f| p.with_facts(f))
        });
        self.0
            .eval_view(
                &sv,
                p.as_ref(),
                want,
                &mut self.2,
                &mut ModelOut { cells: &mut self.3 },
            )?
            .ok()
    }
}

impl PvsEval for ModelEval<'_> {
    fn eval_value(&mut self, cx: &mut EvalCtx<'_>, root_seat: u8) -> i32 {
        if let Some((vi, off, len)) = self.4
            && len > 0
            && self.run(cx, root_seat, None, Heads::one(vi)).is_some()
        {
            return q16_to_q15(i64::from(self.3[off]));
        }
        LeafEval(Leaf::Played).eval_value(cx, root_seat)
    }
    fn eval_prior(
        &mut self,
        cx: &mut EvalCtx<'_>,
        d: &Decision,
        c: &[u32],
        out: &mut [i32],
    ) -> bool {
        let Some((pi, po, most)) = self.5 else {
            return false;
        };
        if c.is_empty() || c.len() > most || out.len() < c.len() {
            return false;
        }
        let Some(n) = self.run(cx, d.answerer, Some((d, c)), Heads::one(pi)) else {
            return false;
        };
        if n < c.len() {
            return false;
        }
        out[..c.len()].copy_from_slice(&self.3[po..po + c.len()]);
        true
    }
}

#[inline]
pub fn q16_to_q15(v: i64) -> i32 {
    let (h, l) = (POT / 2, i64::from(SCORE_MAX_EVAL));
    ((v.clamp(0, POT) - h) * l / h).clamp(-l, l) as i32
}

pub fn terminal_score(g: &St, root_seat: u8, ply: usize) -> i32 {
    let Some(vals) = leaf::finished(g, leaf::live(g)) else {
        return 0;
    };
    let (s, p) = (
        vals.get(usize::from(root_seat)).copied().unwrap_or(0),
        (ply as i32).min(512),
    );
    if s >= POT {
        SCORE_WIN - p
    } else if s <= 0 {
        -(SCORE_WIN - p)
    } else {
        q16_to_q15(s)
    }
}
