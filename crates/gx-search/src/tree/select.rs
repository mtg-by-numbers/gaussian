//! `gx-search::tree::select`: the tree searcher — one simulation per world,
//! descended from the root by PUCT, walked by the base policy between
//! searched points of any seat, scored once at the first new node.
//!
//! Determinism is SR1B's: world `w`'s seed is `world_seed(cx.seed, w)`,
//! simulation `j`'s policy seed is `stream(cx.seed, SIMULATION, j)` (with
//! `Config::world_seeds`, `j`'s world index in place of `j`), every
//! seat's policy is restored with `clone_from` and `reset` before each
//! simulation, and a node's base answer is asked of a probe clone so asking
//! never changes a policy's memory. A run allocates only in
//! [`Tree::reserve`](super::node::Tree::reserve) — and, with the transposition
//! table on, only in [`Searcher::tt_reserve`], which is why the table is built
//! before the first `run` and never during one.

use gx_policy::repeat::TurnHistory;
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Heuristic, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use crate::determinise::{Redeal, world_seed};
use crate::eval::Evaluator;
use crate::seat::root::SeatRoot;
use crate::sim::walk::{self, At};
use crate::sim::world::{MAX_HELD, Refuse, World};
use crate::sim::{
    CODES, Config, MAX_CANDIDATES, Root, SEATS, SearchCtx, Stop, seed_index, world_index,
};

use super::Outcome;
use super::key::Cands;
use super::macros::{Variant, declaration};
use super::node::{NONE, Priors, Tree};
use super::pay::{Ask, Plans};
use super::tt::Tt;

mod clair;
use resume::{MAX_SNAPS, Snaps};

mod budget;
mod cand;
use budget::{adapt_budget, sample_root_temp, sim_budgets};
mod depth;
mod leaf;
pub(super) mod pool;
mod prior;
pub(super) mod resume;
mod sim;
mod sole;
mod widen;

/// Every seat's searched points stop the tree's walks (D2 (c)).
const ALL_SEATS: u8 = ((1u16 << SEATS) - 1) as u8;

/// Entries on one simulation's path. A path at the cap ends its simulation
/// where it stands; nothing here can be sized from the budget.
const PATH_CAP: usize = 256;

/// One simulation's path: `(node, edge)` from the root down, and how many
/// entries it holds. Not each node's `parent`/`via`: a transposition makes a
/// node shared, and a shared node has many parents.
struct Trail {
    /// The edges taken, from the root down.
    at: [(u32, u32); PATH_CAP],
    /// Entries in use.
    n: usize,
}

impl Trail {
    /// No edge taken yet.
    const EMPTY: Trail = Trail {
        at: [(0, 0); PATH_CAP],
        n: 0,
    };

    /// Whether node `h` is on the path.
    fn holds(&self, h: u32) -> bool {
        self.at[..self.n].iter().any(|p| p.0 == h)
    }
}

/// What the transposition table says about the point a world reached.
enum Transposed {
    /// The switch is off, or the edge already has a child: nothing was asked.
    Off,
    /// The position is already a node, and the edge now points at it.
    Linked(u32),
    /// The position is above the simulation on its own path: a loop.
    Cycle,
    /// The position is new: the key, for the node `Tree::add` makes.
    Miss(u64),
}

/// One simulation's running state, and the search's settings.
struct Sim {
    /// The search's context.
    cx: SearchCtx,
    /// The search's settings.
    cfg: Config,
    /// The searching seat.
    searching: u8,
    /// Bitmask of seats whose decisions receive tree nodes.
    stop_at: u8,
    /// Candidates per point, clamped.
    cap: usize,
    /// The index the policy seed is drawn under: the simulation's, or with
    /// `Config::world_seeds` its world's ([`seed_index`]).
    j: u32,
    /// Its policy seed.
    seed: u64,
    /// The world index and its seed.
    world: (u32, u64),
    /// Whether this simulation resumes (`Config::node_cache` armed).
    resume: bool,
    /// Whether this simulation may save new snapshots (false on the last
    /// simulation of a held world, which can never be resumed).
    save_snaps: bool,
    /// Decisions the tree itself applied (the policy ordinal).
    ord: u32,
    /// Decisions the walks answered.
    spent: u32,
    /// Tree edges played from the root (`Outcome::leaf_points`).
    points: u32,
    /// Root turn number (for non-muting winning-line urgency).
    root_turn: u32,
    /// Number of live seats at the root (for opponent-elimination urgency).
    root_live: u8,
}

