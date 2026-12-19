//! `gx-server::shadow::search`: anytime `gx-search` + `gxnet/2` decider for SpellBench v2.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gx_core::control::DecisionKind;
use gx_encode::facts::{CardFacts, CardLib, global_cardlib_checked};
use gx_policy::{Hbot, WithFacts};
pub use gx_search::eval::Prior;
pub use gx_search::sim::CandOrder;
use gx_search::{
    eval::{Net, Spec},
    sim::{Config as SimConfig, Leaf, Root, SearchCtx, Stop},
    tree::{
        self, Outcome,
        key::{self, EdgeKey},
        macros::{self, NO_STEP, Variant},
    },
};

use crate::json::Out;
use crate::sbagent::msg::{Choose, Clock};
use crate::shadow::{
    CombatPlan, Decider, HbotDecider, ShadowSession, ShadowStats, StagedState, choice_eval,
    map::CandidateMap, multidet, record_combat_code, splitmix64,
};

const MIX_SIGNALS: [&str; 6] = ["life", "hand", "permanents", "stats", "mana", "net:value"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafMode {
    Played,
    Pure,
    Mix,
}
impl LeafMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "played" => Ok(Self::Played),
            "pure" => Ok(Self::Pure),
            "mix" => Ok(Self::Mix),
            other => Err(format!("bad --leaf-mode: {other} (want played|pure|mix)")),
        }
    }
}

pub fn parse_cand_order(s: &str) -> Result<CandOrder, String> {
    match s {
        "key" => Ok(CandOrder::Key),
        "rank" => Ok(CandOrder::Rank),
        "side" => Ok(CandOrder::Side),
        "net" => Ok(CandOrder::Net),
        other => Err(format!(
            "bad --cand-order: {other} (want key|rank|side|net)"
        )),
    }
}

#[derive(Clone, Debug)]
pub struct SearchConfig {
    pub sims: u32,
    pub decision_ms: u64,
    pub min_sims: u32,
    pub determinizations: u32,
    pub stop_early: bool,
    pub cpuct: Option<u32>,
    pub fpu: Option<u32>,
    pub cand_order: Option<CandOrder>,
    pub hold_world: bool,
    pub tt: bool,
    pub urgency: Option<u32>,
    pub leaf_mode: Option<LeafMode>,
    pub net_weight: Option<i16>,
    pub prior: Option<Prior>,
    pub net_path: Option<PathBuf>,
    pub cardlib: Option<Arc<CardLib>>,
    pub choice_search: bool,
}
impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            sims: 100,
            decision_ms: 250,
            min_sims: 16,
            determinizations: 1,
            stop_early: true,
            cpuct: None,
            fpu: None,
            cand_order: None,
            hold_world: false,
            tt: false,
            urgency: None,
            leaf_mode: None,
            net_weight: None,
            prior: None,
            net_path: None,
            cardlib: None,
            choice_search: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub search_calls: u64,
    pub sims_total: u64,
    pub early_stops: u64,
    pub deadline_hits: u64,
    pub deadline_fallbacks: u64,
    pub determinizations_total: u64,
    pub ms_max: u64,
    pub over_1s: u64,
    pub choice_eval_ok: u64,
}
impl SearchStats {
    pub fn to_json(&self) -> String {
        let mut o = Out::new();
        o.obj()
            .uint("choice_eval_ok", self.choice_eval_ok)
            .uint("deadline_fallbacks", self.deadline_fallbacks);
        o.uint("deadline_hits", self.deadline_hits)
            .uint("determinizations_total", self.determinizations_total)
            .uint("early_stops", self.early_stops);
        o.uint("ms_max", self.ms_max).uint("over_1s", self.over_1s);
        o.uint("search_calls", self.search_calls)
            .uint("sims_total", self.sims_total);
        o.end_obj().as_str().to_owned()
    }
}

#[allow(clippy::disallowed_methods, reason = "anytime deadline is real time")]
pub(crate) fn now() -> Instant {
    Instant::now()
}

#[derive(Clone, Copy, Debug)]
pub struct BudgetStop {
    pub deadline: Option<Instant>,
    pub min_sims: u32,
}
impl Stop for BudgetStop {
    fn stop(&mut self, sims_done: u32) -> bool {
        sims_done >= self.min_sims && self.deadline.is_some_and(|dl| now() >= dl)
    }
}

