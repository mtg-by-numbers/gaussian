//! Coroutine leaf-batched IS-MCTS session with virtual loss and belief pins.
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md);
//! module map in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::collections::VecDeque;

use gx_core::control::{Decision, Outcome};
use gx_core::legal;
use gx_encode::facts::CardFacts;
use gx_encode::rows::{ROWS_2, ROWS_4, Rows2, Rows4};
use gx_encode::view::{Board, Pending as ViewPending, SeatView};
use gx_encode::{Out as EncOut, Schema, SeatEncoder};
use gx_infer::fixed::softmax_q16;
use gx_infer::model::{Heads, LOGIT_SHIFT, Model, Obs, Out as ModelOut, Scratch as InferScratch};
use gx_state::play::{fork as n4, scratch::Scratch};
use gx_view::ce::part::Program;

use crate::clair::Sight;
use crate::determinise::{Dv, ObservationMemory, Redeal, St, world_seed};
use crate::seat::root::SeatRoot;
use crate::sim::{CODES, Root, leaf, walk, world::MAX_HELD};

use super::tree::{GumbelRootOpts, ONE_Q16, RootEdgeStat, SEATS, VlTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchedConfig {
    pub sims: u32,
    pub worlds: u32,
    pub vl_batch: usize,
    pub c_puct_q16: u32,
    pub vl_penalty_q16: i64,
    pub max_depth: u16,
    pub max_sim_steps: u32,
    pub seed: u64,
    /// Enable single-tree Gumbel min-max completed-Q root selection.
    pub gumbel_root: bool,
    /// Top-`m` actions considered at root when `gumbel_root` is enabled.
    pub gumbel_m: u16,
    /// Min-max completed-Q scale in Q16 (`1_966` ≈ `0.03`, gorge recipe).
    pub gumbel_c_scale_q16: i64,
    /// Cap on `max_n` inside Gumbel sigma (`96`, prevents deep-search prior obliteration).
    pub gumbel_max_n_cap: u32,
}
impl Default for BatchedConfig {
    fn default() -> Self {
        Self {
            sims: 32,
            worlds: 4,
            vl_batch: 4,
            c_puct_q16: 81_920,
            vl_penalty_q16: ONE_Q16,
            max_depth: 12,
            max_sim_steps: 256,
            seed: 1,
            gumbel_root: false,
            gumbel_m: 16,
            gumbel_c_scale_q16: 1_966,
            gumbel_max_n_cap: 96,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafRequest {
    pub leaf_id: u64,
    pub seat: u8,
    pub decision_kind: u8,
    pub legal_codes: Vec<u32>,
    pub obs_turn: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafResult {
    pub leaf_id: u64,
    pub priors_q16: Vec<u16>,
    pub values: Vec<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchNeed<L> {
    EvalLeaves(Vec<(u64, L)>),
    Finished(BatchedResult),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchedResult {
    pub best_action: u32,
    pub sims_done: u32,
    pub root_stats: Vec<RootEdgeStat>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchedError {
    UnknownLeafId(u64),
}

type Path = Vec<(u32, usize)>;
type Work = (Box<St>, Box<Dv>, Box<Scratch>, Box<[u32; CODES]>);
struct Pending(u64, bool, u8, Path, Vec<u32>);

/// Stateful coroutine IS-MCTS session with virtual-loss leaf batching and belief pins.
pub struct BatchedSearch {
    cfg: BatchedConfig,
    dec: Decision,
    codes: Vec<u32>,
    tree: VlTree,
    gumbels_q16: Vec<i64>,
    worlds: Vec<(Box<St>, Box<Dv>)>,
    work: Work,
    pending: VecDeque<Pending>,
    counts: (u32, u32, u64),
}

impl BatchedSearch {
    /// Starts a batched search from a live [`Root`] via a masked [`SeatRoot`].
    pub fn from_root(
        root: &Root<'_>,
        pins: Option<&ObservationMemory>,
        cfg: BatchedConfig,
    ) -> Self {
        let (mut sr, mut x) = (SeatRoot::new(), Box::new(Scratch::ZERO));
        let _ = sr.of_root(root, Sight::Masked, &mut x);
        Self::from_seat_root(&sr, root.dec(), root.codes(), root.program, pins, cfg)
    }
    /// Starts a batched search from an already-fenced [`SeatRoot`].
    pub fn from_seat_root(
        sr: &SeatRoot,
        dec: Decision,
        legal: &[u32],
        prog: &dyn Program,
        pins: Option<&ObservationMemory>,
        cfg: BatchedConfig,
    ) -> Self {
        let (g, d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let work = (g, d, Box::new(Scratch::ZERO), Box::new([0; CODES]));
        let gumbels_q16 = if cfg.gumbel_root {
            sample_gumbels_q16(cfg.seed, legal.len())
        } else {
            Vec::new()
        };
        let mut s = Self {
            cfg,
            dec,
            codes: legal.to_vec(),
            tree: VlTree::new(dec.answerer),
            gumbels_q16,
            worlds: Vec::new(),
            work,
            pending: VecDeque::new(),
            counts: (0, 0, 1),
        };
        if s.codes.len() > 1 && cfg.sims > 0 && sr.dealable() {
            s.deal_worlds(sr, prog, pins);
        }
        s
    }
    pub fn tree(&self) -> &VlTree {
        &self.tree
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn world_store(&self, idx: usize) -> Option<&St> {
        self.worlds.get(idx).map(|w| &*w.0)
    }
    /// Steps up to `max_leaves.min(cfg.vl_batch)` simulations to unexpanded leaves,
    /// applying virtual loss and invoking `encode(&st, &dv, &dec, &legal)` zero-copy.
    pub fn step_to_leaves<L, F: FnMut(&St, &Dv, &Decision, &[u32]) -> L>(
        &mut self,
        prog: &dyn Program,
        max_leaves: usize,
        mut encode: F,
    ) -> BatchNeed<L> {
        if self.worlds.is_empty() {
            return BatchNeed::Finished(self.finish());
        }
        let root_only = !self.tree.nodes[0].expanded;
        let cap = if root_only { 1 } else { max_leaves }.min(self.cfg.vl_batch.max(1));
        let lim = cap.saturating_sub(self.pending.len());
        let mut out = Vec::with_capacity(lim);
        while out.len() < lim && self.counts.0 + (self.pending.len() as u32) < self.cfg.sims {
            match self.step_one_sim(prog, root_only, &mut encode) {
                Some(item) => out.push(item),
                None => self.counts.0 = self.counts.0.saturating_add(1),
            }
        }
        if out.is_empty() && self.pending.is_empty() {
            BatchNeed::Finished(self.finish())
        } else {
            BatchNeed::EvalLeaves(out)
        }
    }
    /// Validates `leaf_id`, reverts virtual loss, expands/merges, and backs up.
    pub fn apply_leaf_eval(&mut self, res: LeafResult) -> Result<(), BatchedError> {
        let Some(pos) = self.pending.iter().position(|p| p.0 == res.leaf_id) else {
            return Err(BatchedError::UnknownLeafId(res.leaf_id));
        };
        let Pending(_, root, seat, path, leg) = self.pending.remove(pos).expect("pos valid");
        self.tree
            .expand_and_backup(&path, seat, &leg, &res.priors_q16, &res.values);
        self.counts.0 = self.counts.0.saturating_add(u32::from(!root));
        Ok(())
    }
    /// Synchronous convenience driver (exercises `cfg.vl_batch` batching per round).
    pub fn run_sync<E: FnMut(&St, &Dv, &Decision, &[u32]) -> (Vec<u16>, Vec<i64>)>(
        &mut self,
        prog: &dyn Program,
        mut eval: E,
    ) -> BatchedResult {
        let batch = self.cfg.vl_batch.max(1);
        while let BatchNeed::EvalLeaves(ls) = self.step_to_leaves(prog, batch, &mut eval) {
            for (id, (p, v)) in ls {
                let r = LeafResult {
                    leaf_id: id,
                    priors_q16: p,
                    values: v,
                };
                let _ = self.apply_leaf_eval(r);
            }
        }
        self.finish()
    }
    /// Synchronous driver evaluating up to `cfg.vl_batch` (e.g. `8`) leaves per
    /// round through `model.eval_batch` (zero tree splitting; works directly with
    /// `mlp/4`'s `STACK = 8` AVX-512 VNNI batch path).
    pub fn run_model_batched(
        &mut self,
        prog: &dyn Program,
        model: &dyn Model,
        facts: Option<&CardFacts>,
    ) -> BatchedResult {
        let batch = self.cfg.vl_batch.max(1);
        let info = model.info();
        let keyed = info.encoder == ROWS_4.name;
        let schema = if keyed { &ROWS_4 } else { &ROWS_2 };
        let val_head = info.head("value").unwrap_or(0);
        let pol_head = info.head("policy");
        let want_all = match pol_head {
            Some(p) => Heads(Heads::one(val_head).0 | Heads::one(p).0),
            None => Heads::one(val_head),
        };
        let dec_cfg = LeafDecodeCfg {
            val_off: info.offset(val_head),
            val_len: usize::from(info.heads[val_head].len),
            pol_off: pol_head.map(|p| info.offset(p)),
        };
        let out_cells = info.out_cells();
        let mut infer_sc = InferScratch::new(info);

        while let BatchNeed::EvalLeaves(ls) = self.step_to_leaves(prog, batch, |g, d, dec, leg| {
            encode_model_leaf(g, d, dec, leg, schema, keyed, facts)
        }) {
            let obs: Vec<Obs<'_>> = ls.iter().map(|(_, e)| e.as_obs()).collect();
            let mut bufs = vec![vec![0i32; out_cells]; ls.len()];
            let mut outs: Vec<ModelOut<'_>> = bufs
                .iter_mut()
                .map(|c| ModelOut {
                    cells: c.as_mut_slice(),
                })
                .collect();
            let ok = model
                .eval_batch(&obs, want_all, &mut infer_sc, &mut outs)
                .is_ok();
            for ((id, enc), buf) in ls.into_iter().zip(bufs) {
                let _ = self.apply_leaf_eval(decode_model_leaf(id, &enc, &buf, ok, dec_cfg));
            }
        }
        self.finish()
    }

    fn deal_worlds(&mut self, sr: &SeatRoot, prog: &dyn Program, pins: Option<&ObservationMemory>) {
        let (target, mut re) = (self.cfg.worlds.clamp(1, MAX_HELD) as usize, Redeal::new());
        let (empty, seat) = (ObservationMemory::new(), self.dec.answerer);
        let p = pins.unwrap_or(&empty);
        for a in 0..(target * 2).max(4) {
            if self.worlds.len() >= target {
                break;
            }
            let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
            let ws = world_seed(self.cfg.seed, a as u32);
            if re.world_of_pinned(sr, &mut g, &mut d, seat, ws, p).is_err() {
                continue;
            }
            let (_, _, x, c) = &mut self.work;
            legal::clear_tag(&mut x.legal_tag);
            let n = walk::list_codes(&mut g, &mut d, x, prog, &self.dec, c);
            if c.get(..n) == Some(self.codes.as_slice()) {
                self.worlds.push((g, d));
            }
        }
    }
    fn queue<L, F: FnMut(&St, &Dv, &Decision, &[u32]) -> L>(
        &mut self,
        p: &dyn Program,
        (dec, root): (&Decision, bool),
        (path, leg): (Path, Vec<u32>),
        enc: &mut F,
    ) -> (u64, L) {
        let (g, d, x, _) = &mut self.work;
        let _ = gx_view::chars::pull(&**g, &mut **d, &p, &mut **x);
        let (id, item) = (self.counts.2, enc(g, d, dec, &leg));
        self.counts.2 = id.saturating_add(1);
        if !root {
            self.tree.apply_virtual_loss(&path);
        }
        let pd = Pending(id, root, dec.answerer, path, leg);
        self.pending.push_back(pd);
        (id, item)
    }
    fn node_for(&self, depth: u16, path: &[(u32, usize)], seat: u8, leg: &[u32]) -> Option<u32> {
        if depth == 0 {
            return Some(0);
        }
        let &(p, ei) = path.last()?;
        let cid = self.tree.nodes[p as usize].edges[ei].child?;
        let nd = &self.tree.nodes[cid as usize];
        let all = leg.iter().all(|&c| nd.edges.iter().any(|e| e.code == c));
        (nd.expanded && nd.seat == seat && all).then_some(cid)
    }
    fn step_one_sim<L, F: FnMut(&St, &Dv, &Decision, &[u32]) -> L>(
        &mut self,
        prog: &dyn Program,
        root_only: bool,
        enc: &mut F,
    ) -> Option<(u64, L)> {
        let w = if root_only {
            0
        } else {
            self.counts.1 as usize % self.worlds.len()
        };
        self.counts.1 = self.counts.1.wrapping_add(u32::from(!root_only));
        let (wg, wd) = &self.worlds[w];
        n4::fork(wg, wd, &mut self.work.0, &mut self.work.1);
        legal::clear_tag(&mut self.work.2.legal_tag);
        if root_only {
            let (dec, leg) = (self.dec, self.codes.clone());
            return Some(self.queue(prog, (&dec, true), (Vec::new(), leg), enc));
        }
        let (mut path, mut steps, mut depth) = (Vec::new(), 0u32, 0u16);
        let (mut dec, mut n) = (self.dec, self.codes.len());
        self.work.3[..n].copy_from_slice(&self.codes);
        loop {
            let Some(cid) = self.node_for(depth, &path, dec.answerer, &self.work.3[..n]) else {
                let leg = self.work.3[..n].to_vec();
                return Some(self.queue(prog, (&dec, false), (path, leg), enc));
            };
            let leg = &self.work.3[..n];
            self.tree.note_avail(cid, leg);
            let (cp, vp) = (self.cfg.c_puct_q16, self.cfg.vl_penalty_q16);
            let picked = if cid == 0 && self.cfg.gumbel_root {
                self.tree.select_gumbel_root(
                    leg,
                    &self.gumbels_q16,
                    GumbelRootOpts {
                        m: self.cfg.gumbel_m,
                        c_scale_q16: self.cfg.gumbel_c_scale_q16,
                        max_n_cap: self.cfg.gumbel_max_n_cap,
                        vl_penalty_q16: vp,
                    },
                )
            } else {
                self.tree.select_puct(cid, leg, cp, vp)
            };
            let ans = picked.map(|(ei, code)| {
                path.push((cid, ei));
                leg.iter().position(|&x| x == code).unwrap_or(0) as u16
            });
            if let Some((nd, nn)) = ans.and_then(|a| self.advance(prog, dec.tag, a, &mut steps))
                && depth + 1 < self.cfg.max_depth
            {
                (dec, n, depth) = (nd, nn, depth + 1);
                continue;
            }
            let v = leaf::value(&self.work.0, &mut self.work.1, prog, &mut self.work.2);
            self.tree.backup_terminal(&path, &v);
            return None;
        }
    }
    fn advance(
        &mut self,
        p: &dyn Program,
        mut tag: u32,
        mut ans: u16,
        steps: &mut u32,
    ) -> Option<(Decision, usize)> {
        let (g, d, x, c) = &mut self.work;
        loop {
            let Some(Outcome::Decision(dec)) = walk::answer(g, d, x, p, tag, ans) else {
                return None;
            };
            *steps = steps.saturating_add(1);
            if *steps >= self.cfg.max_sim_steps || usize::from(dec.answerer) >= SEATS {
                return None;
            }
            match walk::list_codes(g, d, x, p, &dec, c) {
                0 => return None,
                1 => (tag, ans) = (dec.tag, 0),
                n => return Some((dec, n)),
            }
        }
    }
    fn finish(&self) -> BatchedResult {
        let fb = || self.codes.first().copied().unwrap_or(0);
        let best_action = if self.cfg.gumbel_root {
            self.tree
                .best_action_gumbel(
                    &self.gumbels_q16,
                    self.cfg.gumbel_c_scale_q16,
                    self.cfg.gumbel_max_n_cap,
                )
                .unwrap_or_else(fb)
        } else {
            self.tree.best_action().unwrap_or_else(fb)
        };
        let (sims_done, root_stats) = (self.counts.0, self.tree.root_stats());
        BatchedResult {
            best_action,
            sims_done,
            root_stats,
        }
    }
}

struct EncLeaf {
    cells: Vec<i32>,
    rows: Vec<u16>,
    options: Vec<i32>,
    n_opts: u16,
    n_leg: usize,
    seat: u8,
    n_seats: usize,
}

impl EncLeaf {
    fn as_obs(&self) -> Obs<'_> {
        Obs {
            cells: &self.cells,
            rows: &self.rows,
            options: &self.options,
            n: self.n_opts,
        }
    }
}

#[derive(Clone, Copy)]
struct LeafDecodeCfg {
    val_off: usize,
    val_len: usize,
    pol_off: Option<usize>,
}

fn encode_model_leaf(
    g: &St,
    d: &Dv,
    dec: &Decision,
    leg: &[u32],
    schema: &Schema,
    keyed: bool,
    facts: Option<&CardFacts>,
) -> EncLeaf {
    let mut g_clone = Box::new(St::EMPTY);
    let mut d_clone = Box::new(Dv::ZERO);
    n4::fork(g, d, &mut g_clone, &mut d_clone);
    let chars = Some(gx_view::derive::Buffer::view(&*d_clone));
    let board = Board::new(&mut *g_clone, chars);
    let n_seats = board.seats().min(SEATS);
    let mut view = SeatView::new(board, dec.answerer);
    if let Some(f) = facts {
        view = view.with_facts(f);
    }
    let mut cells = vec![0i32; schema.cells()];
    let mut rows = vec![0u16; schema.blocks.len()];
    let mut options = vec![0i32; schema.option_cells(leg.len())];
    let mut eo = EncOut {
        cells: &mut cells,
        rows: &mut rows,
    };
    let mut pend = ViewPending::of(dec, leg);
    if let Some(f) = facts {
        pend = pend.with_facts(f);
    }
    let n_opts = if keyed {
        let _ = Rows4.encode(&view, &mut eo);
        Rows4
            .encode_options(&view, &pend, &mut options)
            .unwrap_or(0)
    } else {
        let _ = Rows2.encode(&view, &mut eo);
        Rows2
            .encode_options(&view, &pend, &mut options)
            .unwrap_or(0)
    };
    EncLeaf {
        cells,
        rows,
        options,
        n_opts: n_opts as u16,
        n_leg: leg.len(),
        seat: dec.answerer,
        n_seats,
    }
}

fn decode_model_leaf(
    leaf_id: u64,
    enc: &EncLeaf,
    buf: &[i32],
    ok: bool,
    cfg: LeafDecodeCfg,
) -> LeafResult {
    let mut values = vec![0i64; SEATS];
    let mut priors_q16 = vec![0u16; enc.n_leg];
    if ok && enc.n_seats > 0 {
        for rel in 0..enc.n_seats.min(cfg.val_len) {
            let abs = (usize::from(enc.seat) + rel) % enc.n_seats;
            if abs < SEATS {
                values[abs] = i64::from(buf[cfg.val_off + rel]);
            }
        }
        if let Some(po) = cfg.pol_off
            && enc.n_leg > 0
            && usize::from(enc.n_opts) == enc.n_leg
        {
            let mut shares = vec![0i32; enc.n_leg];
            if softmax_q16(&buf[po..po + enc.n_leg], LOGIT_SHIFT, &mut shares).is_ok() {
                for (dst, &sh) in priors_q16.iter_mut().zip(&shares) {
                    *dst = sh.clamp(1, i32::from(u16::MAX)) as u16;
                }
            }
        }
    }
    if priors_q16.iter().all(|&p| p == 0) && !priors_q16.is_empty() {
        let u = (ONE_Q16 / priors_q16.len() as i64).clamp(1, i64::from(u16::MAX)) as u16;
        priors_q16.fill(u);
    }
    LeafResult {
        leaf_id,
        priors_q16,
        values,
    }
}

/// Deterministic integer Gumbel(0, 1) noise in Q16 (`base-2` scale matching `log2_q16`),
/// derived strictly from `seed` with zero floating-point arithmetic.
fn sample_gumbels_q16(seed: u64, n: usize) -> Vec<i64> {
    let mut x = seed ^ 0x6a09_e667_f3bc_c908;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let u = ((z ^ (z >> 31)) >> 32).clamp(1, u64::from(u32::MAX) - 1) as u32;
        // Approximate `-log2(-log2(u / 2^32))` in Q16:
        // Let `neg_log2_u = 32 * ONE - log2(u)` (> 0), then `g = -log2(neg_log2_u / ONE)`.
        let msb_u = 31 - u.leading_zeros();
        let frac_u = ((u64::from(u) << (31 - msb_u)) >> 15) & 0xffff;
        let log2_u = i64::from(msb_u) * ONE_Q16 + frac_u as i64;
        let neg_log2_u = (32 * ONE_Q16 - log2_u).max(1) as u32;
        let msb_n = 31 - neg_log2_u.leading_zeros();
        let frac_n = ((u64::from(neg_log2_u) << (31 - msb_n)) >> 15) & 0xffff;
        let log2_n = i64::from(msb_n) * ONE_Q16 + frac_n as i64;
        out.push(16 * ONE_Q16 - log2_n);
    }
    out
}
