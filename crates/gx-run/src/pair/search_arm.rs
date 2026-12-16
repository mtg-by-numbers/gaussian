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
//! a sixth entry weighs a spell on the stack, `-w1.2.3.1.2.2`, LEAF-3; a
//! row is whole, so it weighs mana sources 0 and `-w1.2.3.1.2` is the played
//! leaf before the leaf-mana flip, unless a block writes `leaf_mana`, C38a),
//! and `-settle` (`leaf_settle: Settle::Stack`), as in
//! `search-tree-100-skip-opp2-pay3-leaf1-settle`. `search-tree-tt-<sims>` is an alias of
//! `search-tree-<sims>-tt`, and `search-fast` (the fast-evaluation preset) of
//! `search-tree-25`, suffixes included. The flat strategy takes no suffix.
//!
//! Any name may end in a block of keys, `search-tree-25[skip_pass=true;lists=exact]`,
//! read through the one key table (`gx_search::seat::keys`): the run file's
//! `[seat.search]` keys, the seat's `preset` and `lists`, and the `[seat.eval]`
//! keys (`leaf=mix;net=PATH;signals=...;weights=...`), written over what the
//! name set and checked together (`keys::check`); the name alone says the
//! strategy, and a flat arm's walk. A block that writes a `[seat.eval]` key
//! labels the arm by its other parts as written and then the evaluator's
//! label parts (`leaf=mix;eval=<hash>;net=<digest>`, [`Named::label`]), so a
//! result names a net by its digest, never its path; any other name is its
//! own label. The harness's `--defaults` keys go first in every search arm's
//! block ([`with_defaults`]).
//!
//! After `-hbot`, S2's three: `-held<K>` (`worlds` K in 1..=64: each of K
//! deals held and copied), `-wseed` (`world_seeds`: the walk's seed is the
//! world's) and `-resume<N>` (`node_cache` N in 1..=256: snapshots a held
//! world resumes from; refused without `-held` and `-wseed`), as in
//! `search-tree-100-held8-wseed-resume256`.
//!
//! The last tree suffix, `-hbot` (SRCH-WALK1), is not a [`Config`] field: the
//! tree walks with `hbot` (its card facts attached, [`WithFacts`]) instead of
//! `heuristic`, and the arm's own base answers come from `hbot` too. See
//! [`Walk`]. Since SRCH-FLIP2 (docs/hld/00-decisions.md, D26) a tree arm
//! settles its leaves and walks with `hbot` unless told otherwise: `-nosettle`
//! (`leaf_settle: Settle::None`) and `-heuristic` (the `heuristic` walk) name
//! the earlier arms, and `-settle` and `-hbot` stay accepted as the defaults.
//! In `-settle`'s place, `-turns<N>` (N in 1..=8) is the turn horizon
//! (`leaf_settle: Settle::Turns(N)`, evalmix C07): a leaf is scored once N
//! turn boundaries are crossed, under `Config::settle_cap`, as in
//! `search-tree-25-turns1`.
//!
//! Every tree search adds to process-wide counters that [`report`] prints at
//! the end of a run (the cost row: searches, nodes, decisions walked and
//! replayed; per arm, the leaves' depth and turn reach of `depth`). No clock is read.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::class_of;
use gx_encode::facts::CardFacts;
use gx_policy::Ctx as PolCtx;
use gx_policy::{Hbot, Heuristic, Policies, Policy, WithFacts};
use gx_search::sim::flat;
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Root, SearchCtx};
use gx_search::tree;
use gx_search::tree::follow::{Follow, Live};
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step};
use gx_view::ce::part::Program;

use crate::pair::arm::{Arm, Bot, Pos};
use crate::pair::clair_arm::ClairPol;
use crate::pair::game::St;
use crate::pair::live as lv;

/// The walk depth of a `search-flat-<sims>` or `search-tree-<sims>` arm.
const WALK_CAP: u32 = 48;

/// Positions a `-tt` arm's table holds, reserved once before its first search.
pub(crate) const TT_ENTRIES: u32 = 4096;