pub struct SearchDecider {
    pub(crate) cfg: SearchConfig,
    spec: Spec,
    leaf_mode: LeafMode,
    reads_keys: bool,
    pool: tree::ReusePool,
    pub(crate) stats: SearchStats,
    pub(crate) hbot_fallback: HbotDecider,
}
impl SearchDecider {
    pub fn new(cfg: SearchConfig) -> Result<Self, String> {
        let (spec, leaf_mode, reads_keys) = build_spec(&cfg)?;
        let (stats, hbot_fallback) = (SearchStats::default(), HbotDecider::default());
        Ok(Self {
            cfg,
            spec,
            leaf_mode,
            reads_keys,
            pool: tree::ReusePool::default(),
            stats,
            hbot_fallback,
        })
    }
    pub(crate) fn reads_keys(&self) -> bool {
        self.reads_keys
    }
    pub fn stats(&self) -> &SearchStats {
        &self.stats
    }
    pub(crate) fn finish_decision(&mut self, t0: Instant) {
        self.stats.search_calls += 1;
        let ms = t0.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        self.stats.ms_max = self.stats.ms_max.max(ms);
        self.stats.over_1s += u64::from(ms >= 1000);
    }
    pub(crate) fn run_search_budget(
        &mut self,
        s: &mut StagedState,
        req: &Choose,
        (sims, dl): (u32, Option<Instant>),
    ) -> Outcome {
        self.run_search_budget_with_prior(s, req, (sims, dl), None)
    }
    pub(crate) fn run_search_budget_with_prior(
        &mut self,
        s: &mut StagedState,
        req: &Choose,
        (sims, dl): (u32, Option<Instant>),
        root_logits: Option<&[i32]>,
    ) -> Outcome {
        let _ = gx_view::chars::pull(&s.buf.0, &mut s.buf.1, &s.prog, &mut s.buf.2);
        let facts = facts_for_eval(s, self.reads_keys);
        let eval = self.spec.resolve().with_facts(Arc::clone(&facts));
        let pol = WithFacts::new(Hbot::new(), &facts);
        let mut t = Box::new(
            tree::Searcher::with_policy_pooled(&s.prog, pol, &mut self.pool).with_eval(eval),
        );
        t.swap_pool(&mut self.pool);
        if self.cfg.tt {
            t.tt_reserve(sims.saturating_mul(4).clamp(256, 16384));
        }
        if let Some(logits) = root_logits {
            t.set_root_prior(logits);
        }
        let root = Root::new(&s.buf.0, &s.buf.1, &s.prog, s.decision, &s.codes);
        let seed = splitmix64(s.seed ^ req.decision.seat_step.wrapping_mul(0x517c_c1b7_2722_0a95));
        let mut cfg = SimConfig::DEFAULT;
        (cfg.sims, cfg.stop_early, cfg.node_cache) = (sims, self.cfg.stop_early, 0);
        (cfg.opponent_nodes, cfg.max_n, cfg.payment_plans) = (true, true, 1);
        cfg.cpuct = self.cfg.cpuct.unwrap_or(SimConfig::DEFAULT.cpuct);
        if let Some(v) = self.cfg.fpu {
            cfg.fpu = v;
        }
        if let Some(o) = self.cfg.cand_order {
            cfg.cand_order = o;
        }
        if self.cfg.hold_world {
            (cfg.worlds, cfg.world_seeds, cfg.node_cache) = (1, true, 255);
        }
        if self.cfg.tt {
            cfg.tt = true;
        }
        if let Some(v) = self.cfg.urgency {
            cfg.urgency = v;
        }
        cfg.leaf = [Leaf::Mix, Leaf::Played][usize::from(self.leaf_mode == LeafMode::Played)];
        let mut stop = BudgetStop {
            deadline: dl,
            min_sims: self.cfg.min_sims.min(sims),
        };
        let out = t.run(&root, &SearchCtx { seed }, &cfg, &mut stop);
        (*t).reclaim_into(&mut self.pool);
        self.stats.sims_total += u64::from(out.sims);
        self.stats.early_stops += u64::from(out.stopped_early);
        self.stats.determinizations_total += 1;
        out
    }
    fn run_search_with_prior(
        &mut self,
        s: &mut StagedState,
        req: &Choose,
        root_logits: Option<&[i32]>,
    ) -> Outcome {
        let t0 = now();
        let dl =
            effective_ms(self.cfg.decision_ms, &req.clock).map(|m| t0 + Duration::from_millis(m));
        let out = self.run_search_budget_with_prior(s, req, (self.cfg.sims, dl), root_logits);
        self.finish_decision(t0);
        out
    }
    pub(crate) fn pick_anytime(&mut self, out: &Outcome) -> (u16, Option<Variant>) {
        if !out.stopped {
            return (out.choice, out.variant);
        }
        let n = usize::from(out.root_n).min(out.root_codes.len());
        if out.scored < self.cfg.min_sims || n == 0 {
            self.stats.deadline_fallbacks += 1;
            return (out.base, Some(Variant::Base));
        }
        self.stats.deadline_hits += 1;
        let best = out.root_visits[..n]
            .iter()
            .enumerate()
            .fold((0, 0), |b, (i, &v)| if v > b.1 { (i, v) } else { b })
            .0;
        if out.root_visits[best] > 0 {
            return (
                out.root_codes[best],
                variant_from_key(out.root_keys[best]).or(out.variant),
            );
        }
        (out.base, Some(Variant::Base))
    }
    /// Runs search on `s` with optional external Q16 root policy logits (one
    /// per legal code index in `s.codes`), mapping the chosen move through
    /// `cmap` when supplied.
    pub fn decide_with_root_prior(
        &mut self,
        s: &mut StagedState,
        req: &Choose,
        cmap: Option<&CandidateMap>,
        root_logits: Option<&[i32]>,
    ) -> Option<usize> {
        let out = (!s.codes.is_empty()).then(|| self.run_search_with_prior(s, req, root_logits))?;
        let p = usize::from(self.pick_anytime(&out).0);
        let Some(c) = cmap else { return Some(p) };
        if c.to_wire(p).is_some() {
            return Some(p);
        }
        let mut ord: Vec<usize> = (0..usize::from(out.root_n).min(out.root_codes.len())).collect();
        ord.sort_by(|&a, &b| out.root_visits[b].cmp(&out.root_visits[a]).then(a.cmp(&b)));
        ord.into_iter()
            .map(|i| usize::from(out.root_codes[i]))
            .find(|&i| c.to_wire(i).is_some())
            .or_else(|| {
                self.hbot_fallback
                    .decide(s, req)
                    .filter(|&i| c.to_wire(i).is_some())
            })
    }
    /// Plans combat declarations via search with optional external Q16 root
    /// policy logits.
    pub fn plan_combat_with_root_prior(
        &mut self,
        s: &mut StagedState,
        r: &Choose,
        (b, gid): (bool, u64),
        root_logits: Option<&[i32]>,
    ) -> Option<CombatPlan> {
        let want = if b {
            DecisionKind::DeclareBlockers
        } else {
            DecisionKind::DeclareAttackers
        };
        let mut out = BTreeMap::new();
        if s.decision.kind == want && !s.codes.is_empty() {
            let res = self.run_search_with_prior(s, r, root_logits);
            let v = self.pick_anytime(&res).1.unwrap_or(Variant::Base);
            if v != Variant::None {
                play_combat(&mut self.hbot_fallback, s, r, (want, v), &mut out);
            }
        }
        Some(CombatPlan {
            group_id: gid,
            is_block: b,
            assignments: out,
        })
    }
    /// Multi-determinization priority search with an optional per-world Q16
    /// root policy logit provider (enabling 1 root call shared across `D` worlds).
    pub fn decide_multi_with_root_prior(
        &mut self,
        a: (&ShadowSession, &Choose, u64),
        st: &mut ShadowStats,
        root_prior: impl FnMut(&mut StagedState, &CandidateMap) -> Option<Vec<i32>>,
    ) -> Result<Option<u64>, String> {
        multidet::choose_priority_with_prior(self, a, st, root_prior)
    }
    /// Multi-determinization priority search returning per-wire `(visits, q_sum_q16, det_wins)`
    /// aggregated across determinizations, with an optional per-world Q16 root prior.
    pub fn decide_multi_distribution_with_root_prior(
        &mut self,
        a: (&ShadowSession, &Choose, u64),
        st: &mut ShadowStats,
        root_prior: impl FnMut(&mut StagedState, &CandidateMap) -> Option<Vec<i32>>,
    ) -> Result<BTreeMap<u64, (u64, i64, u32)>, String> {
        multidet::choose_priority_distribution_with_prior(self, a, st, root_prior)
    }
}