impl Sim {
    /// The candidate cap at a point `seat` answers: the searching seat's own
    /// cap, an opponent's `opponent_limit` clamped to `1..=cap`.
    fn cap_for(&self, seat: u8) -> usize {
        if seat == self.searching {
            self.cap
        } else {
            usize::from(self.cfg.opponent_limit).clamp(1, self.cap)
        }
    }
}

/// The root's candidates and the payment plans their lead cast's edges stand
/// for.
struct RootPoint {
    cands: Cands,
    plans: Plans,
    /// The net prior over `cands`, read in world 0 (`prior = "net"`).
    prior: Option<Priors>,
    /// World 0 was dealt and only read: simulation 0 starts in it.
    dealt: bool,
}

/// The tree searcher: the seat root, the world buffers, the world maker, one
/// policy clone per seat and a probe, the tree's slabs and the transposition
/// table.
pub struct Searcher<'a, P = Heuristic> {
    pol: P,
    pols: [P; SEATS],
    probe: P,
    world: World,
    redeal: Redeal,
    /// The root as the searching seat may know it: every world is dealt from
    /// it, and the base answer falls back to a copy of it.
    seat_root: SeatRoot,
    tree: Tree,
    /// The transposition table, boxed so a searcher stays small enough to sit
    /// beside the flat one in an enumerator (`crates/gx-run/src/pair/`).
    tt: Option<Box<Tt>>,
    /// The snapshots of a run (`Config::node_cache`), boxed for the same
    /// reason as the table.
    snaps: Box<Snaps<P>>,
    /// The leaf oracle of a clairvoyant search (`crate::clair`); `None` on
    /// every honest searcher.
    oracle: Option<Box<clair::Oracle<P>>>,
    /// The evaluator `Leaf::Mix` scores with.
    eval: Evaluator,
    /// Reusable legal-code buffers for `simulate` and `play` (avoids 4 KB stack `memset` per sim).
    sim_codes: Option<Box<[u32; CODES]>>,
    play_codes: Option<Box<[u32; CODES]>>,
    /// Reusable per-sim trail, candidate, and payment-plan buffers (avoids
    /// per-sim stack zero-initialization and by-value `memmove` copies).
    sim_trail: Option<Box<Trail>>,
    sim_cands: Option<Box<Cands>>,
    sim_plans: Option<Box<Plans>>,
    program: &'a dyn Program,
    /// Each seat's turn history at its searched roots, kept across a game's
    /// runs (the walk policies are reset every simulation).
    repeat: [TurnHistory; SEATS],
    /// The run's root, observed in `repeat` (a priority root only).
    root_seen: Option<walk::RootKey>,
    /// The repeat guard is on ([`Self::with_repeat_guard`]).
    guard: bool,
    root_logits: Vec<i32>,
}

impl<'a> Searcher<'a, Heuristic> {
    /// The tree search over `program` with [`Heuristic`] as its base policy.
    pub fn new(program: &'a dyn Program) -> Self {
        Self::with_policy(program, Heuristic::new())
    }
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The tree search over `program` with `pol` as its base policy. The
    /// slabs are empty until the first `run`.
    pub fn with_policy(program: &'a dyn Program, mut pol: P) -> Self {
        // A walk hashes no view for the policy's own repeat check: the root's
        // history ([`Self::with_repeat_guard`]) guards the real game.
        pol.track_repeat(false);
        let pols = core::array::from_fn(|_| pol.clone());
        Self {
            probe: pol.clone(),
            pol,
            pols,
            world: World::new(),
            redeal: Redeal::new(),
            seat_root: SeatRoot::new(),
            tree: Tree::new(),
            tt: None,
            snaps: Box::new(Snaps::new()),
            oracle: None,
            eval: Evaluator::default(),
            sim_codes: Some(Box::new([0u32; CODES])),
            play_codes: Some(Box::new([0u32; CODES])),
            sim_trail: Some(Box::new(Trail::EMPTY)),
            sim_cands: Some(Box::new(Cands::default())),
            sim_plans: Some(Box::new(Plans::default())),
            program,
            repeat: [TurnHistory::NEW; SEATS],
            guard: false,
            root_seen: None,
            root_logits: Vec::new(),
        }
    }

