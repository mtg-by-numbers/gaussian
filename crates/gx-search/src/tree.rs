//! `gx-search::tree`: the search tree — single-observer PUCT over semantic
//! edge keys, opponents as max-n nodes, declarations as macro edges.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//! It is SR1B's loop ([`crate::sim`]) with a tree on top: each simulation
//! builds a world of the root redealt by what the searching seat may know,
//! descends the tree from the root, and walks with the base policy between
//! searched points of *any* seat, so an opponent's searched point is a node
//! that chooses for its own entry of the value vector (D2 (c)).
//!
//! Four properties are built in, not measured later:
//!
//! - **Semantic keys** ([`key`]): an edge names an action as its actor
//!   perceives it, never a list index, so its statistics mean the same action
//!   in every world (audit F3). Root keys come from the searching seat's view
//!   and are the same in every world.
//! - **The availability rule** ([`node`]): an edge's exploration term counts
//!   only the visits in which it was legal.
//! - **Max-n** ([`node`]): the leaf's per-seat vector is backed up whole and a
//!   node reads its acting seat's entry; no scalar is formed (lesson B1).
//! - **Macro edges** ([`macros`]): a whole attack or block declaration is one
//!   edge (D1 (b)), so gaussian's one-decision-per-creature combat (D16) does
//!   not multiply depth.
//!
//! A simulation at node `v`: list this world's candidates at `v`'s point
//! (the base answer first, then ascending by key, at most six), count each
//! existing edge's availability, add new edges while `v` has fewer than six,
//! pick one by PUCT, apply it (a code, or the macro's steps), and walk to the
//! next point of any seat. A priority mana ability is never a candidate (D1
//! (b): the base policy pays mana, and activating one keeps priority, so an
//! edge for it would spend the budget without reaching the opponents), unless
//! `payment_plans > 1`, when the lead cast also gets plan edges (owner 12-04,
//! [`pay`]): a plan's mana abilities are activated as the macro's steps, not
//! as candidates, and the point still holds only that cast's plans beside its
//! own base answer. A chosen plan is in [`Outcome::plan`]; a driver plays it,
//! source by source and then the cast, through [`follow`]. A point holding only a pass and mana abilities has one
//! candidate: it is applied, never searched. A missing child is created there
//! and the leaf scored once; a child whose `(acting seat, kind)` is not the point this
//! world reached either ends the simulation with a leaf (`diverged`, with
//! `Config::diverge_siblings` off) or gets a sibling child under the same edge
//! so its value reaches the edge's Q (`siblings`); otherwise the simulation
//! descends. A searched point with one candidate is not a node: it is applied
//! and the walk goes on.
//!
//! The root's choice is the edge with the most visits (ties to candidate
//! order). A [`Stop`](crate::sim::Stop) before the budget, or no scored
//! simulation, plays the base answer, as SR1B's flat strategy does.
//!
//! The exact gap stop (`Config::stop_early`, on by default, gorge's `GapStop`)
//! ends the run once the most-visited root edge leads the runner-up by more
//! visits than remain: no remaining simulation can change the choice, which is
//! the one the full budget would make. The run says so ([`Outcome::stopped_early`])
//! without setting `stopped`.
//!
//! **Transpositions** ([`tt`]) are an experiment switch, off by default
//! (`Config::tt`). With it on and a table reserved (`Searcher::tt_reserve`),
//! a child whose seat-masked position is already a node links that node
//! instead of adding one, so its statistics are shared — and a position that
//! is above the simulation on its own path ends it instead (`tt_cycles`).
//! Backup therefore follows the simulation's path, not each node's single
//! `parent`/`via` ([`node::Tree::backup_path`]). Off, the search is
//! bit-identical to a tree with no table: the same simulation, the same sums.
//!
//! A net prior (`[seat.eval] prior = "net"`, N2, [`select`]'s `prior`
//! module) replaces PUCT's uniform `P` with the net's policy over a node's
//! candidates, read once where the world that creates the node stands
//! ([`node::Priors`]); off by default, and off the search is the uniform one
//! bit for bit.
//!
//! Progressive widening (`Config::prior_top_k`, off by default) offers a node
//! only its first `k` candidates and admits each later one as the node's
//! visits grow ([`crate::sim::width`]), so the candidate order is a prior that
//! narrows the tree without cutting its tail for good. A leaf is read after
//! the stack (or the turn) is settled when `Config::leaf_settle` asks for it
//! (off by default): the tree decides the node's `(seat, kind)` at the point
//! it reached and only the value moves.
//!
//! Slabs are sized from the budget and allocated inside
//! `alloc_scope!(search.node)`, grown only ([`node::Tree::reserve`]); the
//! held-world ring grows inside `alloc_scope!(search.fork)`
//! ([`World::hold`](crate::sim::world::World::hold)). Not built here, by the
//! brief: tree reuse across decisions, paranoid backup,
//! the choice by paired games. Opponent narrowing is `Config::opponent_nodes`
//! (the base policy answers the opponents) and `opponent_limit` (an opponent's
//! point keeps that many candidates; one is no node at all).

