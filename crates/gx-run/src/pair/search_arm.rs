//! Search arms: the flat strategy or the tree over the heuristic walk.
//!
//! At a searched point (`walk::searched`) the arm runs its searcher from the
//! live position and answers with its choice. Every other decision is
//! answered by the registry's `heuristic`, so a point the search skips is
//! exactly the heuristic's answer.
//!
//! The tree arm plays a declaration as the tree chose it: at the first
//! decision of an attack or block declaration it keeps the chosen macro
//! variant (`Outcome.variant`) and answers the declaration's later decisions
//! with `macro_step`, or with the heuristic's answer when the variant has no
//! legal step (`NO_STEP`). The heuristic is asked at every declaration
//! decision, so its block memory sees the whole declaration.
//!
//! A plan edge is played too: when the tree chose a payment plan
//! (`Outcome.plan`), the arm holds a [`Follow`] and answers the plan's sources
//! one by one and then the cast, at each decision, instead of the plain cast
//! (`o.choice`) that automatic payment would pay with its own plan.
//!
//! Names: `search-flat` and `search-tree` are [`Config::DEFAULT`];
//! `search-flat-<sims>` and `search-tree-<sims>` set the simulations and a
//! 48-decision walk (the depth of the report-only search-sim rows).
//! The tree takes suffixes after its simulations, in this order and each at
//! most once: `-tt` ([`Config::tt`]: the searcher reserves [`TT_ENTRIES`]
//! positions once when it is built, before any search, experiment X1),
//! `-skip` (`skip_pass`), `-opp<N>` (`opponent_limit` N in 1..=6; `-opp0` is
//! `opponent_nodes` off), `-pay<N>` (`payment_plans` N in 1..=3), `-leaf1`
//! (`leaf: Leaf::Played`) or, in its place, `-w<life>.<hand>.<permanents>.<stats>.<commander>`
//! (`leaf: Leaf::Weighted`, a weight row of the leaf's signals, the
//! commander weight written unsigned: `-w1.2.1.1.2` is the plain leaf and
//! `-w1.0.3.1.2` the played leaf with a card in hand worth nothing, LEAF-1;
//! a sixth entry weighs a spell on the stack, `-w1.2.3.1.2.2`, LEAF-3),
//! and `-settle` (`leaf_settle: Settle::Stack`), as in
//! `search-tree-100-skip-opp2-pay3-leaf1-settle`. `search-tree-tt-<sims>` is an alias of
//! `search-tree-<sims>-tt`. The flat strategy takes no suffix.
//!
//! The last tree suffix, `-hbot` (SRCH-WALK1), is not a [`Config`] field: the
//! tree walks with `hbot` (its card facts attached, [`WithFacts`]) instead of
//! `heuristic`, and the arm's own base answers come from `hbot` too. See
//! [`Walk`].
//!
//! Every tree search adds to process-wide counters that [`report`] prints at
//! the end of a run (the cost row: searches, nodes, decisions walked and
//! replayed). No clock is read.

use std::sync::atomic::{AtomicU64, Ordering};

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::class_of;
use gx_encode::facts::CardFacts;
use gx_policy::Ctx as PolCtx;
use gx_policy::{Hbot, Policies, Policy, WithFacts};
use gx_search::sim::flat;
use gx_search::sim::leaf::Weights;
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Leaf, Never, Root, SearchCtx, Settle};
use gx_search::tree;
use gx_search::tree::follow::{Follow, Live};
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step};
use gx_view::ce::part::Program;

use crate::pair::arm::{Arm, Bot, Pos};

/// The walk depth of a `search-flat-<sims>` or `search-tree-<sims>` arm.
const WALK_CAP: u32 = 48;

/// Positions a `-tt` arm's table holds, reserved once before its first search.
const TT_ENTRIES: u32 = 4096;

/// The accepted forms, for an error text.
pub const FORMS: &str = "search-flat, search-flat-<sims>, search-tree, search-tree-<sims>, \
     and on the tree after the simulations the suffixes -tt, -skip, -opp<N> (0..=6), -pay<N> \
     (1..=3), -leaf1 or -w<life>.<hand>.<permanents>.<stats>.<commander> (a leaf weight row, each \
     0..=99), -settle, -hbot, in that order, each once; search-tree-tt[-<sims>] is an alias of \
     search-tree[-<sims>]-tt";