/// The accepted forms, for an error text.
pub const FORMS: &str = "search-flat, search-flat-<sims>, search-tree, search-tree-<sims>, \
     and on the tree after the simulations the suffixes -tt, -skip, -opp<N> (0..=6), -pay<N> \
     (1..=3), -leaf1 or -w<life>.<hand>.<permanents>.<stats>.<commander> (a leaf weight row, each \
     0..=99), -settle, -nosettle or -turns<N> (1..=8), -hbot or -heuristic, -held<K> (1..=64), -wseed, \
     -resume<N> (1..=256, with -held and -wseed), in that order, each once; search-tree-tt[-<sims>] is an alias of \
     search-tree[-<sims>]-tt, search-fast[-<suffixes>] of search-tree-25[-<suffixes>]; any form may \
     end in a block [key=value;...] of the run file's [seat.search] keys, the seat's preset \
     and lists, and the [seat.eval] keys";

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
    /// The registry's `heuristic` (`-heuristic`; the flat strategy's only walk).
    Heuristic,
    /// `hbot`, with the run's card facts attached (`-hbot`, the tree's default
    /// since SRCH-FLIP2).
    Hbot,
}

// Per-worker reusable snapshot, held-world, world, and seat-root slabs shared
// across seats within a game and across games on the same worker thread.
thread_local! {
    static POOL: RefCell<tree::ReusePool> = RefCell::new(tree::ReusePool::default());
}