pub mod follow;
pub mod in_force;
pub mod key;
pub mod macros;
pub mod node;
pub mod pay;
pub mod random;
pub mod rank;
pub mod scored;
pub mod select;
pub mod tt;

pub use select::Searcher;
pub use select::pool::ReusePool;
pub use select::resume::MAX_SNAPS;

use crate::sim::{MAX_CANDIDATES, SEATS};

use key::EdgeKey;
use macros::Variant;

/// Bins of [`Outcome::leaf_points`]; the last holds every leaf this deep or
/// deeper.
pub const POINT_BINS: usize = 32;

/// Bins of [`Outcome::leaf_decisions`]; the last holds every leaf this many
/// decisions or more from the root.
pub const DECISION_BINS: usize = 128;

/// What one tree search decided, and what it saw on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The chosen index into the root's legal list: the code of the cast or
    /// declaration the chosen edge stands for. For a declaration macro a
    /// driver plays its later steps through [`macros::macro_step`]; for a plan
    /// edge `choice` is the cast itself, and a driver plays [`Outcome::plan`]
    /// through [`follow`] (one that does not plays the plain cast).
    pub choice: u16,
    /// The base policy's answer at the root.
    pub base: u16,
    /// Whether the root was searched: `false` for a declaration's later
    /// decision, a root with one candidate, or a root with fewer than two
    /// codes, whose choice is the base answer.
    pub searched: bool,
    /// The macro variant chosen at a declaration root.
    pub variant: Option<Variant>,
    /// The payment plan the chosen root edge stands for, when it is a plan
    /// edge ([`Variant::Plan`]); `None` otherwise, after a stop, or with
    /// nothing scored.
    pub plan: Option<pay::Plan>,
    /// Plan edges among the root's candidates.
    pub root_plans: u8,
    /// Simulations attempted, refusals and stalls included.
    pub sims: u32,
    /// Simulations whose leaf was backed up.
    pub scored: u32,
    /// Simulations whose world the redeal refused.
    pub refused_mark: u32,
    /// Simulations whose world's root list was not the root's.
    pub refused_list: u32,
    /// Simulations that could not finish (an apply error, a halt).
    pub stalled: u32,
    /// Simulations that reached the walk cap; their leaf is scored.
    pub capped: u32,
    /// Codes or keys a candidate list or a full node left out.
    pub cut: u32,
    /// Simulations that met a child whose point differs from the world's.
    pub diverged: u32,
    /// Children added beside an edge's first child because the world reached a
    /// different point.
    pub siblings: u32,
    /// Macro steps that had no legal step and were finished by the base
    /// policy.
    pub macro_failed: u32,
    /// Plan edges whose sources did not pay the total the plan was computed
    /// for: automatic payment paid the rest (`tree::pay`).
    pub plan_short: u32,
    /// Plan edges that left mana in the pool when the cast was reached: it
    /// floated until the step ended (CR 500.4).
    pub plan_float: u32,
    /// Plan edges whose pre-tap left exactly the plan's total in the pool when
    /// the cast was reached: the plans played with nothing short or floating.
    pub plan_exact: u32,
    /// Two plans of one cast with one 16-bit signature: the first was kept.
    pub plan_merged: u32,
    /// Node visits `Config::prior_quiet` held to the pass alone, or to fewer
    /// keys than `prior_top_k` alone offers.
    pub quiet: u32,
    /// Priority points `Config::skip_pass` played the base pass at instead of
    /// searching (two or more candidates, no node made).
    pub skipped: u32,
    /// Priority points, the root included, `Config::land_first` played the
    /// base's land at instead of searching.
    pub lands_first: u32,
    /// Codes keyed by their raw operand.
    pub raw_keyed: u32,
    /// Nodes in the tree.
    pub nodes: u32,
    /// The deepest node's depth (the root is 0).
    pub max_depth: u32,
    /// Decisions the base-policy walks answered.
    pub decisions: u64,
    /// Decisions applied along tree edges that already had a child.
    pub replayed: u64,
    /// Turn boundaries the walks crossed.
    pub turns: u64,
    /// Decisions the leaf settles answered (`Config::leaf_settle`).
    pub settled: u64,
    /// Leaves scored with a non-empty stack.
    pub leaf_stack: u32,
    /// Settles that stalled (an apply error or a halt); the leaf is scored
    /// where the settle stopped.
    pub settle_stalled: u32,
    /// The run stopped before the budget, or scored nothing: the choice is
    /// `base`.
    pub stopped: bool,
    /// The run ended by the exact gap stop (`Config::stop_early`): the
    /// choice is the tree's (not `stopped`).
    pub stopped_early: bool,
    /// Keys taken at a new child (the transposition probes).
    pub tt_probes: u32,
    /// Probes that linked a node already in the table.
    pub tt_hits: u32,
    /// Probes whose position was already above them on this simulation's
    /// path: the simulation ended there.
    pub tt_cycles: u32,
    /// Probes the table had no room to enter.
    pub tt_full: u32,
    /// `Config::tt` was on but no table was reserved: the run was off.
    pub tt_unarmed: bool,
    /// Tree edges descended from a snapshot without playing them
    /// (`Config::node_cache`).
    pub resumed: u64,
    /// Snapshots saved.
    pub snapshots: u32,
    /// Simulations that went live from a snapshot below the root.
    pub restores: u32,
    /// Points a full pool had no slot to save.
    pub resume_full: u32,
    /// Slots a full pool or a world at its quota gave to a new point.
    pub slots_replaced: u32,
    /// Simulations in a held world that went live from the root (no snapshot
    /// below it was usable).
    pub root_starts: u32,
    /// `Config::node_cache` was set without `worlds > 0` and `world_seeds`:
    /// the run did not resume.
    pub resume_unarmed: bool,
    /// Scored simulations by their leaf's depth in searched points: the tree
    /// edges played from the root to the leaf, resumed ones included (evalmix
    /// C08; report-only, nothing reads it to choose).
    pub leaf_points: [u32; POINT_BINS],
    /// Scored simulations by the game decisions applied from the root to the
    /// leaf: the tree's own (edges, macro steps, single-candidate points), the
    /// walks' and the leaf settle's (report-only).
    pub leaf_decisions: [u32; DECISION_BINS],
    /// Scored simulations whose leaf stands in the searching seat's next turn
    /// or later: a later turn whose active seat is the searching one, or a
    /// turn at least the game's seat count on (report-only).
    pub next_turn: u32,
    /// The root's candidates, in candidate order.
    pub root_n: u8,
    /// The slot of the root candidate drawn from the moves the limit cut
    /// (`Config::cand_random`): `None` when nothing was drawn. A training
    /// record marks it, so a trainer can tell it from the search's own picks.
    pub root_random: Option<u8>,
    /// Their keys.
    pub root_keys: [EdgeKey; MAX_CANDIDATES],
    /// The code index each one plays first (`key::Cand::code`): a plan or
    /// macro variant shares its cast's or declaration's code. Report-only
    /// (a training record's option index, nets G5b).
    pub root_codes: [u16; MAX_CANDIDATES],
    /// Their visits.
    pub root_visits: [u32; MAX_CANDIDATES],
    /// Their values for the searching seat in Q16 of the pot, as
    /// [`node::Tree::q`] reads the root edge (the root's own mean for an edge
    /// not yet visited; 0 for a candidate with no edge). Report-only (regret
    /// R0): the choice is still the most-visited edge.
    pub root_q: [i64; MAX_CANDIDATES],
    /// The root's value sum.
    pub root_value: [i64; SEATS],
    /// Nodes given the net's prior (`prior = "net"`, the root included).
    pub priors: u32,
    /// Nodes whose net prior was refused ([`crate::eval::PriorError`]): they
    /// keep the uniform prior.
    pub prior_refused: u32,
    /// Leaves whose value and prior came from one net `eval`.
    pub prior_shared: u32,
    /// Net `eval`s that ordered the candidates of a wide point
    /// (`cand_order = "net"`); each also gave the point's prior and, where the
    /// leaf is read there, its value, so no second read was made for them.
    pub net_reads: u32,
    /// Priors taken from such a read: nodes (the root included) given their
    /// shares with no net `eval` of their own.
    pub prior_held: u32,
    /// The root candidates' priors in shares of 65,536, in candidate order:
    /// the net's, or 0 under the uniform prior. Report-only (a training
    /// record's prior).
    pub root_prior: [u32; MAX_CANDIDATES],
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            choice: 0,
            base: 0,
            searched: false,
            variant: None,
            plan: None,
            root_plans: 0,
            sims: 0,
            scored: 0,
            refused_mark: 0,
            refused_list: 0,
            stalled: 0,
            capped: 0,
            cut: 0,
            diverged: 0,
            siblings: 0,
            macro_failed: 0,
            plan_short: 0,
            plan_float: 0,
            plan_exact: 0,
            plan_merged: 0,
            skipped: 0,
            quiet: 0,
            lands_first: 0,
            raw_keyed: 0,
            nodes: 0,
            max_depth: 0,
            decisions: 0,
            replayed: 0,
            turns: 0,
            settled: 0,
            leaf_stack: 0,
            settle_stalled: 0,
            stopped: false,
            stopped_early: false,
            tt_probes: 0,
            tt_hits: 0,
            tt_cycles: 0,
            tt_full: 0,
            tt_unarmed: false,
            resumed: 0,
            snapshots: 0,
            restores: 0,
            resume_full: 0,
            slots_replaced: 0,
            root_starts: 0,
            resume_unarmed: false,
            leaf_points: [0; POINT_BINS],
            leaf_decisions: [0; DECISION_BINS],
            next_turn: 0,
            root_n: 0,
            root_random: None,
            root_keys: [EdgeKey(0); MAX_CANDIDATES],
            root_codes: [0; MAX_CANDIDATES],
            root_visits: [0; MAX_CANDIDATES],
            root_q: [0; MAX_CANDIDATES],
            root_value: [0; SEATS],
            priors: 0,
            prior_refused: 0,
            prior_shared: 0,
            net_reads: 0,
            prior_held: 0,
            root_prior: [0; MAX_CANDIDATES],
        }
    }
}

impl Outcome {
    /// Simulations refused or failed, for a test that must see zero.
    pub fn failures(&self) -> u32 {
        self.refused_mark + self.refused_list + self.stalled
    }
}