/// Which search an arm runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// SR1B's flat strategy.
    Flat,
    /// SR2B's tree.
    Tree,
}

/// The policy a tree walks its simulations with, and the arm answers its
/// own non-searched decisions with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// The registry's `heuristic` (the default).
    Heuristic,
    /// `hbot`, with the run's card facts attached (`-hbot`).
    Hbot,
}

/// The searcher an arm holds. The `hbot` tree is boxed: it carries five
/// copies of the walk policy, and the enum stays the size of the others.
enum Engine<'p> {
    Flat(flat::Searcher<'p>),
    Tree(tree::Searcher<'p>),
    TreeHbot(Box<tree::Searcher<'p, WithFacts<'p, Hbot>>>),
}

/// A searching seat.
pub struct SearchArm<'p> {
    name: String,
    s: Engine<'p>,
    st: Seat,
}

/// What a searching seat keeps beside its searcher.
struct Seat {
    cfg: Config,
    prev: Option<Decision>,
    /// The macro variant of the declaration in progress, if the tree chose
    /// one at its first decision.
    decl: Option<Variant>,
    /// The payment plan being played, if the tree chose one.
    follow: Follow,
    base: Bot,
}

/// Tree searches, and their summed counters, over the whole run.
static SEARCHES: AtomicU64 = AtomicU64::new(0);
static NODES: AtomicU64 = AtomicU64::new(0);
static WALKED: AtomicU64 = AtomicU64::new(0);
static REPLAYED: AtomicU64 = AtomicU64::new(0);
static DIVERGED: AtomicU64 = AtomicU64::new(0);
static MACRO_STEPS: AtomicU64 = AtomicU64::new(0);
/// Transposition probes and the probes that linked a node already in the
/// table, over every tree search of the run.
static TT_PROBES: AtomicU64 = AtomicU64::new(0);
static TT_HITS: AtomicU64 = AtomicU64::new(0);
/// The summed depth of every search's deepest node.
static DEPTHS: AtomicU64 = AtomicU64::new(0);
/// The knob counters of every tree search: passes skipped (`skip_pass`), and
/// the payment-plan edges merged, short and floating (`payment_plans`).
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static PLAN_MERGED: AtomicU64 = AtomicU64::new(0);
static PLAN_SHORT: AtomicU64 = AtomicU64::new(0);
static PLAN_FLOAT: AtomicU64 = AtomicU64::new(0);
static PLAN_EXACT: AtomicU64 = AtomicU64::new(0);
/// What the seat itself did with plans: searches whose root listed a plan,
/// searches that chose one, plans played to the cast, plans dropped, and the
/// live pool at the cast (exact, short, floating).
static ROOT_PLANS: AtomicU64 = AtomicU64::new(0);
static CHOSE_PLAN: AtomicU64 = AtomicU64::new(0);
static PLAYED_PLAN: AtomicU64 = AtomicU64::new(0);
static DROPPED_PLAN: AtomicU64 = AtomicU64::new(0);
static LIVE_EXACT: AtomicU64 = AtomicU64::new(0);
static LIVE_SHORT: AtomicU64 = AtomicU64::new(0);
static LIVE_FLOAT: AtomicU64 = AtomicU64::new(0);
/// Every tree search's leaves: scored, scored with the stack not empty, and
/// the decisions `leaf_settle` answered first (LEAF-4).
static SCORED: AtomicU64 = AtomicU64::new(0);
static LEAF_STACK: AtomicU64 = AtomicU64::new(0);
static SETTLED: AtomicU64 = AtomicU64::new(0);
/// Searches whose choice is not the heuristic's, by the high nibble of the
/// base code's class and of the chosen code's class (`legal::class`).
static CHANGED: [[AtomicU64; 16]; 16] = [const { [const { AtomicU64::new(0) }; 16] }; 16];

/// The settings a search arm name asks for: `None` when it is not a `search-`
/// name, `Some(Err)` when it is one in no accepted form.
#[cfg(test)]
pub fn config(name: &str) -> Option<Result<(Kind, Config), String>> {
    spec(name).map(|r| r.map(|(kind, cfg, _)| (kind, cfg)))
}

