//! `gx-search::tree::select`: the tree searcher — one simulation per world,
//! descended from the root by PUCT, walked by the base policy between
//! searched points of any seat, scored once at the first new node.
//!
//! Determinism is SR1B's: world `w`'s seed is `world_seed(cx.seed, w)`,
//! simulation `j`'s policy seed is `stream(cx.seed, SIMULATION, j)`, every
//! seat's policy is restored with `clone_from` and `reset` before each
//! simulation, and a node's base answer is asked of a probe clone so asking
//! never changes a policy's memory. A run allocates only in
//! [`Tree::reserve`](super::node::Tree::reserve) — and, with the transposition
//! table on, only in [`Searcher::tt_reserve`], which is why the table is built
//! before the first `run` and never during one.

use gx_core::control::{Decision, Outcome as Step};
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Heuristic, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use crate::determinise::{Redeal, world_seed};
use crate::sim::walk::{self, At, WalkCfg};
use crate::sim::world::{Refuse, World};
use crate::sim::{CODES, Config, MAX_CANDIDATES, Root, SEATS, SearchCtx, Stop, world_index};

use super::Outcome;
use super::key::{Cand, Cands, candidates};
use super::macros::{NO_STEP, Variant, declaration, macro_candidates, macro_step};
use super::node::{KIND_CAPPED, KIND_OVER, NO_SEAT, NONE, Tree};
use super::tt::Tt;

mod leaf;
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
    /// Candidates per point, clamped.
    cap: usize,
    /// Simulation index.
    j: u32,
    /// Its policy seed.
    seed: u64,
    /// Decisions the tree itself applied (the policy ordinal).
    ord: u32,
    /// Decisions the walks answered.
    spent: u32,
}

/// A searched point reached in the world: its legal list and candidates.
struct Point {
    codes: [u32; CODES],
    n: usize,
    cands: Cands,
}

