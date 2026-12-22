//! `gx-server::shadow`: stateless per-`choose` SpellBench v2 observation stager,
//! hidden-zone redeal, bidirectional candidate mapper and shadow policy.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

pub mod belief;
pub mod choice_eval;
mod choice_other;
pub mod fidelity;
mod mana_bridge;
pub mod map;
pub mod multidet;
mod observed;
pub mod prog;
pub mod redeal;
pub mod search;
mod shields;
pub mod stage;

pub use belief::{BeliefState, parse_deck_catalog_json};
pub use prog::{
    CombatPlan, DynProg, ShadowCatalog, ShadowConfig, ShadowProgram, ShadowSession, ShadowStats,
    build_facts, build_facts_with_cardlib, splitmix64,
};
pub use redeal::BeliefStageStats;
pub use search::{
    BudgetStop, CandOrder, LeafMode, Prior, SearchConfig, SearchDecider, SearchStats,
    parse_cand_order,
};
pub use stage::StagedState;

use std::collections::BTreeMap;

use gx_core::control::DecisionKind;
use gx_core::legal::operand::{Action, Ref, decode};
use gx_policy::{Attach, Ctx as PolicyCtx, Hbot, Policy as CorePolicy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use crate::sbagent::msg::{Candidate, Choose, GameStart};
use crate::sbagent::policy::{Heuristic, Policy};

/// Pluggable decider over a staged `n4::Store` (`HbotDecider` or search).
pub trait Decider {
    fn game_start(&mut self, seed: u64, seat: u8) {
        self.reset(seed, seat);
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {}
    fn decide(&mut self, staged: &mut StagedState, req: &Choose) -> Option<usize>;
    fn decide_mapped(
        &mut self,
        s: &mut StagedState,
        r: &Choose,
        c: &map::CandidateMap,
    ) -> Option<usize> {
        self.decide(s, r).filter(|&i| c.to_wire(i).is_some())
    }
    fn plan_combat(
        &mut self,
        _: &mut StagedState,
        _: &Choose,
        _: bool,
        _: u64,
    ) -> Option<CombatPlan> {
        None
    }
    fn decide_choice(&mut self, _sess: &ShadowSession, _req: &Choose, _seed: u64) -> Option<u64> {
        None
    }
    fn decide_mulligan(&mut self, _sess: &ShadowSession, _req: &Choose, _seed: u64) -> Option<u64> {
        None
    }
    fn extra_stats_json(&self) -> Option<String> {
        None
    }
    fn determinizations(&self) -> u32 {
        1
    }
    fn decide_multi(
        &mut self,
        _: (&ShadowSession, &Choose, u64),
        _: &mut ShadowStats,
    ) -> Result<Option<u64>, String> {
        Ok(None)
    }
    fn plan_combat_multi(
        &mut self,
        _: (&ShadowSession, &Choose, (bool, u64), u64),
        _: &mut ShadowStats,
    ) -> Result<Option<CombatPlan>, String> {
        Ok(None)
    }
}

#[derive(Clone, Debug)]
pub struct HbotDecider(Hbot);
impl Default for HbotDecider {
    fn default() -> Self {
        let mut h = Hbot::new();
        h.track_repeat(false);
        Self(h)
    }
}
impl Decider for HbotDecider {
    fn reset(&mut self, seed: u64, seat: u8) {
        self.0.reset(seed, seat);
        self.0.track_repeat(false);
    }
    fn decide(&mut self, s: &mut StagedState, _req: &Choose) -> Option<usize> {
        if s.codes.is_empty() {
            return None;
        }
        let (g, d, x) = (&mut s.buf.0, &mut s.buf.1, &mut s.buf.2);
        let chars = gx_view::chars::pull(&*g, d, &s.prog, x)
            .ok()
            .map(|_| d.view());
        let cx = PolicyCtx {
            seed: s.seed,
            seat: s.seat,
            ordinal: s.ordinal,
            turn: g.regions().turn_plan.turn_no,
        };
        let att = Attach {
            names: s.prog.choosable_names(),
            facts: Some(&s.facts),
        };
        let pick =
            gx_policy::answer_with_facts(&mut self.0, g, chars, &s.decision, &s.codes, &cx, att);
        Some(usize::from(pick))
    }
}

pub struct ShadowPolicy<D: Decider> {
    cfg: ShadowConfig,
    catalog: ShadowCatalog,
    decider: D,
    fallback: Heuristic,
    session: Option<ShadowSession>,
    stats: ShadowStats,
}
impl ShadowPolicy<HbotDecider> {
    pub fn new_hbot(cfg: ShadowConfig, catalog: ShadowCatalog) -> Self {
        Self::new(cfg, catalog, HbotDecider::default())
    }
}
impl ShadowPolicy<SearchDecider> {
    pub fn new_search(
        mut cfg: ShadowConfig,
        cat: ShadowCatalog,
        mut sc: SearchConfig,
    ) -> Result<Self, String> {
        if cfg.cardlib.is_none() {
            cfg.cardlib = sc.cardlib.clone();
        } else if sc.cardlib.is_none() {
            sc.cardlib = cfg.cardlib.clone();
        }
        let dec = SearchDecider::new(sc)?;
        if dec.reads_keys() && matches!(cat, ShadowCatalog::Custom { .. }) {
            return Err(
                "keyed (rows/4) net requires a real Oracle catalog for stable card keys".to_owned(),
            );
        }
        Ok(Self::new(cfg, cat, dec))
    }
}
impl<D: Decider> ShadowPolicy<D> {
    pub fn new(cfg: ShadowConfig, catalog: ShadowCatalog, decider: D) -> Self {
        Self {
            cfg,
            catalog,
            decider,
            fallback: Heuristic::default(),
            session: None,
            stats: ShadowStats::default(),
        }
    }
    pub fn stats(&self) -> &ShadowStats {
        &self.stats
    }
    fn fallback(&mut self, req: &Choose, reason: &str) -> u64 {
        self.stats.fallbacks += 1;
        *self
            .stats
            .fallback_reasons
            .entry(reason.to_owned())
            .or_default() += 1;
        self.fallback.choose(req)
    }
    fn plan_combat(
        &mut self,
        mut s: StagedState,
        req: &Choose,
        is_block: bool,
        gid: u64,
    ) -> CombatPlan {
        self.decider.reset(s.seed, s.seat);
        if let Some(plan) = self.decider.plan_combat(&mut s, req, is_block, gid) {
            return plan;
        }
        let want = if is_block {
            DecisionKind::DeclareBlockers
        } else {
            DecisionKind::DeclareAttackers
        };
        let mut assignments = BTreeMap::new();
        for _ in 0..32 {
            if s.decision.kind != want {
                break;
            }
            let Some(idx) = self.decider.decide(&mut s, req) else {
                break;
            };
            let Some(&code) = s.codes.get(idx) else { break };
            if !record_combat_code(&s, code, &mut assignments) || s.apply(idx).is_none() {
                break;
            }
        }
        CombatPlan {
            group_id: gid,
            is_block,
            assignments,
        }
    }
    fn observe_existing(&mut self, req: &Choose) {
        if let Some(sess) = self.session.as_mut() {
            sess.observe(req);
            self.stats.belief_history_events += sess.belief.take_new_history_events();
        }
    }
    fn observe_and_seed(&mut self, req: &Choose) -> u64 {
        let sess = self.session.get_or_insert_with(|| {
            let gs = GameStart {
                seat: req.decision.acting_seat.clone(),
                ..Default::default()
            };
            self.catalog.build_session_with_config(&gs, &self.cfg)
        });
        sess.observe(req);
        self.stats.belief_history_events += sess.belief.take_new_history_events();
        let dec_seed =
            splitmix64(sess.base_seed ^ sess.decision_idx.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        sess.decision_idx += 1;
        dec_seed
    }
    fn choose_mulligan(&mut self, req: &Choose, cs: &[Candidate]) -> u64 {
        self.stats.mapped_ok += 1;
        let dec_seed = self.observe_and_seed(req);
        if let Some(sess) = self.session.as_ref()
            && let Some(cid) = self.decider.decide_mulligan(sess, req, dec_seed)
        {
            return cid;
        }
        mulligan_pick(req, cs)
    }
    fn choose_combat(&mut self, req: &Choose, kind: &str, dec_seed: u64) -> u64 {
        let is_block = kind == "declare_block";
        let gid = req.decision.group.as_ref().map_or(u64::MAX, |g| g.group_id);
        if let Some(p) = self.session.as_ref().and_then(|s| s.combat_plan.as_ref())
            && p.group_id == gid
            && p.is_block == is_block
            && let Some(cid) = map::pick_combat_candidate(p, req)
        {
            self.stats.mapped_ok += 1;
            return cid;
        }
        let Some(sess) = self.session.as_ref() else {
            return self.fallback(req, "no_session");
        };
        let plan = if self.decider.determinizations() > 1 {
            let arg = (sess, req, (is_block, gid), dec_seed);
            match self.decider.plan_combat_multi(arg, &mut self.stats) {
                Ok(Some(p)) => p,
                Ok(None) => return self.fallback(req, &format!("unmapped:{kind}")),
                Err(e) => return self.fallback(req, &e),
            }
        } else {
            let staged = match stage::stage_observation(sess, req, dec_seed) {
                Ok(s) => s,
                Err(e) => return self.fallback(req, &format!("stage:{e}")),
            };
            record_stage(&mut self.stats, &staged);
            self.plan_combat(staged, req, is_block, gid)
        };
        let pick = map::pick_combat_candidate(&plan, req);
        if let Some(s) = self.session.as_mut() {
            s.combat_plan = Some(plan);
        }
        match pick {
            Some(cid) => {
                self.stats.mapped_ok += 1;
                cid
            }
            None => self.fallback(req, &format!("unmapped:{kind}")),
        }
    }
    fn choose_priority(&mut self, req: &Choose, cid: u64) -> u64 {
        if self.cfg.manual_mana_bridge
            && let Some(mana_cid) = mana_bridge::override_priority(req, cid)
        {
            return mana_cid;
        }
        cid
    }
}

impl<D: Decider> Policy for ShadowPolicy<D> {
    fn game_start(&mut self, start: &GameStart) {
        self.fallback.game_start(start);
        let sess = self.catalog.build_session_with_config(start, &self.cfg);
        self.stats = ShadowStats {
            stubbed_cards: sess.stubbed_cards,
            ..Default::default()
        };
        self.decider.game_start(sess.base_seed, sess.own_seat);
        self.session = Some(sess);
    }
    fn choose(&mut self, req: &Choose) -> u64 {
        self.stats.decisions += 1;
        let cs = &req.decision.candidates;
        let Some(first) = cs.first() else { return 0 };
        if cs.len() == 1 {
            self.observe_existing(req);
            self.stats.mapped_ok += 1;
            return first.candidate_id;
        }
        let kind = cs
            .iter()
            .map(|c| c.semantic.kind.as_str())
            .find(|&k| !matches!(k, "finish_target_selection" | "finish_selection"))
            .unwrap_or(first.semantic.kind.as_str());
        if kind == "mulligan" {
            return self.choose_mulligan(req, cs);
        }
        if kind == "choose_starting_player" || kind == "order_pick" {
            self.observe_existing(req);
            self.stats.mapped_ok += 1;
            return self.fallback.choose(req);
        }
        let dec_seed = self.observe_and_seed(req);
        if kind == "declare_attack" || kind == "declare_block" {
            return self.choose_combat(req, kind, dec_seed);
        }
        let Some(sess) = self.session.as_ref() else {
            return self.fallback(req, "no_session");
        };
        if req.decision.context.kind == "choice" {
            let cid = if let Some(cid) = self.decider.decide_choice(sess, req, dec_seed) {
                self.stats.mapped_ok += 1;
                self.stats.choice_eval_ok += 1;
                cid
            } else {
                self.fallback(req, &format!("choice:{kind}"))
            };
            if let Some(sess) = self.session.as_mut() {
                shields::note(sess, req, cid);
            }
            return cid;
        }
        if self.decider.determinizations() > 1 {
            let cid = match self
                .decider
                .decide_multi((sess, req, dec_seed), &mut self.stats)
            {
                Ok(Some(cid)) => {
                    self.stats.mapped_ok += 1;
                    cid
                }
                Ok(None) => self.fallback(req, &format!("unmapped_pick:{kind}")),
                Err(e) => self.fallback(req, &e),
            };
            return self.choose_priority(req, cid);
        }
        let mut staged = match stage::stage_observation(sess, req, dec_seed) {
            Ok(s) => s,
            Err(e) => return self.fallback(req, &format!("stage:{e}")),
        };
        record_stage(&mut self.stats, &staged);
        let cmap = map::CandidateMap::build(&staged, req);
        if cmap.wire_to_code.is_empty() {
            return self.fallback(req, &format!("unmapped:{kind}"));
        }
        self.decider.reset(staged.seed, staged.seat);
        let cid = if let Some(idx) = self.decider.decide_mapped(&mut staged, req, &cmap)
            && let Some(cid) = cmap.to_wire(idx)
        {
            self.stats.mapped_ok += 1;
            cid
        } else {
            self.fallback(req, &format!("unmapped_pick:{kind}"))
        };
        self.choose_priority(req, cid)
    }
    fn stats_json(&self) -> Option<String> {
        let extra = self.decider.extra_stats_json();
        Some(
            self.stats
                .to_json_with(extra.as_deref().map(|s| ("search", s))),
        )
    }
}

pub(crate) fn record_combat_code(
    s: &StagedState,
    code: u32,
    out: &mut BTreeMap<String, Option<String>>,
) -> bool {
    match decode(code) {
        Action::Attack { slot, target } => {
            if let Some(src) = s.obj_to_v2.get(&slot).cloned() {
                let tgt = match target {
                    Ref::Seat(t) => Some(if t == 1 { "p1" } else { "p0" }.into()),
                    Ref::Object(t) => s.obj_to_v2.get(&t).cloned(),
                };
                out.insert(src, tgt);
            }
            true
        }
        Action::Block { slot, attacker_row } => {
            if let Some(src) = s.obj_to_v2.get(&slot).cloned() {
                out.insert(src, s.attacker_v2(attacker_row));
            }
            true
        }
        _ => false,
    }
}

pub(crate) fn record_stage(stats: &mut ShadowStats, staged: &StagedState) {
    let b = staged.belief_stats;
    if b.active {
        stats.belief_decisions += 1;
        stats.belief_known_hand_cards += u64::from(b.known_hand_cards);
        stats.belief_known_top_cards += u64::from(b.known_top_cards);
        stats.belief_known_bottom_cards += u64::from(b.known_bottom_cards);
        stats.belief_deck_inferred += u64::from(b.deck_inferred);
    }
    if staged.lossy_reasons.is_empty() {
        stats.staged_ok += 1;
        return;
    }
    stats.staged_lossy += 1;
    for r in &staged.lossy_reasons {
        *stats.lossy_reasons.entry(r.clone()).or_default() += 1;
    }
}

fn mulligan_pick(req: &Choose, cs: &[Candidate]) -> u64 {
    let seat = &req.decision.acting_seat;
    let (lands, n) = req
        .decision
        .observation
        .players
        .iter()
        .find(|p| p.seat == *seat)
        .map_or((0, 7), |p| {
            let ls = p
                .hand
                .iter()
                .filter(|o| o.types.iter().any(|t| t.eq_ignore_ascii_case("land")))
                .count();
            (ls, p.hand.len().max(p.hand_count as usize))
        });
    let keep = match n {
        7 => (2..=5).contains(&lands),
        5 | 6 => (1..=5).contains(&lands),
        _ => true,
    };
    cs.iter()
        .find(|c| c.semantic.keep == Some(keep))
        .or(cs.first())
        .map_or(0, |c| c.candidate_id)
}