/// [`config`] and the walk policy (`-hbot`) the name asks for.
pub fn spec(name: &str) -> Option<Result<(Kind, Config, Walk), String>> {
    let rest = name.strip_prefix("search-")?;
    let bad = || format!("no search arm called {name:?}; the accepted forms are {FORMS}");
    let (kind, n) = if let Some(n) = rest.strip_prefix("flat") {
        (Kind::Flat, n)
    } else if let Some(n) = rest.strip_prefix("tree") {
        (Kind::Tree, n)
    } else {
        return Some(Err(bad()));
    };
    Some(parse(kind, n).ok_or_else(bad))
}

/// A count of digits only (`u32::from_str` also takes a `+`).
fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

/// A leaf weight row, `<life>.<hand>.<permanents>.<stats>.<commander>` (LEAF-1)
/// and optionally `.<stack>` (LEAF-3; 0 when left out): counts of digits, each
/// at most 99. The commander weight is written unsigned and applied negative,
/// as the formula subtracts it.
fn weights(s: &str) -> Option<Weights> {
    let mut it = s.split('.');
    let mut next = || -> Option<i16> {
        let n = digits(it.next()?)?;
        i16::try_from(n).ok().filter(|&n| n <= 99)
    };
    let w = Weights {
        life: next()?,
        hand: next()?,
        permanents: next()?,
        stats: next()?,
        commander: -next()?,
        stack: 0,
    };
    match it.next() {
        None => Some(w),
        Some(t) => {
            let stack = i16::try_from(digits(t)?).ok().filter(|&n| n <= 99)?;
            it.next().is_none().then_some(Weights { stack, ..w })
        }
    }
}

/// One tree option token: its rank in the grammar, `Some(None)` when `t` is
/// not a tree option (it is the simulations), `None` when it is malformed.
fn tree_option(t: &str, cfg: &mut Config, walk: &mut Walk) -> Option<Option<u8>> {
    let r = match t {
        "tt" => {
            cfg.tt = true;
            1
        }
        "skip" => {
            cfg.skip_pass = true;
            2
        }
        _ if t.starts_with("opp") => {
            let n = u8::try_from(digits(&t[3..])?).ok()?;
            match n {
                0 => cfg.opponent_nodes = false,
                1..=6 => cfg.opponent_limit = n,
                _ => return None,
            }
            3
        }
        _ if t.starts_with("pay") => {
            let n = u8::try_from(digits(&t[3..])?).ok()?;
            if !(1..=3).contains(&n) {
                return None;
            }
            cfg.payment_plans = n;
            4
        }
        "leaf1" => {
            cfg.leaf = Leaf::Played;
            5
        }
        _ if t.starts_with('w') => {
            cfg.leaf = Leaf::Weighted(weights(&t[1..])?);
            5
        }
        "settle" => {
            cfg.leaf_settle = Settle::Stack;
            6
        }
        "hbot" => {
            *walk = Walk::Hbot;
            7
        }
        _ => return Some(None),
    };
    Some(Some(r))
}

/// The settings behind `rest`, what follows `flat` or `tree`: `-<sims>`, then
/// on the tree `-tt`, `-skip`, `-opp<N>`, `-pay<N>`, `-leaf1` or `-w<row>`, `-settle`, `-hbot`, each at
/// most once and in that order. `-tt` before `-<sims>` is the one alias.
fn parse(kind: Kind, rest: &str) -> Option<(Kind, Config, Walk)> {
    let mut cfg = Config::DEFAULT;
    let mut walk = Walk::Heuristic;
    let mut toks = rest.split('-');
    if toks.next() != Some("") {
        return None;
    }
    // The tree's options rank in the order the grammar fixes; a token must rank
    // above the one before it.
    let mut rank = 0u8;
    let mut sims = false;
    for t in toks {
        let r = match if kind == Kind::Tree {
            tree_option(t, &mut cfg, &mut walk)?
        } else {
            None
        } {
            Some(r) => r,
            None => {
                // The simulations: first, or right after an aliased `-tt`.
                let n = digits(t).filter(|&n| n > 0)?;
                if sims || rank > 1 {
                    return None;
                }
                sims = true;
                cfg.sims = n;
                cfg.walk_cap = WALK_CAP;
                continue;
            }
        };
        if r <= rank {
            return None;
        }
        rank = r;
    }
    Some((kind, cfg, walk))
}