/// The tree searcher: the world buffers, the world maker, one policy clone
/// per seat and a probe, the tree's slabs and the transposition table.
pub struct Searcher<'a, P = Heuristic> {
    pol: P,
    pols: [P; SEATS],
    probe: P,
    world: World,
    redeal: Redeal,
    tree: Tree,
    /// The transposition table, boxed so a searcher stays small enough to sit
    /// beside the flat one in an enumerator (`examples/pair`).
    tt: Option<Box<Tt>>,
    program: &'a dyn Program,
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
    pub fn with_policy(program: &'a dyn Program, pol: P) -> Self {
        let pols = core::array::from_fn(|_| pol.clone());
        Self {
            probe: pol.clone(),
            pol,
            pols,
            world: World::new(),
            redeal: Redeal::new(),
            tree: Tree::new(),
            tt: None,
            program,
        }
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
            return out;
        }
        // Each world this search plays is dealt once and copied after.
        self.world.hold(cfg.worlds);
        self.tree.set_cpuct(cfg.cpuct);
        self.tree.reserve(cfg.sims);
        // One generation a run, and the root is the first position in it.
        let mut root_key = None;
        if cfg.tt
            && let Some(tt) = self.tt.as_mut()
        {
            tt.clear();
            root_key = Some(tt.key(root.g, seat));
        }
        let Some(rc) = self.root_point(root, cx, cfg, &mut out) else {
            return out;
        };
        out.searched = true;
        let Some(r0) = self.tree.add(seat, root.dec.kind as u8, NONE, NONE) else {
            return out;
        };
        if let Some(k) = root_key
            && let Some(tt) = self.tt.as_mut()
            && !tt.insert(k, r0)
        {
            out.tt_full += 1;
        }
        for j in 0..cfg.sims {
            if cfg.stop_early && j > 0 && self.gap_holds(r0, cfg, j) {
                out.stopped_early = true;
                break;
            }
            if stop.stop(j) {
                out.stopped = true;
                break;
            }
            out.sims += 1;
            let sim_seed = seed::stream(cx.seed, tag::SIMULATION, u64::from(j));
            self.reset(sim_seed);
            let ws = world_seed(cx.seed, world_index(j, cfg.worlds));
            let dec = match self.world.build(&mut self.redeal, root, seat, ws) {
                Ok(dec) => dec,
                Err(why) => {
                    count_refusal(&mut out, why);
                    continue;
                }
            };
            let mut sim = Sim {
                cx: *cx,
                cfg: *cfg,
                searching: seat,
                cap: usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8)),
                j,
                seed: sim_seed,
                ord: 1,
                spent: 0,
            };
            if self.simulate(root.codes, r0, dec, &rc, &mut sim, &mut out) {
                out.scored += 1;
            } else {
                out.stalled += 1;
            }
        }
        self.choose(r0, &rc, &mut out);
        out
    }

    /// Whether the exact gap stop holds before simulation `j`: the most
    /// visited root edge leads the runner-up by more visits than the
    /// simulation budget has left, so no remaining simulation can overtake it
    /// (each adds at most one visit to one edge, and a tie goes to candidate
    /// order).
    fn gap_holds(&self, r0: u32, cfg: &Config, j: u32) -> bool {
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
        first - second > cfg.sims - j
    }

    /// The base answer and the root's candidates, read in world 0 (or a
    /// plain copy of the root when world 0 is refused); `None` when the root
    /// is not searched.
    fn root_point(
        &mut self,
        root: &Root<'_>,
        cx: &SearchCtx,
        cfg: &Config,
        out: &mut Outcome,
    ) -> Option<Cands> {
        let seat = root.answerer();
        let cap = usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8));
        let seed0 = seed::stream(cx.seed, tag::SIMULATION, 0);
        self.reset(seed0);
        let dec0 = match self
            .world
            .build(&mut self.redeal, root, seat, world_seed(cx.seed, 0))
        {
            Ok(dec) => dec,
            Err(why) => {
                count_refusal(out, why);
                self.world.copy(root);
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
        out.choice = out.base;
        // A declaration's later decision is played by the macro a driver
        // chose at its first one, never searched again.
        if declaration(&root.dec) && !walk::searched(&root.dec, root.prev) {
            return None;
        }
        let rc = if declaration(&root.dec) {
            macro_candidates(&self.world.g, &root.dec, seat, root.codes, out.base, cap)
        } else {
            candidates(
                &self.world.g,
                &root.dec,
                seat,
                root.codes,
                out.base,
                cap,
                cfg.edge_state,
            )
        };
        out.raw_keyed += u32::from(rc.raw);
        out.cut += u32::from(rc.cut);
        out.root_n = rc.n;
        for (k, c) in out.root_keys.iter_mut().zip(rc.as_slice()) {
            *k = c.key;
        }
        out.variant = rc.c[0].variant;
        (rc.n >= 2).then_some(rc)
    }

    /// The root edge with the most visits, ties to candidate order; the base
    /// answer after a stop or with nothing scored.
    fn choose(&self, r0: u32, rc: &Cands, out: &mut Outcome) {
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
            if best.is_none_or(|(b, _)| n > b) {
                best = Some((n, i));
            }
        }
        match best {
            Some((n, i)) if n > 0 && !out.stopped && out.scored > 0 => {
                out.choice = rc.c[i].code;
                out.variant = rc.c[i].variant;
            }
            _ => {
                out.choice = out.base;
                out.variant = rc.c[0].variant;
                out.stopped = true;
            }
        }
    }

    /// One simulation from the root of a built world: `true` when a leaf was
    /// backed up.
    fn simulate(
        &mut self,
        root_codes: &[u32],
        r0: u32,
        dec0: Decision,
        rc: &Cands,
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> bool {
        let mut pt = Point {
            codes: [0u32; CODES],
            n: root_codes.len(),
            cands: *rc,
        };
        pt.codes[..pt.n].copy_from_slice(root_codes);
        let (mut node, mut dec) = (r0, dec0);
        let mut trail = Trail::EMPTY;
        loop {
            let mut avail = [0u32; MAX_CANDIDATES];
            let n_cand = usize::from(pt.cands.n);
            let pass = self.offered(node, n_cand, sim, out);
            let (a, cut) = self
                .tree
                .visit(node, pt.cands.keys().take(pass), sim.cap, &mut avail);
            out.cut += cut;
            let Some(e) = self.tree.select(node, &avail[..a]) else {
                return false;
            };
            let Some(&cand) = pt.cands.find(self.tree.edge(e).key) else {
                return false;
            };
            let replay = self.tree.edge(e).child != NONE;
            let Some((o, steps)) = self.play(&dec, &pt.codes[..pt.n], cand, sim, out) else {
                return false;
            };
            if replay {
                out.replayed += u64::from(steps);
            }
            let Some(at) = self.advance(o, sim, out, &mut pt) else {
                return false;
            };
            let (rs, rk) = match at {
                At::Searched(d) => (d.answerer, d.kind as u8),
                At::Over => (NO_SEAT, KIND_OVER),
                At::Capped => {
                    out.capped += 1;
                    (NO_SEAT, KIND_CAPPED)
                }
                At::Stalled => return false,
            };
            // The world's next point: the edge's child, or the node the table
            // already holds for the same position (a transposition).
            let mut child = self.tree.edge(e).child;
            let mut key = None;
            if child == NONE {
                match self.transposed(e, (rs, rk), &trail, sim, out) {
                    Transposed::Cycle => {
                        // The position is above us on this path: the world is
                        // looping, so the simulation ends where it stands.
                        let v = self.leaf();
                        self.end(&mut trail, (node, e), None, &v);
                        return true;
                    }
                    Transposed::Linked(h) => child = h,
                    Transposed::Miss(k) => key = Some(k),
                    Transposed::Off => {}
                }
            }
            if child == NONE {
                let v = self.leaf_at(at, sim, out);
                match self.tree.add(rs, rk, node, e) {
                    Some(c) => {
                        out.max_depth = out.max_depth.max(u32::from(self.tree.node(c).depth));
                        if let Some(k) = key
                            && let Some(tt) = self.tt.as_mut()
                            && !tt.insert(k, c)
                        {
                            out.tt_full += 1;
                        }
                        self.end(&mut trail, (node, e), Some(c), &v);
                    }
                    None => self.end(&mut trail, (node, e), None, &v),
                }
                return true;
            }
            // The child this world's reached point belongs in: with siblings on,
            // the one with the reached `(seat, kind)`; otherwise the edge's
            // first child, which must match.
            let hit = if sim.cfg.diverge_siblings {
                self.tree.child_for(e, rs, rk)
            } else {
                let cn = *self.tree.node(child);
                ((cn.seat, cn.kind) == (rs, rk)).then_some(child)
            };
            let Some(c) = hit else {
                self.diverged(at, (rs, rk), (node, e), &mut trail, sim, out);
                return true;
            };
            if self.tree.node(c).leaf() {
                let v = self.leaf();
                self.end(&mut trail, (node, e), Some(c), &v);
                return true;
            }
            let At::Searched(d) = at else {
                return false;
            };
            if trail.n == PATH_CAP {
                // A path at the cap: the node the world stands on is the leaf.
                let v = self.leaf();
                self.tree.backup_path(&trail.at[..trail.n], Some(node), &v);
                return true;
            }
            trail.at[trail.n] = (node, e);
            trail.n += 1;
            (node, dec) = (c, d);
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
        let key = tt.key(&self.world.g, sim.searching);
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
        at: At,
        rs: (u8, u8),
        (node, e): (u32, u32),
        trail: &mut Trail,
        sim: &mut Sim,
        out: &mut Outcome,
    ) {
        out.diverged += 1;
        let v = self.leaf_at(at, sim, out);
        let leaf = sim
            .cfg
            .diverge_siblings
            .then(|| self.tree.add(rs.0, rs.1, node, e))
            .flatten();
        if let Some(c) = leaf {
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

    /// Walks from `o` to the next searched point of any seat with two or more
    /// candidates (applying single-candidate points on the way), the game's
    /// end, or the cap; leaves that point's list in `codes` and its
    /// candidates in `cands`. `None` on a stall.
    fn advance(
        &mut self,
        mut o: Step,
        sim: &mut Sim,
        out: &mut Outcome,
        pt: &mut Point,
    ) -> Option<At> {
        loop {
            let wcfg = WalkCfg {
                stop_at: ALL_SEATS,
                cap: sim.cfg.walk_cap.saturating_sub(sim.spent),
            };
            let r = walk::walk(
                &mut self.world,
                &mut self.pols,
                self.program,
                &sim.cx,
                sim.j,
                o,
                &wcfg,
            );
            sim.spent += r.tallies.decisions;
            out.decisions += u64::from(r.tallies.decisions);
            out.turns += u64::from(r.tallies.turns);
            let At::Searched(d) = r.at else {
                return Some(r.at);
            };
            pt.n = walk::list_codes(
                &mut self.world.g,
                &mut self.world.d,
                &mut self.world.x,
                self.program,
                &d,
                &mut pt.codes,
            );
            pt.cands = self.point(&d, &pt.codes[..pt.n], sim);
            out.raw_keyed += u32::from(pt.cands.raw);
            out.cut += u32::from(pt.cands.cut);
            match pt.cands.n {
                0 => return None,
                1 => {
                    let c = pt.cands.c[0];
                    o = self.play(&d, &pt.codes[..pt.n], c, sim, out)?.0;
                }
                _ => return Some(r.at),
            }
        }
    }

    /// The candidates at a searched point of this world: the base answer is
    /// asked of a probe clone of the acting seat's policy.
    fn point(&mut self, dec: &Decision, codes: &[u32], sim: &Sim) -> Cands {
        let (searching, cap, state) = (sim.searching, sim.cap, sim.cfg.edge_state);
        let s = usize::from(dec.answerer);
        self.probe.clone_from(&self.pols[s]);
        let pcx = self.pcx(dec.answerer, sim.seed, sim.ord);
        let base = walk::ask(
            &mut self.world,
            self.program,
            &mut self.probe,
            dec,
            codes,
            &pcx,
        );
        if declaration(dec) {
            macro_candidates(&self.world.g, dec, searching, codes, base, cap)
        } else {
            candidates(&self.world.g, dec, searching, codes, base, cap, state)
        }
    }

    /// Applies `c` at `dec`: one code, or every step of a macro until the
    /// declaration ends. Returns the outcome after it and the decisions
    /// applied; `None` on an apply error.
    fn play(
        &mut self,
        dec: &Decision,
        codes: &[u32],
        c: Cand,
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> Option<(Step, u32)> {
        let Some(v) = c.variant else {
            let o = self.apply(dec, c.code)?;
            sim.ord += 1;
            return Some((o, 1));
        };
        let mut buf = [0u32; CODES];
        let mut n = codes.len();
        buf[..n].copy_from_slice(codes);
        let (mut d, mut steps, mut failed) = (*dec, 0u32, false);
        loop {
            let mut idx = if v == Variant::Base || failed {
                NO_STEP
            } else if steps == 0 {
                c.code
            } else {
                macro_step(v, &self.world.g, &d, &buf[..n], NO_STEP)
            };
            if idx == NO_STEP {
                if v != Variant::Base && !failed {
                    failed = true;
                    out.macro_failed += 1;
                }
                let pcx = self.pcx(d.answerer, sim.seed, sim.ord);
                idx = walk::ask(
                    &mut self.world,
                    self.program,
                    &mut self.pols[usize::from(d.answerer)],
                    &d,
                    &buf[..n],
                    &pcx,
                );
            }
            let o = self.apply(&d, idx)?;
            steps += 1;
            sim.ord += 1;
            match o {
                Step::Decision(nd)
                    if (nd.kind, nd.answerer, nd.frame) == (d.kind, d.answerer, d.frame) =>
                {
                    if steps > sim.cfg.walk_cap.max(CODES as u32) {
                        return None;
                    }
                    d = nd;
                    n = walk::list_codes(
                        &mut self.world.g,
                        &mut self.world.d,
                        &mut self.world.x,
                        self.program,
                        &d,
                        &mut buf,
                    );
                }
                _ => return Some((o, steps)),
            }
        }
    }

    /// `apply` of code index `ans` at `dec` in the world.
    fn apply(&mut self, dec: &Decision, ans: u16) -> Option<Step> {
        walk::answer(
            &mut self.world.g,
            &mut self.world.d,
            &mut self.world.x,
            self.program,
            dec.tag,
            ans,
        )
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
            p.clone_from(&self.pol);
            p.reset(seed, s as u8);
        }
    }
}

fn count_refusal(out: &mut Outcome, why: Refuse) {
    match why {
        Refuse::Mark => out.refused_mark += 1,
        Refuse::List => out.refused_list += 1,
    }
}
