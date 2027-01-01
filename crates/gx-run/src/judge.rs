//! `gx-run::judge`: what a stronger judge says a decision's candidates were
//! worth (regret R1a), the library `leaf_screen` (and the `regret` tool after
//! it) score decisions with.
//!
//! Design: [00-overview](../../../docs/hld/00-overview.md#module-map) (module
//! map row `gx-run`) and [docs/eval/README.md](../../../docs/eval/README.md)
//! (discrimination). Report-only: nothing here answers a seat in a game.
//!
//! - **The candidate rule** ([`candidates`]): the answer given, then the other
//!   listed answers in ascending code order, mana abilities left out, six at
//!   most.
//! - **Common-world playouts** ([`playouts`]): for each world `r` of `R`, the
//!   position redealt by what the answering seat may know (the search's own
//!   redeal), every candidate applied to a copy of that one world, and a
//!   policy playing each copy to the end. The r-th world is the same for every
//!   candidate, so two candidates are compared under the same hidden cards and
//!   the same draws. A candidate's truth is the answering seat's mean win
//!   share, as `pair` scores it, over the worlds its playout finished in.
//! - **Cross-fit halves** ([`Judged::regret`]): the best of six noisy means is
//!   biased upward (the winner's curse). The cross-fitted regret chooses the
//!   best candidate on the even worlds and scores it against the pick on the
//!   odd ones, then the other way round, and averages the two.
//! - **A reference answer** ([`reference`]): a policy's answer at the same
//!   position. The pick's truth less the reference's, under the same worlds,
//!   is a paired difference with no maximum in it.
//! - **Search proposes, playouts score** ([`Searcher`], [`place`]): a `pair`
//!   search arm's choice at the position, placed among the candidates (or as
//!   an extra edge after them) so the same worlds score it.
//!
//! The `regret` tool (R1b) judges recorded games: [`walk`] replays a
//! `gxgame/1` record and judges its sampled decisions, [`doc`] is the
//! `gx-regret/1` document it writes, [`reduce`] the table by arm and class,
//! [`signals`] each candidate's evaluator signals for a mixer's fit (R2).

use crate::pair::arm::{self, Arm};
use crate::pair::game::{Live, N, Tables};
use crate::pair::search_arm::{self, Kind, TT_ENTRIES, Walk};
use crate::pair::stats;
use gx_core::control::Decision;
use gx_core::legal::{class, class_of};
use gx_policy::seed::{self, decision_seed};
use gx_policy::{Hbot, WithFacts};
use gx_search::determinise::{Redeal, draw_answers};
use gx_search::eval::Spec;
use gx_search::sim::{Config, Never, Root, SearchCtx, flat};
use gx_search::tree;

/// The candidates of a judged decision, as the tree keeps at most.
pub const MAX_CANDIDATES: usize = 6;

/// The chance stream of the judge's worlds (`gx_policy::seed`'s tags are
/// eight ASCII bytes; this one was the leaf screen's, and stays its).
pub const WORLDS: u64 = u64::from_be_bytes(*b"scrnplay");

/// The candidates at a decision over `codes` answered with `base`: `base`
/// first, then the other listed answers in ascending code order, mana
/// abilities left out, six at most.
pub fn candidates(codes: &[u32], base: u16) -> Vec<u16> {
    let mut rest: Vec<u16> = (0..codes.len() as u16)
        .filter(|&i| i != base && class_of(codes[usize::from(i)]) != class::MANA)
        .collect();
    rest.sort_by_key(|&i| codes[usize::from(i)]);
    let mut out = vec![base];
    out.extend(rest.into_iter().take(MAX_CANDIDATES - 1));
    out
}

/// Four fresh seats of policy `name`, reset for game seed `seed` (a
/// game's [`Live::seed`], never its number).
pub fn seats<'p>(name: &str, t: &'p Tables, seed: u64) -> Result<[Box<dyn Arm + 'p>; N], String> {
    let policies = gx_policy::Policies::builtin();
    let mut arms = arm::table(&policies, name, name, 0, &t.book, &t.facts)?;
    for (s, p) in arms.iter_mut().enumerate() {
        p.reset(seed, s as u8);
    }
    Ok(arms)
}

/// `name`'s answer at `live`'s posed decision over `codes`, from fresh seats
/// reset for game seed `seed` (a seat's memory of the game so far is not
/// replayed); nothing is applied.
pub fn reference(
    name: &str,
    t: &Tables,
    seed: u64,
    live: &Live,
    codes: &[u32],
) -> Result<u16, String> {
    let mut pols = seats(name, t, seed)?;
    let mut at = live.fork();
    let seat = usize::from(at.dec.answerer);
    Ok(at.ask(t, seed, &mut *pols[seat], codes))
}