/// A fresh search arm called `name` over `program`, or `None` for a name that
/// is not a `search-` one.
///
/// `facts` is the run's table (built once, borrowed by every arm); the `hbot`
/// walk attaches it, the others ignore it.
pub fn of<'p>(
    policies: &Policies,
    name: &str,
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Option<Result<Box<dyn Arm + 'p>, String>> {
    Some(spec(name)?.map(|(kind, cfg, walk)| {
        let base = match walk {
            Walk::Heuristic => "heuristic",
            Walk::Hbot => "hbot",
        };
        let base = Bot::of(policies, base).expect("the registry has the walk's policy");
        let s = match (kind, walk) {
            (Kind::Flat, _) => Engine::Flat(flat::Searcher::new(program)),
            (Kind::Tree, Walk::Heuristic) => {
                let mut s = tree::Searcher::new(program);
                if cfg.tt {
                    // The table's only allocation, before the first run.
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::Tree(s)
            }
            (Kind::Tree, Walk::Hbot) => {
                let pol = WithFacts::new(Hbot::new(), facts);
                let mut s = tree::Searcher::with_policy(program, pol);
                if cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::TreeHbot(Box::new(s))
            }
        };
        Box::new(SearchArm {
            name: name.to_owned(),
            s,
            st: Seat {
                cfg,
                prev: None,
                decl: None,
                follow: Follow::NONE,
                base,
            },
        }) as Box<dyn Arm + 'p>
    }))
}

/// The tree's cost row over the run, or `None` when no tree searched.
pub fn report() -> Option<String> {
    let n = SEARCHES.load(Ordering::Relaxed);
    if n == 0 {
        return None;
    }
    let per = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / n as f64;
    Some(
        format!(
            "pair: tree cost: {n} searches; per search {:.1} nodes, {:.1} decisions walked, \
         {:.1} replayed, {:.2} diverged, {:.1} deep; {} declaration steps played by macro; \
         transposition: {} probes, {} hits ({:.1}%); knobs per search: {:.2} skipped, \
         {:.2} plans merged, {:.2} plans short, {:.2} plans floating, {:.2} plans exact; \
         plans played by the seat: {} searches listed a plan, {} chose one, {} played to the \
         cast, {} dropped; live pool at the cast: {} exact, {} short, {} floating",
            per(&NODES),
            per(&WALKED),
            per(&REPLAYED),
            per(&DIVERGED),
            per(&DEPTHS),
            MACRO_STEPS.load(Ordering::Relaxed),
            TT_PROBES.load(Ordering::Relaxed),
            TT_HITS.load(Ordering::Relaxed),
            hit_rate(),
            per(&SKIPPED),
            per(&PLAN_MERGED),
            per(&PLAN_SHORT),
            per(&PLAN_FLOAT),
            per(&PLAN_EXACT),
            ROOT_PLANS.load(Ordering::Relaxed),
            CHOSE_PLAN.load(Ordering::Relaxed),
            PLAYED_PLAN.load(Ordering::Relaxed),
            DROPPED_PLAN.load(Ordering::Relaxed),
            LIVE_EXACT.load(Ordering::Relaxed),
            LIVE_SHORT.load(Ordering::Relaxed),
            LIVE_FLOAT.load(Ordering::Relaxed),
        ) + &leaves()
            + &changed(),
    )
}

/// The leaves scored, the share with the stack not empty, and the decisions
/// settled per leaf.
fn leaves() -> String {
    let n = SCORED.load(Ordering::Relaxed);
    let per = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / n.max(1) as f64;
    format!(
        "; leaves: {n} scored, {:.1}% on a stack, {:.2} decisions settled per leaf",
        100.0 * per(&LEAF_STACK),
        per(&SETTLED)
    )
}

/// The searches whose choice left the heuristic's, as `base class -> chosen
/// class: count` (class bytes as `legal::class` names them, high nibble).
fn changed() -> String {
    let mut out = String::from("; changed from the heuristic:");
    let mut any = false;
    for (b, row) in CHANGED.iter().enumerate() {
        for (c, n) in row.iter().enumerate() {
            let n = n.load(Ordering::Relaxed);
            if n > 0 {
                any = true;
                out += &format!(" {:#04x}->{:#04x} {n}", b << 4, c << 4);
            }
        }
    }
    if !any {
        out += " none";
    }
    out
}

/// The share of probes that hit, in percent; `0.0` when nothing probed.
fn hit_rate() -> f64 {
    let probes = TT_PROBES.load(Ordering::Relaxed);
    if probes == 0 {
        return 0.0;
    }
    100.0 * TT_HITS.load(Ordering::Relaxed) as f64 / probes as f64
}