/// The searcher an arm holds, boxed: each carries five or more walk policies.
enum Engine<'p> {
    Flat(Box<flat::Searcher<'p>>),
    Tree(Box<tree::Searcher<'p>>),
    TreeHbot(Box<tree::Searcher<'p, WithFacts<'p, Hbot>>>),
    /// A clairvoyant tree (`clair_arm`): research only, named `clair-`.
    Clair(Box<tree::Searcher<'p, ClairPol<'p>>>),
    /// Consumed during `Drop` after returning buffers to [`POOL`].
    Gone,
}

impl SearchArm<'_> {
    pub(super) fn reclaim(&mut self) {
        let eng = core::mem::replace(&mut self.s, Engine::Gone);
        let _ = POOL.try_with(|p| {
            let mut pool = p.borrow_mut();
            match eng {
                Engine::Tree(s) => s.reclaim_into(&mut pool),
                Engine::TreeHbot(s) => s.reclaim_into(&mut pool),
                Engine::Clair(s) => s.reclaim_into(&mut pool),
                Engine::Flat(_) | Engine::Gone => {}
            }
        });
    }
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
    depth: depth::Tally, // this seat's leaves, added to the run's on drop
    qgap: qgap::Tally,   // this seat's root Q-gaps (`--report qgap`), likewise
    reuse: reuse::Probe, // `--report reuse` (report only)
    /// The search the last answer ran, until taken ([`Arm::take_root`]).
    root: Option<tree::Outcome>,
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
/// S2's resume: tree edges descended from a snapshot, snapshots saved, and
/// simulations restored below the root.
static RESUMED: AtomicU64 = AtomicU64::new(0);
static SNAPSHOTS: AtomicU64 = AtomicU64::new(0);
static RESTORES: AtomicU64 = AtomicU64::new(0);
/// Points with no slot, slots replaced, simulations that started at the root
/// in a held world, and searches unarmed with `worlds > 0`.
static NO_SLOT: AtomicU64 = AtomicU64::new(0);
static REPLACED: AtomicU64 = AtomicU64::new(0);
static ROOT_STARTS: AtomicU64 = AtomicU64::new(0);
static UNARMED: AtomicU64 = AtomicU64::new(0);
/// The summed depth of every search's deepest node.
static DEPTHS: AtomicU64 = AtomicU64::new(0);
/// The knob counters of every tree search: passes skipped (`skip_pass`), and
/// the payment-plan edges merged, short and floating (`payment_plans`).
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static QUIET: AtomicU64 = AtomicU64::new(0);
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

/// Declarations the tree chose a variant for: base, none, all, attack focus.
static DECLARED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

mod names;
#[cfg(test)]
pub use names::config;
pub use names::{Named, named, spec, with_defaults};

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
    Some(named(name)?.map(|n| {
        let Named {
            kind,
            cfg,
            walk,
            eval,
            label,
        } = n;
        let base = match walk {
            Walk::Heuristic => "heuristic",
            Walk::Hbot => "hbot",
        };
        let base = Bot::of(policies, base).expect("the registry has the walk's policy");
        let resolved_eval = eval
            .resolve()
            .with_facts(std::sync::Arc::new(facts.clone()));
        let s = match (kind, walk) {
            (Kind::Flat, _) => Engine::Flat(
                flat::Searcher::new(program)
                    .with_eval(resolved_eval)
                    .with_repeat_guard()
                    .into(),
            ),
            (Kind::Tree, Walk::Heuristic) => {
                let mut s = POOL
                    .with(|p| {
                        tree::Searcher::with_policy_pooled(
                            program,
                            Heuristic::new(),
                            &mut p.borrow_mut(),
                        )
                    })
                    .with_eval(resolved_eval)
                    .with_repeat_guard();
                if cfg.tt {
                    // The table's only allocation, before the first run.
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::Tree(Box::new(s))
            }
            (Kind::Tree, Walk::Hbot) => {
                let pol = WithFacts::new(Hbot::new(), facts);
                let mut s = POOL
                    .with(|p| tree::Searcher::with_policy_pooled(program, pol, &mut p.borrow_mut()))
                    .with_eval(resolved_eval)
                    .with_repeat_guard();
                if cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::TreeHbot(Box::new(s))
            }
        };
        Box::new(SearchArm {
            name: label,
            s,
            st: Seat {
                cfg,
                prev: None,
                decl: None,
                follow: Follow::NONE,
                base,
                depth: depth::Tally::ZERO,
                qgap: qgap::Tally::ZERO,
                reuse: reuse::Probe::NEW,
                root: None,
            },
        }) as Box<dyn Arm + 'p>
    }))
}

/// A clairvoyant tree arm called `name` over `s` (`clair_arm::of`): the
/// search arm's seat, answering as a `search-tree` arm does.
pub(crate) fn clair<'p>(
    name: &str,
    cfg: Config,
    base: Bot,
    s: tree::Searcher<'p, ClairPol<'p>>,
) -> Box<dyn Arm + 'p> {
    Box::new(SearchArm {
        name: name.to_owned(),
        s: Engine::Clair(Box::new(s)),
        st: Seat {
            cfg,
            prev: None,
            decl: None,
            follow: Follow::NONE,
            base,
            depth: depth::Tally::ZERO,
            qgap: qgap::Tally::ZERO,
            reuse: reuse::Probe::NEW,
            root: None,
        },
    })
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
         transposition: {} probes, {} hits ({:.1}%); knobs per search: {:.2} skipped, {:.2} quiet, \
         {:.2} plans merged, {:.2} plans short, {:.2} plans floating, {:.2} plans exact; \
         plans played by the seat: {} searches listed a plan, {} chose one, {} played to the \
         cast, {} dropped; live pool at the cast: {} exact, {} short, {} floating; resume per \
         search: {:.1} edges resumed, {:.2} snapshots, {:.2} restores, {:.2} points with no slot, \
         {:.2} slots replaced, {:.2} root starts, {:.1}% edges resumed{}",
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
            per(&QUIET),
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
            per(&RESUMED),
            per(&SNAPSHOTS),
            per(&RESTORES),
            per(&NO_SLOT),
            per(&REPLACED),
            per(&ROOT_STARTS),
            edge_rate(),
            match UNARMED.load(Ordering::Relaxed) {
                0 => String::new(),
                u => format!(", {u} searches unarmed with worlds > 0"),
            },
        ) + &leaves()
            + &changed()
            + &declared(),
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
    ) + &depth::row()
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

