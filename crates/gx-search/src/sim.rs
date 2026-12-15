//! `gx-search::sim`: the search loop — a world per simulation from a
//! determinised redeal, a walk the base policy answers until the next
//! searched point, one leaf score per seat, and no rollouts.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map). The
//! honest arm's contract is [12-state-blob.md](../../../docs/hld/12-state-blob.md)
//! ("Redact") for the world, [04-control-stack.md](../../../docs/hld/04-control-stack.md)
//! ("Flow") for the posed decision and its list.
//!
//! The 12-04 audit's findings F1, F2 and F6 retired `playout`: it reads the
//! true store, plays to a fixed horizon and is a bench, so nothing here calls,
//! imports or edits it. This loop is the one SR2B's tree and every later
//! search use:
//!
//! 1. [`world::World`] is a fork of the seat root, the one read of the true
//!    store a search makes ([`seat::root`](crate::seat::root), built once per
//!    search), redealt by what the searching seat may know
//!    ([`determinise::Redeal::world`]), with the root's posed decision kept
//!    and its legal list checked against the root's.
//! 2. [`walk::walk`] answers every decision with the base policy (D-SR4:
//!    [`Heuristic`]) until a searched point, the game's end, `Halt`, or the
//!    decision cap. Mana windows belong to the base policy (D1 (b)). A
//!    decision with one legal action is answered through the policy's
//!    [`Policy::forced`](gx_policy::Policy::forced) hook when it takes it.
//! 3. [`leaf::value`] scores the position once, per absolute seat.
//! 4. [`flat::Searcher`] is the loop's first user: the flat strategy, whose
//!    candidates are the base answer and the list's first codes.
//!
//! Every allocation is in a constructor (`World::new`, `Redeal::new`,
//! `Searcher::new`); a walk or a run allocates nothing, reads no clock and
//! keeps no static state. An [`Outcome`](flat::Outcome) is a pure function of
//! `(root store, root derived, root decision, SearchCtx::seed, Config)`.

pub mod flat;
pub mod leaf;
pub mod walk;
pub mod world;

use gx_core::control::{Decision, DecisionKind};
use gx_state::play::store as lay;
use gx_view::ce::part::Program;

use crate::determinise::{Dv, St};
use crate::seat::root::Truth;

pub use leaf::Leaf;

/// Seats of this layout: the loop is over the four-seat store only.
pub const SEATS: usize = lay::N;
/// Candidate actions one root is scored on. A [`Config`] asks for at most
/// this many; the base answer is always the first (D-SEARCH2's budget).
pub const MAX_CANDIDATES: usize = 6;
/// Capacity of one decision's legal list, as the bench poses it (04).
pub const CODES: usize = 1024;

/// The position a search plays from: the root's store, `derived` and program,
/// the posed decision and its legal list.
///
/// The root is read only, and only by the fence: its store and `derived` are
/// a `seat::root::Truth`, which the seat root alone reads
/// ([`SeatRoot`](crate::seat::root::SeatRoot)), and every world is dealt from
/// that seat root, never from the true store. The live game
/// never sees a search event; the searching seat is [`Decision::answerer`]
/// (CR 724.5). Taken by shared reference so that cannot be forgotten.
pub struct Root<'a> {
    pub(crate) truth: Truth<'a>,
    pub(crate) program: &'a dyn Program,
    pub(crate) dec: Decision,
    pub(crate) codes: &'a [u32],
    /// The decision answered just before this one, as `(kind, answerer,
    /// frame)`: what tells the first decision of a declaration from a later
    /// one (`walk::searched`). `None` reads as a first decision.
    pub(crate) prev: Option<(DecisionKind, u8, u16)>,
}

impl<'a> Root<'a> {
    /// A root over a live position: the store, its `derived`, the program the
    /// game plays, the posed decision and its legal list (its `dec.count`
    /// codes, in the engine's canonical order).
    pub fn new(
        g: &'a St,
        d: &'a Dv,
        program: &'a dyn Program,
        dec: Decision,
        codes: &'a [u32],
    ) -> Self {
        Self {
            truth: Truth::new(g, d),
            program,
            dec,
            codes,
            prev: None,
        }
    }

    /// The same root, with the decision answered just before it: a driver
    /// that searches inside a declaration passes it, so a declaration's later
    /// decisions are not searched again (the tree plays them with
    /// [`tree::macros::macro_step`](crate::tree::macros::macro_step)).
    /// The flat strategy ignores it.
    pub fn after(mut self, prev: Option<&Decision>) -> Self {
        self.prev = prev.map(|p| (p.kind, p.answerer, p.frame));
        self
    }