fn count(o: &tree::Outcome) {
    SEARCHES.fetch_add(1, Ordering::Relaxed);
    NODES.fetch_add(u64::from(o.nodes), Ordering::Relaxed);
    WALKED.fetch_add(o.decisions, Ordering::Relaxed);
    REPLAYED.fetch_add(o.replayed, Ordering::Relaxed);
    DIVERGED.fetch_add(u64::from(o.diverged), Ordering::Relaxed);
    TT_PROBES.fetch_add(u64::from(o.tt_probes), Ordering::Relaxed);
    TT_HITS.fetch_add(u64::from(o.tt_hits), Ordering::Relaxed);
    DEPTHS.fetch_add(u64::from(o.max_depth), Ordering::Relaxed);
    SKIPPED.fetch_add(u64::from(o.skipped), Ordering::Relaxed);
    PLAN_MERGED.fetch_add(u64::from(o.plan_merged), Ordering::Relaxed);
    PLAN_SHORT.fetch_add(u64::from(o.plan_short), Ordering::Relaxed);
    PLAN_FLOAT.fetch_add(u64::from(o.plan_float), Ordering::Relaxed);
    PLAN_EXACT.fetch_add(u64::from(o.plan_exact), Ordering::Relaxed);
    ROOT_PLANS.fetch_add(u64::from(o.root_plans > 0), Ordering::Relaxed);
    CHOSE_PLAN.fetch_add(u64::from(o.plan.is_some()), Ordering::Relaxed);
    SCORED.fetch_add(u64::from(o.scored), Ordering::Relaxed);
    LEAF_STACK.fetch_add(u64::from(o.leaf_stack), Ordering::Relaxed);
    SETTLED.fetch_add(o.settled, Ordering::Relaxed);
}

/// Counts what a followed plan step reported: the cast played with the pool
/// it found, or the plan dropped.
fn count_live(live: Option<Live>) {
    let (played, counter) = match live {
        Some(Live::Exact) => (1, &LIVE_EXACT),
        Some(Live::Short) => (1, &LIVE_SHORT),
        Some(Live::Float) => (1, &LIVE_FLOAT),
        Some(Live::Dropped) => {
            DROPPED_PLAN.fetch_add(1, Ordering::Relaxed);
            return;
        }
        None => return,
    };
    PLAYED_PLAN.fetch_add(played, Ordering::Relaxed);
    counter.fetch_add(1, Ordering::Relaxed);
}

/// Whether `dec` continues the declaration `prev` was part of.
fn continues(dec: &Decision, prev: Option<&Decision>) -> bool {
    declaration(dec)
        && prev
            .is_some_and(|p| (p.kind, p.answerer, p.frame) == (dec.kind, dec.answerer, dec.frame))
}

impl Seat {
    /// The tree's answer at `dec`: a search at a searched point, the kept
    /// macro variant inside a declaration, the walk policy's answer elsewhere.
    fn tree_answer<P: Policy + Clone>(
        &mut self,
        s: &mut tree::Searcher<'_, P>,
        pos: &mut Pos<'_, '_>,
        dec: &Decision,
        codes: &[u32],
        cx: &PolCtx,
    ) -> u16 {
        let decl = declaration(dec);
        // The heuristic answers every declaration decision, so its block
        // memory follows the declaration; its answer is the fallback.
        let base = decl.then(|| self.base.answer(pos, dec, codes, cx));
        if continues(dec, self.prev.as_ref()) {
            let base = base.unwrap_or(0);
            return match self.decl {
                Some(v) => {
                    let step = macro_step(v, &*pos.g, dec, codes, base);
                    MACRO_STEPS.fetch_add(1, Ordering::Relaxed);
                    if step == NO_STEP { base } else { step }
                }
                None => base,
            };
        }
        self.decl = None;
        if self.follow.holds() {
            let (step, live) = self.follow.next(&mut *pos.g, dec, codes);
            count_live(live);
            if let Some(step) = step {
                return step;
            }
        }
        let prev = self.prev.map(|p| (p.kind, p.answerer, p.frame));
        if !searched(dec, prev) {
            return base.unwrap_or_else(|| self.base.answer(pos, dec, codes, cx));
        }
        let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes).after(self.prev.as_ref());
        let o = s.run(&root, &SearchCtx { seed: cx.seed }, &self.cfg, &mut Never);
        count(&o);
        if o.choice != o.base {
            let class =
                |i: u16| usize::from(codes.get(usize::from(i)).map_or(0, |&c| class_of(c)) >> 4);
            CHANGED[class(o.base)][class(o.choice)].fetch_add(1, Ordering::Relaxed);
        }
        if decl && o.searched {
            self.decl = o.variant;
        }
        self.follow = Follow::start(&o, dec);
        if self.follow.holds() {
            let (step, live) = self.follow.next(&mut *pos.g, dec, codes);
            count_live(live);
            if let Some(step) = step {
                return step;
            }
        }
        o.choice
    }
}