impl Decider for SearchDecider {
    fn game_start(&mut self, seed: u64, seat: u8) {
        self.stats = SearchStats::default();
        self.hbot_fallback.reset(seed, seat);
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.hbot_fallback.reset(seed, seat);
    }
    fn decide(&mut self, s: &mut StagedState, req: &Choose) -> Option<usize> {
        self.decide_with_root_prior(s, req, None, None)
    }
    fn decide_mapped(
        &mut self,
        s: &mut StagedState,
        r: &Choose,
        c: &CandidateMap,
    ) -> Option<usize> {
        self.decide_with_root_prior(s, r, Some(c), None)
    }
    fn plan_combat(
        &mut self,
        s: &mut StagedState,
        r: &Choose,
        b: bool,
        gid: u64,
    ) -> Option<CombatPlan> {
        self.plan_combat_with_root_prior(s, r, (b, gid), None)
    }
    fn decide_choice(&mut self, sess: &ShadowSession, req: &Choose, seed: u64) -> Option<u64> {
        if !self.cfg.choice_search {
            return None;
        }
        let cid = choice_eval::evaluate_choice(sess, req, seed, (&self.spec, self.reads_keys))?;
        self.stats.choice_eval_ok += 1;
        Some(cid)
    }
    fn extra_stats_json(&self) -> Option<String> {
        Some(self.stats.to_json())
    }
    fn determinizations(&self) -> u32 {
        self.cfg.determinizations.max(1)
    }
    fn decide_multi(
        &mut self,
        a: (&ShadowSession, &Choose, u64),
        st: &mut ShadowStats,
    ) -> Result<Option<u64>, String> {
        multidet::choose_priority(self, a, st)
    }
    fn plan_combat_multi(
        &mut self,
        a: (&ShadowSession, &Choose, (bool, u64), u64),
        st: &mut ShadowStats,
    ) -> Result<Option<CombatPlan>, String> {
        multidet::plan_combat(self, a, st)
    }
}