    /// The posed decision; the searching seat is its answerer.
    pub fn dec(&self) -> Decision {
        self.dec
    }

    /// The searching seat: the decision's answerer (CR 724.5).
    pub fn answerer(&self) -> u8 {
        self.dec.answerer
    }

    /// The legal list, in canonical order.
    pub fn codes(&self) -> &'a [u32] {
        self.codes
    }
}

/// What the driver tells a search about the decision it searches: the
/// decision seed, for example `seed::decision_seed(game, seat, ordinal)`
/// (`docs/seeding.md`). Every stream a search draws is a child of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchCtx {
    /// The decision seed.
    pub seed: u64,
}

/// Where a leaf's stack has to be before it is scored (audit F9): where the
/// walk stopped (today), an empty stack, or a new turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Settle {
    /// Score the leaf where the walk stopped, whatever is on the stack (the
    /// behaviour before SRCH-FLIP2; `-nosettle` on a pair arm).
    #[default]
    None,
    /// Answer the base policy until a decision is posed with an empty stack
    /// (CR 117.3c: a cast's caster gets priority again, so a walk stops with
    /// the spell unresolved), the game ends or the cap is spent. The default
    /// of [`Config::DEFAULT`] since SRCH-FLIP2.
    Stack,
    /// Answer the same way until the turn number changes.
    Turn,
    /// Answer the same way until this many turn boundaries are crossed (the
    /// turn horizon, article 26), under its own cap of [`Config::settle_cap`]
    /// decisions a boundary instead of what the walk cap has left. `0`
    /// settles at once; the run file takes 1 to 8 (`leaf_settle = "turns:N"`).
    Turns(u8),
}

/// Which opponents receive tree nodes when `Config::opponent_nodes` is `true`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpponentFocus {
    /// Every opponent receives tree nodes (default, 4-player max-n).
    All,
    /// Only the single leading live opponent (highest root value share)
    /// receives tree nodes; the remaining opponents are stepped by the base
    /// policy (two-player decomposition / TP-MCTS).
    Leader,
}

/// How a target decision's other candidates are ordered after the base answer
/// (`tree::rank`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CandOrder {
    /// By edge key: the lowest card numbers (default).
    #[default]
    Key,
    /// The base answer's side first, the weakest opposing seat, then by size.
    Rank,
    /// [`CandOrder::Rank`], and the other side left out when the lead's side
    /// has two candidates or more.
    Side,
    /// With `prior=net` and a list wider than the limit: the network's policy
    /// score, highest first, ties by key (`tree::rank`). Without a net prior,
    /// or at a decision that fits in the limit: the key order.
    Net,
}