/// How a playout judge plays: the policy at every seat, the worlds, and the
/// decisions after which a playout stops unfinished.
#[derive(Clone, Copy, Debug)]
pub struct Playouts<'a> {
    pub policy: &'a str,
    pub worlds: u32,
    pub cap: u64,
}

/// The answering seat's win share after each candidate, world by world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Judged {
    /// The candidates judged.
    pub n: usize,
    /// One row per world the redeal kept: its index, and each candidate's
    /// share there (`None` when its playout stalled or hit the cap).
    pub worlds: Vec<(u32, Vec<Option<f64>>)>,
}

/// Regret of one pick, in the answering seat's win share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regret {
    /// The best mean less the pick's, over every world (biased upward).
    pub raw: f64,
    /// Chosen on one half of the worlds, scored on the other, both ways
    /// averaged; `None` when neither half scores both.
    pub cross: Option<f64>,
    /// The reference's mean less the pick's; `None` without a reference.
    pub relative: Option<f64>,
}

/// The index of the largest value, the first on a tie, among those present.
fn best(v: &[Option<f64>]) -> Option<usize> {
    let mut at: Option<usize> = None;
    for (i, x) in v.iter().enumerate() {
        if let Some(x) = *x
            && at.is_none_or(|j| v[j].is_some_and(|y| x > y))
        {
            at = Some(i);
        }
    }
    at
}

impl Judged {
    /// Each candidate's mean over the worlds `keep` takes; `None` with none.
    pub fn means(&self, keep: impl Fn(u32) -> bool) -> Vec<Option<f64>> {
        let mut sum = vec![(0.0f64, 0u64); self.n];
        for (_, row) in self.worlds.iter().filter(|(r, _)| keep(*r)) {
            for (s, v) in sum.iter_mut().zip(row) {
                if let Some(v) = v {
                    s.0 += v;
                    s.1 += 1;
                }
            }
        }
        sum.iter()
            .map(|&(s, n)| (n > 0).then(|| s / n as f64))
            .collect()
    }

    /// Each candidate's truth: its mean over every world.
    pub fn truth(&self) -> Vec<Option<f64>> {
        self.means(|_| true)
    }

    /// Candidate `pick`'s regret, and against candidate `reference`'s.
    pub fn regret(&self, pick: usize, reference: Option<usize>) -> Option<Regret> {
        let all = self.truth();
        let p = (*all.get(pick)?)?;
        let raw = all[best(&all)?]? - p;
        let halves = [self.means(|r| r % 2 == 0), self.means(|r| r % 2 == 1)];
        let mut cross = Vec::new();
        for (a, b) in [(0, 1), (1, 0)] {
            let k = best(&halves[a]);
            if let Some((top, at)) = k.and_then(|k| halves[b][k].zip(halves[b][pick])) {
                cross.push(top - at);
            }
        }
        let cross = (!cross.is_empty()).then(|| cross.iter().sum::<f64>() / cross.len() as f64);
        let relative = reference.and_then(|r| all.get(r).copied().flatten().map(|v| v - p));
        Some(Regret {
            raw,
            cross,
            relative,
        })
    }
}

/// Plays `cands` out at `live` under `p`: each of `p.worlds` worlds redealt by
/// what the answering seat may know, from game `seed`'s [`WORLDS`] stream at
/// this decision. A world the redeal refuses, or whose legal list is not the
/// position's, is left out; a candidate whose playout stalls or reaches the
/// cap has no entry there. A policy the registry lacks leaves every world out.
pub fn playouts(p: &Playouts<'_>, t: &Tables, seed: u64, live: &mut Live, cands: &[u16]) -> Judged {
    let seat = usize::from(live.dec.answerer);
    let listed = live.codes(t);
    let mut redeal = Redeal::new();
    let mut out = Judged {
        n: cands.len(),
        worlds: Vec::new(),
    };
    for r in 0..p.worlds {
        let ws = seed::stream(seed::child(seed, WORLDS), live.decisions, u64::from(r));
        let mut world = live.fork();
        let dealt = redeal.world(
            &live.g,
            &live.d,
            &mut world.g,
            &mut world.d,
            live.dec.answerer,
            ws,
        );
        if dealt.is_ok() && redeal.has_secrets() {
            draw_answers(&mut world.g, &t.book, live.dec.answerer, ws);
        }
        if dealt.is_err() || world.codes(t) != listed {
            continue;
        }
        let mut row = Vec::with_capacity(cands.len());
        for &i in cands {
            let mut game = world.fork();
            let Ok(mut pols) = seats(p.policy, t, seed) else {
                return Judged {
                    n: cands.len(),
                    worlds: Vec::new(),
                };
            };
            let mut ok = game.apply(t, i).is_ok();
            let limit = game.decisions + p.cap;
            while ok && !game.over && game.decisions < limit {
                let codes = game.codes(t);
                if codes.is_empty() {
                    ok = false;
                    break;
                }
                let s = usize::from(game.dec.answerer);
                let i = game.ask(t, seed, &mut *pols[s], &codes);
                ok = game.apply(t, i).is_ok();
            }
            row.push((ok && game.over).then(|| stats::shares(&game.played())[seat]));
        }
        out.worlds.push((r, row));
    }
    out
}