impl Arm for SearchArm<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.st.base.reset(seed, seat);
        self.st.prev = None;
        self.st.decl = None;
        self.st.follow = Follow::NONE;
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let st = &mut self.st;
        let choice = match &mut self.s {
            Engine::Tree(s) => st.tree_answer(s, pos, dec, codes, cx),
            Engine::TreeHbot(s) => st.tree_answer(&mut **s, pos, dec, codes, cx),
            Engine::Flat(s) => {
                let prev: Option<(DecisionKind, u8, u16)> =
                    st.prev.map(|p| (p.kind, p.answerer, p.frame));
                if searched(dec, prev) {
                    let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes);
                    s.run(&root, &SearchCtx { seed: cx.seed }, &st.cfg, &mut Never)
                        .choice
                } else {
                    st.base.answer(pos, dec, codes, cx)
                }
            }
        };
        st.prev = Some(*dec);
        choice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve() {
        assert_eq!(
            config("search-flat"),
            Some(Ok((Kind::Flat, Config::DEFAULT)))
        );
        assert_eq!(
            config("search-tree"),
            Some(Ok((Kind::Tree, Config::DEFAULT)))
        );
        let (k, c) = config("search-flat-16").unwrap().unwrap();
        assert_eq!((k, c.sims, c.walk_cap), (Kind::Flat, 16, 48));
        assert_eq!(c.candidates, Config::DEFAULT.candidates);
        let (k, c) = config("search-tree-400").unwrap().unwrap();
        assert_eq!((k, c.sims, c.walk_cap), (Kind::Tree, 400, 48));
        assert!(!c.tt);
        let (k, c) = config("search-tree-tt").unwrap().unwrap();
        assert_eq!(
            (k, c),
            (
                Kind::Tree,
                Config {
                    tt: true,
                    ..Config::DEFAULT
                }
            )
        );
        let (k, c) = config("search-tree-tt-80").unwrap().unwrap();
        assert_eq!((k, c.sims, c.walk_cap, c.tt), (Kind::Tree, 80, 48, true));
        assert_eq!(c.candidates, Config::DEFAULT.candidates);
        assert!(config("heuristic").is_none());
        for bad in [
            "search-",
            "search-trees",
            "search-flat-",
            "search-flat-0",
            "search-flat-x",
            "search-flatx",
            "search-flat-tt",
            "search-tree-",
            "search-tree-0",
            "search-tree-+5",
            "search-tree-tt-",
            "search-tree-tt-0",
            "search-tree-tt-+5",
            "search-tree-ttx",
        ] {
            let e = config(bad).unwrap().unwrap_err();
            assert!(e.contains(FORMS), "{bad}: {e}");
        }
    }

    #[test]
    fn knob_suffixes() {
        let (k, c) = config("search-tree-100-skip-opp2-pay3").unwrap().unwrap();
        assert_eq!(k, Kind::Tree);
        assert_eq!(
            c,
            Config {
                sims: 100,
                walk_cap: 48,
                skip_pass: true,
                opponent_limit: 2,
                payment_plans: 3,
                ..Config::DEFAULT
            }
        );
        let (_, c) = config("search-tree-100-opp0").unwrap().unwrap();
        assert_eq!(
            c,
            Config {
                sims: 100,
                walk_cap: 48,
                opponent_nodes: false,
                ..Config::DEFAULT
            }
        );
        let (_, c) = config("search-tree-tt-100").unwrap().unwrap();
        assert_eq!(config("search-tree-100-tt").unwrap().unwrap().1, c);
        let (_, c) = config("search-tree-skip").unwrap().unwrap();
        assert_eq!(
            c,
            Config {
                skip_pass: true,
                ..Config::DEFAULT
            }
        );
        let (_, c) = config("search-tree-100-leaf1-settle").unwrap().unwrap();
        assert_eq!(
            c,
            Config {
                sims: 100,
                walk_cap: 48,
                leaf: Leaf::Played,
                leaf_settle: Settle::Stack,
                ..Config::DEFAULT
            }
        );
        let hb = |n: &str| spec(n).unwrap().map(|(_, c, w)| (c, w));
        let (c, w) = hb("search-tree-100-leaf1-settle-hbot").unwrap();
        assert_eq!(
            (c.sims, c.leaf, c.leaf_settle),
            (100, Leaf::Played, Settle::Stack)
        );
        assert_eq!(w, Walk::Hbot);
        let (c, w) = hb("search-tree-hbot").unwrap();
        assert_eq!((c, w), (Config::DEFAULT, Walk::Hbot));
        let (c, w) = hb("search-tree-tt-100-hbot").unwrap();
        assert!(c.tt && c.sims == 100 && w == Walk::Hbot);
        assert_eq!(hb("search-tree-100").unwrap().1, Walk::Heuristic);
        assert_eq!(config("search-tree-100-hbot").unwrap().unwrap().1.sims, 100);
        let (_, c) = config("search-tree-100-pay2-settle").unwrap().unwrap();
        assert!(c.payment_plans == 2 && c.leaf_settle == Settle::Stack && c.leaf == Leaf::Played);
        let (_, c) = config("search-tree-100-tt-skip-opp6-pay1")
            .unwrap()
            .unwrap();
        assert!(c.tt && c.skip_pass && c.opponent_limit == 6 && c.payment_plans == 1);
        // A weight row is an arm (LEAF-1): the plain and played rows by their
        // numbers, and a row no named leaf has.
        let row = |n: &str| config(n).unwrap().unwrap().1.leaf.weights();
        assert_eq!(row("search-tree-100-w1.2.1.1.2"), Weights::PLAIN);
        assert_eq!(row("search-tree-100-w1.2.3.1.2-settle"), Weights::PLAYED);
        assert_eq!(row("search-tree-100-leaf1"), Weights::PLAYED);
        // A sixth entry weighs a spell on the stack (LEAF-3); left out, it is 0.
        assert_eq!(row("search-tree-100-w1.2.3.1.2.2"), Weights::COUNTED);
        assert_eq!(row("search-tree-100-w1.2.3.1.2.0"), Weights::PLAYED);
        let (_, c) = config("search-tree-100-w1.0.3.1.2-settle")
            .unwrap()
            .unwrap();
        assert_eq!(
            (c.leaf, c.leaf_settle),
            (
                Leaf::Weighted(Weights {
                    hand: 0,
                    ..Weights::PLAYED
                }),
                Settle::Stack
            )
        );
        for bad in [
            "search-tree-100-w",
            "search-tree-100-w1.2.3.1",
            "search-tree-100-w1.2.3.1.-2",
            "search-tree-100-w1.2.100.1.2",
            "search-tree-100-w1.2.3.1.2.2.0",
            "search-tree-100-w1.2.3.1.2.100",
            "search-tree-100-w1.2.3.1.2.",
            "search-tree-100-leaf1-w1.2.3.1.2",
            "search-tree-100-settle-w1.2.3.1.2",
            "search-flat-100-w1.2.3.1.2",
            "search-tree-100-opp2-skip",
            "search-tree-100-skip-tt",
            "search-tree-100-opp7",
            "search-tree-100-opp",
            "search-tree-100-opp+2",
            "search-tree-100-pay0",
            "search-tree-100-pay4",
            "search-tree-100-pay2-opp2",
            "search-tree-100-skip-skip",
            "search-tree-100-settle-leaf1",
            "search-tree-100-leaf1-leaf1",
            "search-tree-100-settle-settle",
            "search-tree-100-leaf2",
            "search-tree-100-hbot-settle",
            "search-tree-100-hbot-hbot",
            "search-tree-100-hbot-leaf1",
            "search-tree-100-hbots",
            "search-flat-100-hbot",
            "search-flat-hbot",
            "search-flat-100-leaf1",
            "search-flat-100-settle",
            "search-flat-100-skip",
            "search-flat-100-opp2",
            "search-flat-100-pay2",
        ] {
            let e = config(bad).unwrap().unwrap_err();
            assert!(e.contains(FORMS), "{bad}: {e}");
        }
    }
}