/// Counts a declaration the tree chose variant `v` for.
fn count_declared(v: Option<Variant>) {
    let slot = match v {
        Some(Variant::Base) => 0,
        Some(Variant::None) => 1,
        Some(Variant::All) => 2,
        Some(v) if v.focus().is_some() => 3,
        _ => return,
    };
    DECLARED[slot].fetch_add(1, Ordering::Relaxed);
}

/// The declarations the tree decided, by variant (counts only).
fn declared() -> String {
    let n = |i: usize| DECLARED[i].load(Ordering::Relaxed);
    format!(
        "; declarations chosen: {} base, {} none, {} all, {} at",
        n(0),
        n(1),
        n(2),
        n(3)
    )
}

/// The share of probes that hit, in percent; `0.0` when nothing probed.
fn hit_rate() -> f64 {
    let probes = TT_PROBES.load(Ordering::Relaxed);
    if probes == 0 {
        return 0.0;
    }
    100.0 * TT_HITS.load(Ordering::Relaxed) as f64 / probes as f64
}

/// The share of tree edges descended from a snapshot, in percent: `resumed /
/// (resumed + replayed)`; `0.0` when both are 0.
fn edge_rate() -> f64 {
    let (r, p) = (
        RESUMED.load(Ordering::Relaxed),
        REPLAYED.load(Ordering::Relaxed),
    );
    if r + p == 0 {
        return 0.0;
    }
    100.0 * r as f64 / (r + p) as f64
}