/// One search's settings: no other knobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Simulations to run, dealt over the candidates.
    pub sims: u32,
    /// Worlds per search: each is dealt once and copied after. `0` means one
    /// world per simulation (D3's default). The tree plays world `j % worlds`
    /// ([`world_index`]); the flat strategy rotates them, so no `(candidate,
    /// world)` pair ever repeats ([`flat::world_for`]).
    pub worlds: u32,
    /// Decisions one simulation's walk may answer before it is `Capped`.
    pub walk_cap: u32,
    /// Candidates to score, clamped to [`MAX_CANDIDATES`].
    pub candidates: u8,
    /// The tree's PUCT exploration constant in Q16 (`tree::node::C_PUCT`,
    /// 1.25, by default). The flat strategy has no exploration term and
    /// ignores it.
    pub cpuct: u32,
    /// The tree stops when the most-visited root edge leads the runner-up by
    /// more than the simulations left; exact: the choice is the one the full
    /// budget would make. The flat strategy ignores it.
    pub stop_early: bool,
    /// A world that reaches a point whose `(seat, kind)` differs from an
    /// edge's child adds a sibling child under that edge, so its value reaches
    /// the edge's Q instead of counting a visit the edge never sees. `false`
    /// is the single-child rule. The flat strategy ignores it.
    pub diverge_siblings: bool,
    /// Link a new child to the node the transposition table already holds for
    /// the same seat-masked position, so two orders reaching one position
    /// share its statistics (`tree::tt`, experiment X1). Off by default, and
    /// off too when no table was reserved (`Searcher::tt_reserve`).
    pub tt: bool,
    /// Where a leaf's stack has to be before the leaf is scored: the walk's
    /// searched point ([`Settle::None`]), an empty stack ([`Settle::Stack`],
    /// the default since SRCH-FLIP2), a new turn, or `N` turn boundaries on.
    pub leaf_settle: Settle,
    /// Decisions a [`Settle::Turns`] settle may answer per boundary it is to
    /// cross ([`Config::settle_budget`]); every other mode ignores it.
    pub settle_cap: u32,
    /// Progressive widening in candidate order (gorge's `PriorTopK`, without
    /// a learned prior): a node starts with its first `prior_top_k`
    /// candidates and admits each later one once its visits reach
    /// `widen_visits << (i - prior_top_k)`, never a hard cut. `0` is off
    /// (every candidate, today). The flat strategy ignores it.
    pub prior_top_k: u8,
    /// A net-prior share of 65,536 under which a priority point is quiet:
    /// when the largest non-pass prior of a node whose list holds a pass and
    /// another move is below it, the node offers the pass alone, and admits
    /// the others in prior order as its visits reach `widen_visits`, as
    /// `prior_top_k = 1` does, never a hard cut. `0` is off (today). It
    /// needs `prior = "net"` and a seeded prior on every candidate; any
    /// other node is untouched. With `prior_top_k` set, the narrower of the
    /// two widths applies.
    pub prior_quiet: u32,
    /// Visits the `(prior_top_k + 1)`-th candidate waits for; each later one
    /// waits twice as long ([`width`]).
    pub widen_visits: u32,
    /// Fold a public-zone object's public state into its edge key
    /// (`tree::key`), so two same-card permanents of which the actor sees a
    /// different counter, damage, tapped status or attachment are different
    /// edges. On by default: it is a correctness fix, and `false` is main's
    /// keys (two such permanents are one edge).
    pub edge_state: bool,
    /// Payment plans per cast the tree searches as their own edges
    /// (`tree::pay`, owner 12-04): `1` is the engine's plan only (today's
    /// tree), `2` and `3` add one or two alternative plans to the cast a
    /// node's base answer makes. Clamped to `1..=3`. The flat strategy
    /// ignores it.
    pub payment_plans: u8,
    /// Whether an opponent's searched points are nodes of the tree (max-n,
    /// D-SEARCH2 (c)). `false` lets the base policy answer the opponents'
    /// points, as gorge does with `OpponentNodes` off, so every expansion is
    /// the searching seat's. The flat strategy ignores it.
    pub opponent_nodes: bool,
    /// Which opponents receive tree nodes when `opponent_nodes` is `true`:
    /// [`OpponentFocus::All`] (default) or [`OpponentFocus::Leader`].
    pub opponent_focus: OpponentFocus,
    /// The order of a target decision's candidates after the base answer
    /// ([`CandOrder`]); `prior_top_k` widens in this order.
    pub cand_order: CandOrder,
    /// Whether a root with more moves than `candidates` keeps one drawn at
    /// random from those the cut leaves out in its last slot
    /// (`tree::random`; self-play).
    pub cand_random: bool,
    /// Whether opponent nodes maximise their own share (`true`, default max-n)
    /// or minimise the searching seat's share (`false`, paranoid TP-MCTS).
    pub max_n: bool,
    /// Candidates an opponent's node keeps, clamped to `1..=candidates`: `1`
    /// is the base answer only, a point the walk plays without a node (so the
    /// tree's shape is that of `opponent_nodes: false`). Gaussian-only. The
    /// flat strategy ignores it.
    pub opponent_limit: u8,
    /// A priority point outside a main phase with an empty stack where the
    /// base policy passes is not searched: the walk plays the pass, as gorge's
    /// `SkipPass` does ([`walk::skippable`]). The root is never skipped. Off
    /// by default.
    pub skip_pass: bool,
    /// An attack declaration also searches the base policy's attackers at
    /// each live opponent in turn ([`tree::macros::Variant::At1`] to
    /// `At3`), so the tree can choose who is attacked, not only whether.
    /// Off by default; off is today's three variants. The flat strategy
    /// ignores it.
    pub attack_focus: bool,
    /// A priority point where the base policy plays a land (CR 305.1, a
    /// special action that keeps priority, CR 116.2a) is not searched: the
    /// land is played, at the root and below it ([`walk::land_first`]). The
    /// tree's mean backup otherwise scores a land by the seat's next decision
    /// with the land's mana, whose spending the leaf counts as lost material
    /// (landmiss, gx-b41e). Off by default. The flat strategy ignores it.
    pub land_first: bool,
    /// A candidate after the base answer that activates an ability whose
    /// whole effect already stands on its source (or waits on the stack) is
    /// dropped, at the root and at a tree point ([`tree::in_force`]): the
    /// repeat pays mana and changes nothing. The base answer is never
    /// dropped. Off by default; off is bit-identical. The flat strategy
    /// ignores it.
    pub drop_in_force: bool,
    /// The leaf formula: [`Leaf::Played`] (the default since SRCH-FLIP1), which
    /// counts a permanent at `HAND_W + 1` so a played card never lowers its
    /// seat's score, and a mana source at `MANA_W` (since the leaf-mana flip,
    /// C38a), or [`Leaf::Plain`] (the earlier formula). Both strategies
    /// honour it.
    pub leaf: Leaf,
    /// The walk policies' seed is the simulation's world's, not the
    /// simulation's: simulation `j` draws from `stream(seed, SIMULATION,
    /// world_index(j, worlds))` ([`seed_index`]), so two simulations that play
    /// one path in one held world reach the same state (S2 layer (a)). No
    /// effect at `worlds = 0`, where the world index is `j`. Off by default.
    /// The flat strategy ignores it.
    pub world_seeds: bool,
    /// Snapshot slots of a search (`tree::select::resume`, S2 layer (c)): a
    /// simulation in a held world resumes from the state an earlier one saved
    /// at the deepest point of its path that world has reached, instead of
    /// replaying the path from the root. Clamped to `min(node_cache,
    /// tree::MAX_SNAPS)`, shared over the held worlds (`node_cache / worlds`
    /// a world, rounded up); a world at its share replaces its least-visited
    /// childless snapshot when the new point's edge has more visits. Never
    /// changes the tree or the choice against the same search without it
    /// (with a `Stop` that counts simulations, as [`Never`] does); armed only
    /// with `world_seeds` and `worlds` in `1..=64` (else
    /// `Outcome::resume_unarmed`). `256` is the default (inert at
    /// `worlds == 0` or `!world_seeds`); `0` is off. The flat
    /// strategy ignores it.
    pub node_cache: u16,
    /// Root visit-sampling temperature in Q16 (`0` = greedy argmax, default).
    /// When positive, bypasses `stop_early` and samples the chosen root edge
    /// proportionally to `visits^(ONE / temp)` deterministically from `cx.seed`.
    pub temp: u32,
    /// Root prior Dirichlet(1) exploration noise mixing fraction in Q16 (`0` =
    /// off, default). When positive, mixes deterministic normalized Exp(1) noise
    /// into the root edge priors before the first simulation.
    pub noise: u32,
    /// The Dirichlet concentration of [`Config::noise`] in Q16 (`ONE`, so 1.0,
    /// by default): below 1.0 the noise falls on few candidates, above it is
    /// spread evenly. No effect while `noise` is 0.
    pub noise_alpha: u32,
    /// First-play reduction in Q16 of the pot (`0` = off, default): the tree
    /// reads an edge with no scored child at its node's mean less this, at
    /// least 0. `Outcome::root_q` never includes it. The flat strategy
    /// ignores it.
    pub fpu: u32,
    /// Pool of per-decision simulation budgets (`sims_pool_len` active entries).
    /// When `sims_pool_len > 0`, each decision deterministically selects one
    /// entry from `sims_pool[..sims_pool_len]` using `cx.seed` instead of
    /// `sims`.
    pub sims_pool: [u32; 8],
    /// Number of active entries in `sims_pool` (`0` = fixed `sims`, default).
    pub sims_pool_len: u8,
    /// Non-muting winning-line urgency bonus in Q16 of the pot (`0` = off,
    /// default). Adds an urgency bonus on terminal wins and opponent
    /// eliminations inversely weighted by turns elapsed from the root, without
    /// compressing normal mid-game leaf probabilities.
    pub urgency: u32,
    /// Adaptive confidence-gated fast simulation budget (`0` = off, default).
    /// When positive, a net prior is present, the stack is empty, and the
    /// root prior's top-1 share meets `adapt_top1` (default `0.85`), the
    /// search uses `min(adapt_fast_sims, sim_budget)` instead of full `sims`.
    pub adapt_fast_sims: u32,
    /// Top-1 root prior probability threshold in Q16 for `adapt_fast_sims`
    /// (`0` = default `0.85`, i.e. `55_706`).
    pub adapt_top1: u32,
}