pub(crate) fn play_combat(
    hbot: &mut HbotDecider,
    s: &mut StagedState,
    req: &Choose,
    (want, v): (DecisionKind, Variant),
    out: &mut BTreeMap<String, Option<String>>,
) {
    for _ in 0..32 {
        if s.decision.kind != want {
            break;
        }
        let step = (v == Variant::All)
            .then(|| macros::macro_step(v, &s.buf.0, &s.decision, &s.codes, NO_STEP))
            .filter(|&i| i != NO_STEP)
            .map(usize::from);
        let Some(idx) = step.or_else(|| hbot.decide(s, req)) else {
            break;
        };
        let Some(&code) = s.codes.get(idx) else { break };
        if !record_combat_code(s, code, out) || s.apply(idx).is_none() {
            break;
        }
    }
}

fn build_spec(cfg: &SearchConfig) -> Result<(Spec, LeafMode, bool), String> {
    let net = cfg
        .net_path
        .as_deref()
        .map(|p| Net::load(p.to_str().ok_or("non-UTF-8 --net path")?))
        .transpose()?;
    let mode = cfg
        .leaf_mode
        .unwrap_or([LeafMode::Played, LeafMode::Mix][usize::from(net.is_some())]);
    let w = cfg
        .net_weight
        .unwrap_or(if mode == LeafMode::Pure { 64 } else { 96 });
    let has_pol = net.is_some_and(|n| n.check_policy().is_ok());
    let mut spec = Spec::DEFAULT;
    spec.set_net(net);
    spec.set_prior(
        cfg.prior
            .unwrap_or([Prior::Uniform, Prior::Net][usize::from(has_pol)]),
    );
    match mode {
        LeafMode::Played => spec = spec.leafless(),
        LeafMode::Pure => {
            spec.set_signal_names(&["net:value"])?;
            spec.set_weights(&[w])?;
        }
        LeafMode::Mix => {
            spec.set_signal_names(&MIX_SIGNALS)?;
            spec.set_weights(&[1, 2, 3, 1, 3, w])?;
        }
    }
    let env_cardlib = if cfg.cardlib.is_none() {
        global_cardlib_checked()?
    } else {
        None
    };
    let has_cardlib = cfg.cardlib.is_some() || env_cardlib.is_some();
    if let Some(n) = net {
        let info = n.model().info();
        if info.needs_cardlib() && !has_cardlib {
            return Err(format!(
                "net {} ({}/{} front {}) requires a frozen 64D CardLib (pass --cardlib PATH or set GX_CARDLIB)",
                info.name, info.arch, info.major, info.front
            ));
        }
    }
    spec.check()?;
    spec.check_net()?;
    spec.check_prior()?;
    spec.check_seats(2)?;
    Ok((spec, mode, net.is_some_and(|n| n.reads_keys())))
}

pub fn effective_ms(decision_ms: u64, clock: &Clock) -> Option<u64> {
    if decision_ms == 0 {
        return None;
    }
    let mut cap = decision_ms;
    if clock.max_decision_ms > 0 {
        cap = cap.min(clock.max_decision_ms.saturating_mul(85) / 100);
    }
    if clock.remaining_ms > 0 {
        cap = cap.min((clock.remaining_ms / 25).max(50));
    }
    Some(cap.saturating_sub(15).max(decision_ms.min(10)))
}

fn variant_from_key(k: EdgeKey) -> Option<Variant> {
    if ((k.0 >> 50) as u8) != key::MACRO {
        return None;
    }
    Some(match (k.0 & 0xff) as u8 {
        0 => Variant::Base,
        1 => Variant::None,
        2 => Variant::All,
        4 => Variant::At1,
        5 => Variant::At2,
        6 => Variant::At3,
        _ => return None,
    })
}

pub(crate) fn facts_for_eval(s: &StagedState, reads_keys: bool) -> Arc<CardFacts> {
    if !reads_keys || s.facts.has_keys() {
        return Arc::clone(&s.facts);
    }
    let ks = vec![0i32; usize::from(s.facts.cards())];
    let f = (*s.facts).clone();
    Arc::new(
        f.with_keys_sparse(&ks)
            .unwrap_or_else(|_| (*s.facts).clone()),
    )
}