/// A `pair` search arm, read by `pair`'s own grammar.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    pub name: String,
    pub kind: Kind,
    pub cfg: Config,
    pub walk: Walk,
    /// The evaluator its block writes (`[seat.eval]`), else the default.
    pub eval: Spec,
}

impl Search {
    /// A `search-` arm name as `pair` reads it; anything else is refused.
    pub fn of(text: &str) -> Result<Search, String> {
        match search_arm::named(text) {
            Some(Ok(n)) => Ok(Search {
                name: n.label,
                kind: n.kind,
                cfg: n.cfg,
                walk: n.walk,
                eval: n.eval,
            }),
            Some(Err(e)) => Err(e),
            None => Err(format!("a search arm ({})", search_arm::FORMS)),
        }
    }
}

/// The searcher an arm holds, as `pair`'s search arm builds it.
enum Engine<'p> {
    Flat(Box<flat::Searcher<'p>>),
    Tree(Box<tree::Searcher<'p>>),
    TreeHbot(Box<tree::Searcher<'p, WithFacts<'p, Hbot>>>),
}

/// A search judge: a search arm asked at a position for the answering seat.
/// Built once a run and kept, as a `pair` seat keeps its own across a game.
pub struct Searcher<'p> {
    pub spec: Search,
    engine: Engine<'p>,
}

impl<'p> Searcher<'p> {
    /// `spec`'s searcher over `t`'s program, its walk's facts attached.
    pub fn new(spec: &Search, t: &'p Tables) -> Self {
        let resolved_eval = spec
            .eval
            .resolve()
            .with_facts(std::sync::Arc::new(t.facts.clone()));
        let engine = match (spec.kind, spec.walk) {
            (Kind::Flat, _) => Engine::Flat(
                flat::Searcher::new(&t.book)
                    .with_eval(resolved_eval)
                    .with_repeat_guard()
                    .into(),
            ),
            (Kind::Tree, Walk::Heuristic) => {
                let mut s = tree::Searcher::new(&t.book)
                    .with_eval(resolved_eval)
                    .with_repeat_guard();
                if spec.cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::Tree(Box::new(s))
            }
            (Kind::Tree, Walk::Hbot) => {
                let pol = WithFacts::new(Hbot::new(), &t.facts);
                let mut s = tree::Searcher::with_policy(&t.book, pol)
                    .with_eval(resolved_eval)
                    .with_repeat_guard();
                if spec.cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::TreeHbot(Box::new(s))
            }
        };
        Searcher {
            spec: spec.clone(),
            engine,
        }
    }

    /// The arm's choice at `live`'s posed decision over `codes`, for game
    /// seed `seed` ([`Live::seed`]), `prev` the decision answered just before it: the root's
    /// `Outcome.choice`, with the decision seed the seat would be asked with
    /// in `pair` (`gx_policy::seed::decision_seed`).
    pub fn choose(
        &mut self,
        t: &Tables,
        seed: u64,
        live: &Live,
        prev: Option<&Decision>,
        codes: &[u32],
    ) -> u16 {
        let seat = live.dec.answerer;
        let ordinal = live.ordinal.get(usize::from(seat)).copied().unwrap_or(0);
        let cx = SearchCtx {
            seed: decision_seed(seed, seat, u64::from(ordinal)),
        };
        let root = Root::new(&live.g, &live.d, &t.book, live.dec, codes);
        let cfg = &self.spec.cfg;
        match &mut self.engine {
            Engine::Flat(s) => s.run(&root, &cx, cfg, &mut Never).choice,
            Engine::Tree(s) => s.run(&root.after(prev), &cx, cfg, &mut Never).choice,
            Engine::TreeHbot(s) => s.run(&root.after(prev), &cx, cfg, &mut Never).choice,
        }
    }
}

/// Where each proposed choice sits among a point's candidates: its position
/// there, or a new edge after them (`extra` lists those edges' indices, each
/// once), so the playouts score every proposal under the same worlds.
pub fn place(cands: &[u16], choices: &[u16]) -> (Vec<usize>, Vec<u16>) {
    let mut extra: Vec<u16> = Vec::new();
    let at = choices
        .iter()
        .map(|&i| match cands.iter().position(|&c| c == i) {
            Some(k) => k,
            None => {
                let k = extra.iter().position(|&e| e == i).unwrap_or_else(|| {
                    extra.push(i);
                    extra.len() - 1
                });
                cands.len() + k
            }
        })
        .collect();
    (at, extra)
}

pub mod doc;
pub mod reduce;
pub mod signals;
pub mod walk;

#[cfg(test)]
mod tests;