impl Config {
    /// The defaults: 100 simulations, a fresh world each, a 256-decision
    /// walk, six candidates, an exploration constant of 1.25, the exact gap
    /// stop and diverged siblings on, no transposition table, a leaf scored
    /// once its stack is empty, no widening (every candidate offered at
    /// once), the public-state digest in the edge keys, and mana payment left
    /// to the base policy (one plan), opponents' points as nodes capped at six
    /// candidates, no skipped passes, lands searched, the played leaf (docs/hld/00-decisions.md, D25),
    /// per-simulation seeds, up to 256 snapshot slots (inert at
    /// `worlds == 0`), and 160 settle decisions a turn
    /// boundary (read only by the turn horizon).
    pub const DEFAULT: Config = Config {
        sims: 100,
        worlds: 0,
        walk_cap: 256,
        candidates: MAX_CANDIDATES as u8,
        cpuct: crate::tree::node::C_PUCT as u32,
        stop_early: true,
        diverge_siblings: true,
        tt: false,
        leaf_settle: Settle::Stack,
        settle_cap: 160,
        prior_top_k: 0,
        prior_quiet: 0,
        widen_visits: 8,
        edge_state: true,
        payment_plans: 1,
        opponent_nodes: true,
        opponent_focus: OpponentFocus::All,
        cand_order: CandOrder::Key,
        cand_random: false,
        max_n: true,
        opponent_limit: MAX_CANDIDATES as u8,
        skip_pass: false,
        attack_focus: false,
        land_first: false,
        drop_in_force: false,
        leaf: Leaf::Played,
        world_seeds: false,
        node_cache: 256,
        temp: 0,
        noise: 0,
        noise_alpha: 1 << 16,
        fpu: 0,
        sims_pool: [0; 8],
        sims_pool_len: 0,
        urgency: 0,
        adapt_fast_sims: 0,
        adapt_top1: 0,
    };
}