fn count(o: &tree::Outcome, worlds: u32) {
    SEARCHES.fetch_add(1, Ordering::Relaxed);
    NODES.fetch_add(u64::from(o.nodes), Ordering::Relaxed);
    WALKED.fetch_add(o.decisions, Ordering::Relaxed);
    REPLAYED.fetch_add(o.replayed, Ordering::Relaxed);
    DIVERGED.fetch_add(u64::from(o.diverged), Ordering::Relaxed);
    TT_PROBES.fetch_add(u64::from(o.tt_probes), Ordering::Relaxed);
    TT_HITS.fetch_add(u64::from(o.tt_hits), Ordering::Relaxed);
    DEPTHS.fetch_add(u64::from(o.max_depth), Ordering::Relaxed);
    SKIPPED.fetch_add(u64::from(o.skipped), Ordering::Relaxed);
    QUIET.fetch_add(u64::from(o.quiet), Ordering::Relaxed);
    PLAN_MERGED.fetch_add(u64::from(o.plan_merged), Ordering::Relaxed);
    PLAN_SHORT.fetch_add(u64::from(o.plan_short), Ordering::Relaxed);
    PLAN_FLOAT.fetch_add(u64::from(o.plan_float), Ordering::Relaxed);
    PLAN_EXACT.fetch_add(u64::from(o.plan_exact), Ordering::Relaxed);
    ROOT_PLANS.fetch_add(u64::from(o.root_plans > 0), Ordering::Relaxed);
    CHOSE_PLAN.fetch_add(u64::from(o.plan.is_some()), Ordering::Relaxed);
    SCORED.fetch_add(u64::from(o.scored), Ordering::Relaxed);
    LEAF_STACK.fetch_add(u64::from(o.leaf_stack), Ordering::Relaxed);
    SETTLED.fetch_add(o.settled, Ordering::Relaxed);
    RESUMED.fetch_add(o.resumed, Ordering::Relaxed);
    SNAPSHOTS.fetch_add(u64::from(o.snapshots), Ordering::Relaxed);
    RESTORES.fetch_add(u64::from(o.restores), Ordering::Relaxed);
    NO_SLOT.fetch_add(u64::from(o.resume_full), Ordering::Relaxed);
    REPLACED.fetch_add(u64::from(o.slots_replaced), Ordering::Relaxed);
    ROOT_STARTS.fetch_add(u64::from(o.root_starts), Ordering::Relaxed);
    UNARMED.fetch_add(u64::from(o.resume_unarmed && worlds > 0), Ordering::Relaxed);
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

/// Runs `s.run` with this worker thread's shared snapshot/held-world pool
/// swapped in, returning the slabs to [`POOL`] even if `run` unwinds.
fn run_pooled<P: Policy + Clone>(
    s: &mut tree::Searcher<'_, P>,
    root: &Root<'_>,
    scx: &SearchCtx,
    cfg: &Config,
) -> tree::Outcome {
    struct Guard<'a, 'p, P: Policy + Clone>(&'a mut tree::Searcher<'p, P>);
    impl<P: Policy + Clone> Drop for Guard<'_, '_, P> {
        fn drop(&mut self) {
            let _ = POOL.try_with(|p| self.0.swap_pool(&mut p.borrow_mut()));
        }
    }
    POOL.with(|p| s.swap_pool(&mut p.borrow_mut()));
    let guard = Guard(s);
    guard.0.run(root, scx, cfg, &mut lv::sims(cfg.sims))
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
        self.reuse_before(s.tree(), &*pos.g, dec);
        let scx = SearchCtx { seed: cx.seed };
        let live = (&mut *pos.g, &mut *pos.d, &mut *pos.x);
        let sole = s.answer_sole(live, dec, codes, &scx, &self.cfg);
        let o = sole.unwrap_or_else(|| {
            let root =
                Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes).after(self.prev.as_ref());
            run_pooled(s, &root, &scx, &self.cfg)
        });
        count(&o, self.cfg.worlds);
        self.depth.add(&o);
        self.qgap.add(&o);
        self.reuse_after(&*pos.g, o.searched);
        self.root = Some(o);
        if o.choice != o.base {
            let class =
                |i: u16| usize::from(codes.get(usize::from(i)).map_or(0, |&c| class_of(c)) >> 4);
            CHANGED[class(o.base)][class(o.choice)].fetch_add(1, Ordering::Relaxed);
        }
        if decl && o.searched {
            self.decl = o.variant;
            count_declared(o.variant);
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
        match &mut self.s {
            Engine::Tree(s) => s.reset_game(),
            Engine::TreeHbot(s) => s.reset_game(),
            Engine::Clair(s) => {
                s.reset_game();
                s.base_policy_mut().sit(seat);
            }
            Engine::Flat(s) => s.reset_game(),
            Engine::Gone => {}
        }
        self.st.base.reset(seed, seat);
        self.st.prev = None;
        self.st.decl = None;
        self.st.follow = Follow::NONE;
        self.st.reuse.reset(seat);
        self.st.root = None;
    }

    fn saw(&mut self, g: &St, dec: &Decision, codes: &[u32], i: u16) {
        let tree = match &self.s {
            Engine::Tree(s) => s.tree(),
            Engine::TreeHbot(s) => s.tree(),
            _ => return,
        };
        self.st.see(tree, g, dec, codes, i);
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let st = &mut self.st;
        st.root = None;
        let choice = match &mut self.s {
            Engine::Tree(s) => st.tree_answer(&mut **s, pos, dec, codes, cx),
            Engine::TreeHbot(s) => st.tree_answer(&mut **s, pos, dec, codes, cx),
            Engine::Clair(s) => st.tree_answer(&mut **s, pos, dec, codes, cx),
            Engine::Flat(s) => {
                let prev: Option<(DecisionKind, u8, u16)> =
                    st.prev.map(|p| (p.kind, p.answerer, p.frame));
                if searched(dec, prev) {
                    let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes);
                    s.run(
                        &root,
                        &SearchCtx { seed: cx.seed },
                        &st.cfg,
                        &mut lv::sims(st.cfg.sims),
                    )
                    .choice
                } else {
                    st.base.answer(pos, dec, codes, cx)
                }
            }
            Engine::Gone => unreachable!(),
        };
        st.prev = Some(*dec);
        choice
    }

    fn take_root(&mut self) -> Option<tree::Outcome> {
        self.st.root.take()
    }
}

mod depth;
pub mod qgap;
pub mod reuse;
#[cfg(test)]
mod reuse_tests;
#[cfg(test)]
mod tests;
