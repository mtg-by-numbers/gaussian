//! `gx-server::shadow::multidet`: multi-determinization search aggregation over
//! independent hidden-zone redeals for priority and combat decisions.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use core::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use gx_core::control::DecisionKind as DK;
use gx_search::tree::macros::Variant;

use crate::sbagent::msg::Choose;
use crate::shadow::{
    CombatPlan, Decider, ShadowSession, ShadowStats, StagedState,
    map::CandidateMap,
    record_stage,
    search::{self, SearchDecider, effective_ms, play_combat},
    splitmix64, stage,
};

type Budget = (u32, Option<Instant>);

fn for_each_det(
    dec: &mut SearchDecider,
    (sess, req, dets, seed): (&ShadowSession, &Choose, u32, u64),
    stats: &mut ShadowStats,
    mut f: impl FnMut(&mut SearchDecider, u32, StagedState, Budget) -> Result<bool, String>,
) -> Result<(), String> {
    let t0 = search::now();
    let dl = effective_ms(dec.cfg.decision_ms, &req.clock).map(|m| t0 + Duration::from_millis(m));
    let (per, mut ran) = ((dec.cfg.sims / dets.max(1)).max(dec.cfg.min_sims).max(1), 0);
    for d in 0..dets {
        if d >= 1 && dl.is_some_and(|end| search::now() >= end) {
            dec.stats.deadline_hits += 1;
            break;
        }
        let sd = splitmix64(seed ^ u64::from(d).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let staged = match stage::stage_observation(sess, req, sd) {
            Ok(s) => s,
            Err(e) if d == 0 => return Err(format!("stage:{e}")),
            Err(_) => continue,
        };
        if d == 0 {
            record_stage(stats, &staged);
        }
        let now_t = search::now();
        let sl = dl.map(|end| now_t + end.saturating_duration_since(now_t) / (dets - d));
        ran += u32::from(f(dec, d, staged, (per, sl))?);
    }
    if ran > 0 {
        dec.finish_decision(t0);
    }
    Ok(())
}
impl SearchDecider {
    pub(crate) fn search_root_distribution(
        &mut self,
        s: &mut StagedState,
        req: &Choose,
        cmap: &CandidateMap,
        (sims, dl): Budget,
        root_logits: Option<&[i32]>,
    ) -> Vec<(u64, u64, i64)> {
        if s.codes.is_empty() {
            return Vec::new();
        }
        self.hbot_fallback.reset(s.seed, s.seat);
        let out = self.run_search_budget_with_prior(s, req, (sims, dl), root_logits);
        let n = usize::from(out.root_n).min(out.root_codes.len());
        let short = out.stopped && (out.scored < self.cfg.min_sims.min(sims) || n == 0);
        if short {
            self.stats.deadline_fallbacks += 1;
        } else {
            self.stats.deadline_hits += u64::from(out.stopped);
            let mut m: BTreeMap<u64, (u64, i64)> = BTreeMap::new();
            for i in 0..n {
                let v = u64::from(out.root_visits[i]);
                if v > 0
                    && let Some(w) = cmap.to_wire(usize::from(out.root_codes[i]))
                {
                    let e = m.entry(w).or_default();
                    let q = out.root_q[i].saturating_mul(v as i64);
                    (e.0, e.1) = (e.0 + v, e.1.saturating_add(q));
                }
            }
            if !m.is_empty() {
                return m.into_iter().map(|(w, (v, q))| (w, v, q)).collect();
            }
        }
        let cs = if short { &[][..] } else { &out.root_codes[..n] };
        let w = (!short)
            .then(|| cmap.to_wire(usize::from(out.choice)))
            .flatten()
            .or_else(|| cmap.to_wire(usize::from(out.base)))
            .or_else(|| cs.iter().find_map(|&c| cmap.to_wire(usize::from(c))))
            .or_else(|| {
                self.hbot_fallback
                    .decide(s, req)
                    .and_then(|i| cmap.to_wire(i))
            });
        w.map(|id| (id, 1, 0)).into_iter().collect()
    }
}
pub(crate) fn choose_priority(
    dec: &mut SearchDecider,
    a: (&ShadowSession, &Choose, u64),
    stats: &mut ShadowStats,
) -> Result<Option<u64>, String> {
    choose_priority_with_prior(dec, a, stats, |_, _| None)
}
/// Multi-determinization priority search returning per-wire `(visits, q_sum_q16, det_wins)`
/// aggregated across determinizations, with an optional per-world external Q16 root prior.
///
/// Scale of `q_sum_q16`: `gx_search::tree::Outcome::root_q[i]` is the searching seat's
/// visit-weighted mean edge value in Q16 of `gx_search::sim::leaf::POT` (`65_536` = 1.0 pot
/// share; in `[0, 65_536]` for standard leaves, and up to `65_536 + urgency` at `dt = 0`
/// when `Config::urgency > 0` adds a terminal-win or elimination bonus; FPU reduction is
/// never included). Each determinization contributes `root_q[i] * root_visits[i]` to
/// `q_sum_q16` (or `(1, 0)` on a short/unvisited single-wire fallback), so the
/// visit-weighted mean Q16 value across determinizations is `q_sum_q16 / (visits as i64)`.
pub fn choose_priority_distribution_with_prior(
    dec: &mut SearchDecider,
    (sess, req, seed): (&ShadowSession, &Choose, u64),
    stats: &mut ShadowStats,
    mut root_prior: impl FnMut(&mut StagedState, &CandidateMap) -> Option<Vec<i32>>,
) -> Result<BTreeMap<u64, (u64, i64, u32)>, String> {
    let cs = &req.decision.candidates;
    let kind = cs.first().map_or("", |c| c.semantic.kind.as_str());
    let mut tot: BTreeMap<u64, (u64, i64, u32)> = BTreeMap::new();
    let dets = dec.determinizations();
    for_each_det(dec, (sess, req, dets, seed), stats, |d, i, mut s, b| {
        let cmap = CandidateMap::build(&s, req);
        if cmap.wire_to_code.is_empty() {
            return if i == 0 {
                Err(format!("unmapped:{kind}"))
            } else {
                Ok(false)
            };
        }
        let logits = root_prior(&mut s, &cmap);
        let mut best = None;
        for (wid, v, q) in d.search_root_distribution(&mut s, req, &cmap, b, logits.as_deref()) {
            let e = tot.entry(wid).or_default();
            (e.0, e.1) = (e.0.saturating_add(v), e.1.saturating_add(q));
            if best.is_none_or(|(bw, bv, bq)| (v, q, Reverse(wid)) > (bv, bq, Reverse(bw))) {
                best = Some((wid, v, q));
            }
        }
        if let Some((wid, _, _)) = best {
            tot.entry(wid).or_default().2 += 1;
        }
        Ok(true)
    })?;
    Ok(tot)
}
/// Multi-determinization priority search with an optional per-world external
/// Q16 root policy logit callback (called after staging each determinization).
pub fn choose_priority_with_prior(
    dec: &mut SearchDecider,
    a: (&ShadowSession, &Choose, u64),
    stats: &mut ShadowStats,
    root_prior: impl FnMut(&mut StagedState, &CandidateMap) -> Option<Vec<i32>>,
) -> Result<Option<u64>, String> {
    let tot = choose_priority_distribution_with_prior(dec, a, stats, root_prior)?;
    let key = |&(&w, &(v, q, m)): &(&u64, &(u64, i64, u32))| (v, q, m, Reverse(w));
    Ok(tot.iter().max_by_key(key).map(|(&w, _)| w))
}
pub(crate) fn plan_combat(
    dec: &mut SearchDecider,
    (sess, req, (is_block, gid), seed): (&ShadowSession, &Choose, (bool, u64), u64),
    stats: &mut ShadowStats,
) -> Result<Option<CombatPlan>, String> {
    let dets = dec.determinizations().min(4);
    let want = [DK::DeclareAttackers, DK::DeclareBlockers][usize::from(is_block)];
    let mut plans = Vec::with_capacity(dets as usize);
    for_each_det(dec, (sess, req, dets, seed), stats, |d, _, mut s, b| {
        let mut out = BTreeMap::new();
        if s.decision.kind == want && !s.codes.is_empty() {
            d.hbot_fallback.reset(s.seed, s.seat);
            let res = d.run_search_budget(&mut s, req, b);
            let v = d.pick_anytime(&res).1.unwrap_or(Variant::Base);
            if v != Variant::None {
                play_combat(&mut d.hbot_fallback, &mut s, req, (want, v), &mut out);
            }
        }
        plans.push(out);
        Ok(true)
    })?;
    let assignments = vote_combat(&plans);
    Ok((!plans.is_empty()).then_some(CombatPlan {
        group_id: gid,
        is_block,
        assignments,
    }))
}
/// Majority-vote per creature assignment across determinizations.
pub fn vote_combat(plans: &[BTreeMap<String, Option<String>>]) -> BTreeMap<String, Option<String>> {
    let Some(first) = plans.first() else {
        return BTreeMap::new();
    };
    let (mut srcs, mut out) = (BTreeSet::new(), BTreeMap::new());
    for p in plans {
        srcs.extend(p.keys().map(String::as_str));
    }
    for src in srcs {
        let mut cnt: BTreeMap<Option<&Option<String>>, u32> = BTreeMap::new();
        for p in plans {
            *cnt.entry(p.get(src)).or_default() += 1;
        }
        let fv = first.get(src);
        let best = cnt.into_iter().max_by_key(|&(c, n)| (n, u8::from(c == fv)));
        if let Some((Some(tgt), _)) = best {
            out.insert(src.to_owned(), tgt.clone());
        }
    }
    out
}