impl Config {
    /// The snapshot slots a search of `sims` simulations (the decision's
    /// budget, a pool's maximum) keeps: `node_cache`, except that exactly the
    /// default `256` is raised to `1024` above 5,000 simulations (a slot is
    /// about 220 KB). Clamped to `tree::MAX_SNAPS` by the caller.
    pub const fn snap_slots(&self, sims: u32) -> u32 {
        if self.node_cache == 256 && sims > 5000 {
            1024
        } else {
            self.node_cache as u32
        }
    }

    /// The decisions a leaf settle may answer after a walk that answered
    /// `spent`: `settle_cap` a boundary for [`Settle::Turns`], else what the
    /// walk cap has left (every other mode, as before the turn horizon).
    pub const fn settle_budget(&self, spent: u32) -> u32 {
        match self.leaf_settle {
            Settle::Turns(n) => self.settle_cap.saturating_mul(n as u32),
            _ => self.walk_cap.saturating_sub(spent),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A driver's budget: search reads no clock, so the wall cap lives here and
/// the caller answers with it. [`Never`] is a search that runs to the end.
pub trait Stop {
    /// Whether the search stops before simulation `sims_done`.
    fn stop(&mut self, sims_done: u32) -> bool;
}

/// A [`Stop`] that never fires.
#[derive(Clone, Copy, Debug, Default)]
pub struct Never;

impl Stop for Never {
    #[inline]
    fn stop(&mut self, _sims_done: u32) -> bool {
        false
    }
}

/// The world the tree's simulation `j` plays: one per simulation when
/// `worlds` is `0` (D3's default), else `j % worlds`. Each held world is dealt
/// once and copied after. The flat strategy rotates the held worlds instead,
/// so a pair never repeats ([`flat::world_for`]).
pub const fn world_index(j: u32, worlds: u32) -> u32 {
    if worlds == 0 { j } else { j % worlds }
}

/// The index simulation `j`'s policy seed is drawn under: `j`, or with
/// `world_seeds` its world's index (the same at `worlds = 0`).
pub const fn seed_index(j: u32, cfg: &Config) -> u32 {
    if cfg.world_seeds {
        world_index(j, cfg.worlds)
    } else {
        j
    }
}

/// The width of a node with `v` visits under progressive widening, in
/// candidate order: with `k = prior_top_k`, `cap` candidates when `k` is `0`
/// (today), else the first `k` and each later candidate `i` from `k` to
/// `cap - 1` admitted once `v >= w << (i - k)` (`w = widen_visits`). Clamped
/// to `1..=cap`, so a node always offers one candidate and never more than the
/// cap, and the width never falls as visits grow.
pub fn width(v: u32, k: u8, w: u32, cap: usize) -> usize {
    let cap = cap.clamp(1, MAX_CANDIDATES);
    let k = usize::from(k).min(cap);
    if k == 0 {
        return cap;
    }
    let mut n = k;
    for i in k..cap {
        // `i - k` is at most five, so the shift cannot leave `u64`.
        if u64::from(v) < u64::from(w) << (i - k) {
            break;
        }
        n += 1;
    }
    n.clamp(1, cap)
}