    /// Guards a game's real choices against repeats (CR 732.2a, 104.4b): the
    /// searcher keeps each seat's turn history across [`Self::run`]s, a root
    /// whose candidate led back to a state seen this turn is dropped. Off by
    /// default, so one root searched twice gives one outcome; a driver
    /// that plays a game's choices turns it on.
    pub fn with_repeat_guard(mut self) -> Self {
        self.guard = true;
        self
    }

    /// [`Self::with_repeat_guard`] for a driver that builds a searcher per
    /// decision: `hist` is what [`Self::history`] gave for `seat` after its
    /// last run. Without it the guard forgets the game with the searcher (#6578).
    pub fn guarded_by(mut self, seat: u8, hist: TurnHistory) -> Self {
        if let Some(h) = self.repeat.get_mut(usize::from(seat)) {
            *h = hist;
        }
        self.with_repeat_guard()
    }

    /// `seat`'s turn history after the last run ([`Self::guarded_by`]).
    pub fn history(&self, seat: u8) -> TurnHistory {
        self.repeat[usize::from(seat) % SEATS]
    }

    /// The tree of the last run.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// The world of the last run, and its held-world counters.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world buffers, for a test that switches the hold off.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Builds the transposition table with room for `entries` positions
    /// (rounded up to a power of two, at least 64). Allocates now, so no run
    /// does; call it before the first `run`. A searcher with no table treats
    /// [`Config::tt`] as off and says so ([`Outcome::tt_unarmed`]).
    pub fn tt_reserve(&mut self, entries: u32) {
        self.tt = Some(Box::new(Tt::new(entries)));
    }

    /// Seat bitmask for `OpponentFocus::Leader`: `seat` plus the highest-valued
    /// live opponent according to `cfg.leaf`.
    fn leader_stop_mask(&mut self, cfg: &Config, seat: u8) -> u8 {
        let vals = if cfg.leaf == crate::sim::Leaf::Mix {
            self.eval.value(
                &mut self.world.g,
                &mut self.world.d,
                self.program,
                &mut self.world.x,
                seat,
            )
        } else {
            crate::sim::leaf::value_with(
                &self.world.g,
                &mut self.world.d,
                self.program,
                &mut self.world.x,
                cfg.leaf,
            )
        };
        let live = crate::sim::leaf::live(&self.world.g);
        let mut best: Option<(u8, i64)> = None;
        for off in 1..SEATS {
            let opp = (usize::from(seat) + off) % SEATS;
            if live & (1 << opp) == 0 {
                continue;
            }
            let v = vals[opp];
            if best.is_none_or(|(_, bv)| v > bv) {
                best = Some((opp as u8, v));
            }
        }
        (1u8 << seat) | best.map_or(0, |(l, _)| 1u8 << l)
    }

