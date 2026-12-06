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
//! `search-tree-<sims>-tt`, and `search-fast` (the fast-evaluation preset) of
//! `search-tree-25`, suffixes included. The flat strategy takes no suffix.
//!
//! Any name may end in a block of keys, `search-tree-25[skip_pass=true;lists=exact]`,
//! read through the one key table (`gx_search::seat::keys`): the run file's
//! `[seat.search]` keys and the seat's `preset` and `lists`, written over what
//! the name set; the name alone says the strategy, and a flat arm's walk. The
//! harness's `--defaults` keys go first in every search arm's block
//! ([`with_defaults`]).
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

use std::sync::atomic::{AtomicU64, Ordering};

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::class_of;
use gx_encode::facts::CardFacts;
use gx_policy::Ctx as PolCtx;
use gx_policy::{Hbot, Policies, Policy, WithFacts};
use gx_search::seat::keys::{self, Section, Settings, Value};
use gx_search::sim::flat;
use gx_search::sim::leaf::Weights;
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Leaf, Never, Root, SearchCtx, Settle};
use gx_search::tree;
use gx_search::tree::follow::{Follow, Live};
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step};
use gx_view::ce::part::Program;

use crate::pair::arm::{Arm, Bot, Pos};
use crate::pair::clair_arm::ClairPol;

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
     end in a block [key=value;...] of the run file's [seat.search] keys and the seat's preset \
     and lists";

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

/// The searcher an arm holds. The `hbot` tree is boxed: it carries five
/// copies of the walk policy, and the enum stays the size of the others.
enum Engine<'p> {
    Flat(flat::Searcher<'p>),
    Tree(tree::Searcher<'p>),
    TreeHbot(Box<tree::Searcher<'p, WithFacts<'p, Hbot>>>),
    /// A clairvoyant tree (`clair_arm`): research only, named `clair-`.
    Clair(Box<tree::Searcher<'p, ClairPol<'p>>>),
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
    let (rest, block) = match rest.split_once('[') {
        Some((r, b)) => match b.strip_suffix(']') {
            Some(b) => (r, Some(b)),
            None => return Some(Err(bad())),
        },
        None => (rest, None),
    };
    let (kind, n) = if let Some(n) = rest.strip_prefix("flat") {
        (Kind::Flat, n.to_owned())
    } else if let Some(n) = rest.strip_prefix("tree") {
        (Kind::Tree, n.to_owned())
    } else if let Some(n) = rest.strip_prefix("fast") {
        (Kind::Tree, format!("-25{n}"))
    } else {
        return Some(Err(bad()));
    };
    let arm = parse(kind, &n).ok_or_else(bad);
    Some(arm.and_then(|a| match block {
        Some(b) => keyed(a, b).map_err(|m| format!("{name:?}: {m}")),
        None => Ok(a),
    }))
}

/// The keys of `block` written over an arm's settings through the key table.
fn keyed(
    (kind, cfg, walk): (Kind, Config, Walk),
    block: &str,
) -> Result<(Kind, Config, Walk), String> {
    let hbot = |w| {
        if w == Walk::Hbot {
            keys::Walk::Hbot
        } else {
            keys::Walk::Heuristic
        }
    };
    let mut s = Settings {
        walk: hbot(walk),
        config: cfg,
        ..Settings::DEFAULT
    };
    for part in block.split(';').filter(|p| !p.is_empty()) {
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| format!("`{part}` is a key=value"))?;
        if k == "strategy" || (k == "walk" && kind == Kind::Flat) {
            return Err(format!("`{k}` is the arm's name's, not its block's"));
        }
        let section = match (keys::key(Section::Search, k), keys::key(Section::Seat, k)) {
            (Some(_), _) => Section::Search,
            (None, Some(_)) => Section::Seat,
            (None, None) => return Err(format!("`{k}` is not a search key")),
        };
        keys::set(&mut s, section, k, &Value::of_text(v))?;
    }
    let walk = if s.walk == keys::Walk::Hbot {
        Walk::Hbot
    } else {
        Walk::Heuristic
    };
    Ok((kind, s.config, walk))
}

/// `name` with the harness's `--defaults` keys first in its block, for a
/// `search-` arm; any other arm as it is.
pub fn with_defaults(name: &str, defaults: Option<&str>) -> String {
    match defaults.filter(|_| name.starts_with("search-")) {
        Some(d) => match name.split_once('[') {
            Some((head, own)) => format!("{head}[{d};{own}"),
            None => format!("{name}[{d}]"),
        },
        None => name.to_owned(),
    }
}

/// A count of digits only (`u32::from_str` also takes a `+`).
fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

/// The number `s` spells when it lies in `lo..=hi`.
fn within(s: &str, lo: u32, hi: u32) -> Option<u32> {
    digits(s).filter(|n| (lo..=hi).contains(n))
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
            cfg.payment_plans = u8::try_from(within(&t[3..], 1, 3)?).ok()?;
            4
        }
        "leaf1" => {
            cfg.leaf = Leaf::Played;
            5
        }
        "wseed" => {
            cfg.world_seeds = true;
            9
        }
        _ if t.starts_with('w') => {
            cfg.leaf = Leaf::Weighted(weights(&t[1..])?);
            5
        }
        "settle" | "nosettle" => {
            cfg.leaf_settle = if t == "settle" {
                Settle::Stack
            } else {
                Settle::None
            };
            6
        }
        _ if t.starts_with("turns") => {
            cfg.leaf_settle = Settle::Turns(u8::try_from(within(&t[5..], 1, 8)?).ok()?);
            6
        }
        "hbot" | "heuristic" => {
            *walk = if t == "hbot" {
                Walk::Hbot
            } else {
                Walk::Heuristic
            };
            7
        }
        _ if t.starts_with("held") => {
            cfg.worlds = within(&t[4..], 1, 64)?;
            8
        }
        _ if t.starts_with("resume") => {
            cfg.node_cache = u16::try_from(within(&t[6..], 1, 256)?).ok()?;
            10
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
    let mut walk = if kind == Kind::Tree {
        Walk::Hbot
    } else {
        Walk::Heuristic
    };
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
    // Resume replays nothing only under held worlds and world seeds.
    if cfg.node_cache > 0 && (cfg.worlds == 0 || !cfg.world_seeds) {
        return None;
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
                depth: depth::Tally::ZERO,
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
         transposition: {} probes, {} hits ({:.1}%); knobs per search: {:.2} skipped, \
         {:.2} plans merged, {:.2} plans short, {:.2} plans floating, {:.2} plans exact; \
         plans played by the seat: {} searches listed a plan, {} chose one, {} played to the \
         cast, {} dropped; live pool at the cast: {} exact, {} short, {} floating; resume per \
         search: {:.1} edges resumed, {:.2} snapshots, {:.2} restores",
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
            per(&RESUMED),
            per(&SNAPSHOTS),
            per(&RESTORES),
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
    RESUMED.fetch_add(o.resumed, Ordering::Relaxed);
    SNAPSHOTS.fetch_add(u64::from(o.snapshots), Ordering::Relaxed);
    RESTORES.fetch_add(u64::from(o.restores), Ordering::Relaxed);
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
        self.depth.add(&o);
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
        if let Engine::Clair(s) = &mut self.s {
            s.base_policy_mut().sit(seat);
        }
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
            Engine::Clair(s) => st.tree_answer(&mut **s, pos, dec, codes, cx),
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

mod depth;
#[cfg(test)]
mod tests;