    /// Searches `root`. Allocates only when the tree slabs or the held-world
    /// ring grow (inside `alloc_scope!(search.node)` and
    /// `alloc_scope!(search.fork)`); reads no clock. The exact gap stop
    /// (`cfg.stop_early`) may end it before the budget, in which case
    /// `stopped_early` says so and the choice is the tree's.
    pub fn run(
        &mut self,
        root: &Root<'_>,
        cx: &SearchCtx,
        cfg: &Config,
        stop: &mut impl Stop,
    ) -> Outcome {
        let mut out = Outcome::default();
        let seat = root.answerer();
        if cfg.tt {
            out.tt_unarmed = self.tt.is_none();
        }
        if usize::from(seat) >= SEATS || root.codes.len() <= 1 {
            return self.skip_run(out);
        }
        // The one read of the true root: every world below is dealt from the
        // seat root (a clairvoyant sight's is the true root, by name). A
        // refused one refuses each world, counted where it is.
        let sight = self.redeal.sight();
        let _ = self.seat_root.of_root(root, sight, &mut self.world.x);
        // Each world this search plays is dealt once and copied after.
        let (sim_budget, reserve_sims) = sim_budgets(cfg, cx.seed);
        self.world.hold(cfg.worlds);
        self.set_selection(cfg, seat);
        self.tree.reserve(reserve_sims);
        // One generation a run, and the root is the first position in it.
        let mut root_key = None;
        if cfg.tt
            && let Some(tt) = self.tt.as_mut()
        {
            tt.clear();
            root_key = Some(tt.key(self.seat_root.store(), self.program.tally_clamp(), seat));
        }
        let Some(rp) = self.root_point(root, cx, cfg, &mut out) else {
            self.note_root(root, out.choice);
            return out;
        };
        let sim_budget = adapt_budget(cfg, sim_budget, rp.prior.as_ref(), self.seat_root.store());
        let resume = self.arm_resume(cfg, reserve_sims, &mut out);
        let start = self.mark();
        out.searched = true;
        let Some(r0) = self.tree.add(seat, root.dec.kind as u8, NONE, NONE) else {
            return out;
        };
        if let Some(p) = &rp.prior {
            self.tree.seed(r0, p);
            out.root_prior[..usize::from(p.n)].copy_from_slice(&p.p[..usize::from(p.n)]);
        }
        if let Some(k) = root_key
            && let Some(tt) = self.tt.as_mut()
            && !tt.insert(k, r0)
        {
            out.tt_full += 1;
        }
        let root_turn = self.seat_root.store().turn_plan.turn_no;
        let root_live = crate::sim::leaf::live(self.seat_root.store()).count_ones() as u8;
        let mut stop_at = first_stop_mask(cfg, seat);
        for j in 0..sim_budget {
            if cfg.stop_early && cfg.temp == 0 && j > 0 && self.gap_holds(r0, sim_budget, j) {
                out.stopped_early = true;
                break;
            }
            if stop.stop(j) {
                out.stopped = true;
                break;
            }
            out.sims += 1;
            let sj = seed_index(j, cfg);
            let sim_seed = seed::stream(cx.seed, tag::SIMULATION, u64::from(sj));
            let w = world_index(j, cfg.worlds);
            let ws = world_seed(cx.seed, w);
            // A held world resumes: it is copied (or restored) only where the
            // simulation leaves the snapshots, in `simulate`.
            let resumes = resume && self.world.holds(ws);
            if !resumes {
                self.reset(sim_seed);
                if j > 0 || !rp.dealt {
                    let (re, sr) = (&mut self.redeal, &self.seat_root);
                    if let Err(why) = self.world.build(re, sr, root, seat, ws) {
                        count_refusal(&mut out, why);
                        continue;
                    }
                }
            }
            let mask = *stop_at.get_or_insert_with(|| self.leader_stop_mask(cfg, seat));
            let mut sim = Sim {
                cx: *cx,
                cfg: *cfg,
                searching: seat,
                stop_at: mask,
                cap: usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8)),
                j: sj,
                seed: sim_seed,
                world: (w, ws),
                resume,
                save_snaps: resume && (cfg.worlds == 0 || j + cfg.worlds < sim_budget),
                ord: 1,
                spent: 0,
                points: 0,
                root_turn,
                root_live,
            };
            if self.simulate(root, r0, &rp, &mut sim, &mut out, resumes) {
                out.scored += 1;
                self.count_leaf(start, &sim, &mut out);
            } else {
                out.stalled += 1;
            }
        }
        self.choose(r0, &rp.cands, &rp.plans, cfg.temp, cx.seed, &mut out);
        self.note_root(root, out.choice);
        out.plan_merged += u32::from(rp.plans.merged);
        out
    }

    /// Whether this run resumes, its pool sized by the decision's budget
    /// (`sims`, the pool's maximum): [`Config::snap_slots`] slots clamped to
    /// [`MAX_SNAPS`] (the `search.fork` sign-off), `ceil(cap / worlds)` a
    /// world; armed only with world seeds and 1 to [`MAX_HELD`] held worlds.
    fn arm_resume(&mut self, cfg: &Config, sims: u32, out: &mut Outcome) -> bool {
        if cfg.node_cache == 0 {
            return false;
        }
        if cfg.worlds == 0 || cfg.worlds > MAX_HELD || !cfg.world_seeds {
            out.resume_unarmed = true;
            return false;
        }
        let cap = cfg.snap_slots(sims).min(MAX_SNAPS);
        let quota = cap.div_ceil(cfg.worlds);
        let (cap, quota) = (u16::try_from(cap), u16::try_from(quota));
        self.snaps
            .reserve(cap.unwrap_or(0), quota.unwrap_or(u16::MAX), &self.pol);
        true
    }

    /// Whether the exact gap stop holds before simulation `j`: the most
    /// visited root edge leads the runner-up by more visits than the
    /// simulation budget has left, so no remaining simulation can overtake it
    /// (each adds at most one visit to one edge, and a tie goes to candidate
    /// order).
    fn gap_holds(&self, r0: u32, sims: u32, j: u32) -> bool {
        let (mut first, mut second) = (0u32, 0u32);
        for e in self.tree.edges_of(r0) {
            let n = self.tree.edge(e).n;
            if n > first {
                second = first;
                first = n;
            } else if n > second {
                second = n;
            }
        }
        first - second > sims - j
    }

    /// Observes a priority root in the seat's turn history, and moves a
    /// banned base answer `base` to the pass (CR 732.2a, 104.4b).
    fn observe_root(&mut self, root: &Root<'_>, seat: u8, base: u16) -> u16 {
        self.root_seen = None;
        if !self.guard {
            return base;
        }
        let hist = &mut self.repeat[usize::from(seat)];
        self.root_seen = walk::RootKey::observe(&mut self.world, self.program, hist, &root.dec);
        self.root_seen
            .as_ref()
            .map_or(base, |rk| rk.lead(hist, root.codes, base))
    }

    /// Drops the candidates that led back to a state seen this turn.
    fn drop_repeats(&self, root: &Root<'_>, seat: u8, rc: &mut Cands) {
        let Some(rk) = &self.root_seen else { return };
        let hist = &self.repeat[usize::from(seat)];
        rc.drop_after_lead(|c| {
            root.codes
                .get(usize::from(c.code))
                .is_some_and(|&k| rk.banned(hist, k))
        });
    }

    /// Records the root's choice, so a return to its state is seen.
    fn note_root(&mut self, root: &Root<'_>, choice: u16) {
        if let Some(rk) = self.root_seen {
            let hist = &mut self.repeat[usize::from(root.answerer())];
            rk.record(hist, root.codes, choice);
        }
    }

    /// The base answer and the root's candidates, read in world 0 (or a
    /// plain copy of the seat root when world 0 is refused); `None` when the
    /// root is not searched.
    fn root_point(
        &mut self,
        root: &Root<'_>,
        cx: &SearchCtx,
        cfg: &Config,
        out: &mut Outcome,
    ) -> Option<RootPoint> {
        let seat = root.answerer();
        let cap = usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8));
        let seed0 = seed::stream(cx.seed, tag::SIMULATION, 0);
        self.reset(seed0);
        let ws0 = world_seed(cx.seed, 0);
        let mut dealt = cfg.payment_plans <= 1 && cfg.worlds == 0;
        let dec0 = match self
            .world
            .build(&mut self.redeal, &self.seat_root, root, seat, ws0)
        {
            Ok(dec) => dec,
            Err(why) => {
                dealt = false;
                count_refusal(out, why);
                self.world.copy(&self.seat_root);
                root.dec
            }
        };
        let pcx = self.pcx(seat, seed0, 0);
        out.base = walk::ask(
            &mut self.world,
            self.program,
            &mut self.pols[usize::from(seat)],
            &dec0,
            root.codes,
            &pcx,
        );
        out.base = self.observe_root(root, seat, out.base);
        out.choice = out.base;
        if cfg.land_first && walk::land_first(&root.dec, root.codes, out.base) {
            // The base plays a land: played, not searched (`land_first`).
            out.lands_first += 1;
            return self.drop_root_prior();
        }
        // A declaration's later decision is played by the macro a driver
        // chose at its first one, never searched again.
        if declaration(&root.dec) && !walk::searched(&root.dec, root.prev) {
            return self.drop_root_prior();
        }
        let mut plans = Plans::default();
        let rc = if declaration(&root.dec) {
            self.decl_cands(&root.dec, root.codes, (seat, out.base), (cap, cfg))
        } else {
            let ask = Ask {
                dec: &root.dec,
                searching: seat,
                codes: root.codes,
                base: out.base,
                cap,
                edge_state: cfg.edge_state,
            };
            let reads = self.eval.evals();
            let (rc, p) = self.root_planned(&ask, cfg);
            out.net_reads += (self.eval.evals() - reads) as u32;
            plans = p;
            rc
        };
        let mut rc = rc;
        self.drop_repeats(root, seat, &mut rc);
        if cfg.drop_in_force {
            super::in_force::drop_in_force(&self.world.g, self.program, root.codes, &mut rc);
        }
        out.root_random = self.draw_random(root, cx.seed, cfg, (cap, out.base), &mut rc);
        sole::note_cands(out, &rc);
        out.root_plans = rc
            .as_slice()
            .iter()
            .fold(0, |n, c| n + u8::from(c.variant == Some(Variant::Plan)));
        if rc.n < 2 {
            return self.drop_root_prior();
        }
        let prior = self.root_prior(&root.dec, root.codes, &rc, out);
        let prior = prior::apply_root_noise(&rc, prior, (cfg.noise, cfg.noise_alpha), cx.seed);
        Some(RootPoint {
            cands: rc,
            plans,
            prior,
            dealt,
        })
    }

    /// The root edge with the most visits, ties to candidate order (or
    /// visit-temperature sampled when `temp > 0`); the base answer after a
    /// stop or with nothing scored.
    fn choose(
        &self,
        r0: u32,
        rc: &Cands,
        plans: &Plans,
        temp: u32,
        cx_seed: u64,
        out: &mut Outcome,
    ) {
        out.nodes = self.tree.len();
        out.root_value = self.tree.sum(r0);
        let mut best: Option<(u32, usize)> = None;
        for (i, c) in rc.as_slice().iter().enumerate() {
            let n = self
                .tree
                .edges_of(r0)
                .find(|&e| self.tree.edge(e).key == c.key)
                .map_or(0, |e| self.tree.edge(e).n);
            out.root_visits[i] = n;
            out.root_q[i] = self.tree.q_of(r0, c.key);
            if best.is_none_or(|(b, _)| n > b) {
                best = Some((n, i));
            }
        }
        match best {
            Some((n, best_i)) if n > 0 && !out.stopped && out.scored > 0 => {
                let i = if temp > 0 {
                    sample_root_temp(&out.root_visits[..usize::from(rc.n)], temp, cx_seed, best_i)
                } else {
                    best_i
                };
                out.choice = rc.c[i].code;
                out.variant = rc.c[i].variant;
                if out.variant == Some(Variant::Plan) {
                    out.plan = plans.get(rc.c[i].key.state()).copied();
                }
            }
            _ => {
                out.choice = out.base;
                out.variant = rc.c[0].variant;
                out.stopped = true;
            }
        }
    }

    /// The table's answer for the point this world reached at edge `e`, when
    /// the edge has no child yet: nothing (`Off`), the node the edge now points
    /// at (`Linked`), a position above the simulation on its own path
    /// (`Cycle`), or a new position (`Miss`, with the key for the node `add`
    /// makes). Only the 64-bit key verifies a position; the kind guards the
    /// mapping ([`super::tt`]).
    fn transposed(
        &mut self,
        e: u32,
        at: (u8, u8),
        trail: &Trail,
        sim: &Sim,
        out: &mut Outcome,
    ) -> Transposed {
        if !sim.cfg.tt {
            return Transposed::Off;
        }
        let Some(tt) = self.tt.as_mut() else {
            return Transposed::Off;
        };
        let key = tt.key_mut(&mut self.world.g, self.program.tally_clamp(), sim.searching);
        out.tt_probes += 1;
        let Some(h) = tt.find(key) else {
            return Transposed::Miss(key);
        };
        let n = self.tree.node(h);
        if (n.seat, n.kind) != at {
            return Transposed::Miss(key);
        }
        if trail.holds(h) {
            out.tt_cycles += 1;
            return Transposed::Cycle;
        }
        self.tree.link(e, h);
        out.tt_hits += 1;
        Transposed::Linked(h)
    }

    /// A simulation whose world reached a point no child of the edge holds:
    /// count the divergence, and with `Config::diverge_siblings` give the point
    /// a sibling child under the edge, so its value reaches the edge's Q.
    fn diverged(
        &mut self,
        (at, rs): (At, (u8, u8)),
        here: (&[u32], &Cands),
        (node, e): (u32, u32),
        trail: &mut Trail,
        sim: &mut Sim,
        out: &mut Outcome,
    ) {
        out.diverged += 1;
        let (v, prior) = if sim.cfg.diverge_siblings {
            self.leaf_prior(at, here, sim, out)
        } else {
            (self.leaf_at(at, sim, out), None)
        };
        let leaf = sim
            .cfg
            .diverge_siblings
            .then(|| self.tree.add(rs.0, rs.1, node, e))
            .flatten();
        if let Some(c) = leaf {
            self.seed(c, prior.as_ref(), out);
            out.siblings += 1;
            out.max_depth = out.max_depth.max(u32::from(self.tree.node(c).depth));
        }
        self.end(trail, (node, e), leaf, &v);
    }

    /// Ends a simulation: `(node, edge)` joins the path, the edge counts it,
    /// the path's nodes take `v` and so does `leaf` (the node the world reached,
    /// when there is one). A path at the cap credits the node it stands on.
    ///
    /// The path is what is credited, not the node's `parent`/`via`: a shared
    /// node has many parents.
    fn end(&mut self, trail: &mut Trail, at: (u32, u32), leaf: Option<u32>, v: &[i64; SEATS]) {
        let n = trail.n;
        if let Some(slot) = trail.at.get_mut(n) {
            *slot = at;
            self.tree.backup_path(&trail.at[..n + 1], leaf, v);
        } else {
            self.tree.backup_path(&trail.at[..n], Some(at.0), v);
        }
    }

    /// A policy context for `seat` in the world.
    fn pcx(&mut self, seat: u8, seed: u64, ordinal: u32) -> PolCtx {
        let turn = EmitStore::regions(&mut *self.world.g).turn_plan.turn_no;
        PolCtx {
            seed,
            seat,
            ordinal,
            turn,
        }
    }

    /// Restores and resets every seat's policy for one simulation.
    fn reset(&mut self, seed: u64) {
        for (s, p) in self.pols.iter_mut().enumerate() {
            p.fork_from(&self.pol);
            p.reset(seed, s as u8);
        }
    }
}

/// The stop mask a run starts with: the searching seat alone without opponent
/// nodes, every seat when all opponents get nodes, and `None` when the leader
/// is picked from the root's values on the first simulation.
fn first_stop_mask(cfg: &Config, seat: u8) -> Option<u8> {
    if !cfg.opponent_nodes {
        Some(1 << seat)
    } else if cfg.opponent_focus == crate::sim::OpponentFocus::All {
        Some(ALL_SEATS)
    } else {
        None
    }
}

fn count_refusal(out: &mut Outcome, why: Refuse) {
    match why {
        Refuse::Mark => out.refused_mark += 1,
        Refuse::List => out.refused_list += 1,
    }
}
