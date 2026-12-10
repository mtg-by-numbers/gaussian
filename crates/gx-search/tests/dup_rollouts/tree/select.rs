//! The tree searcher, compiled into the duplicate-rollout measure.
//!
//! Everything below this header is `crates/gx-search/src/tree/select.rs`
//! verbatim: `Searcher`'s slabs, its world and the point where a simulation
//! reads its leaf are private to this module, so a recorder can only live
//! beside them. `include!` cannot do it (the crate's sources open with `//!`
//! module docs, which cannot be spliced after an item), hence the copy.
//!
//! [`Searcher::run_rec`], appended at the foot of the file, is `run`'s loop
//! with a recorder at every scored simulation. The measurement compares its
//! `Outcome` with the library searcher's on every root and walk cap
//! (`super::super::assert_tree_faithful`), so this copy cannot drift unseen: a loop
//! that walked, selected or scored differently would not match.

use gx_core::control::{Decision, Outcome as Step};
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Heuristic, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::super::determinise::{Redeal, world_seed};
use super::super::seat::root::{Lists, SeatRoot};
use super::super::sim::walk::{self, At, WalkCfg};
use super::super::sim::world::{Refuse, World};
use super::super::sim::{
    CODES, Config, MAX_CANDIDATES, Root, SEATS, SearchCtx, Settle, Stop, leaf, width, world_index,
};

use super::Outcome;
use super::key::{Cand, Cands, candidates};
use super::macros::{NO_STEP, Variant, declaration, macro_candidates, macro_step};
use super::node::{KIND_CAPPED, KIND_OVER, NO_SEAT, NONE, Tree};

/// Every seat's searched points stop the tree's walks (D2 (c)).
const ALL_SEATS: u8 = ((1u16 << SEATS) - 1) as u8;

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
    /// Tree edges played from the root (the crate's `select/depth.rs`).
    points: u32,
}

/// A searched point reached in the world: its legal list and candidates.
struct Point {
    codes: [u32; CODES],
    n: usize,
    cands: Cands,
}

/// The tree searcher: the world buffers, the world maker, one policy clone
/// per seat and a probe, and the tree's slabs.
pub struct Searcher<'a, P = Heuristic> {
    pol: P,
    pols: [P; SEATS],
    probe: P,
    world: World,
    redeal: Redeal,
    seat_root: SeatRoot,
    tree: Tree,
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
            seat_root: SeatRoot::new(),
            tree: Tree::new(),
            program,
        }
    }

    /// The tree of the last run.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Searches `root`. Allocates only when the slabs held are smaller than
    /// `cfg.sims` needs (inside `alloc_scope!(search.node)`); reads no clock.
    pub fn run(
        &mut self,
        root: &Root<'_>,
        cx: &SearchCtx,
        cfg: &Config,
        stop: &mut impl Stop,
    ) -> Outcome {
        let mut out = Outcome::default();
        let seat = root.answerer();
        if usize::from(seat) >= SEATS || root.codes.len() <= 1 {
            return out;
        }
        let x = &mut self.world.x;
        let _ = self
            .seat_root
            .of((root.g, root.d), seat, Lists::Exact, &self.program, x);
        self.tree.reserve(cfg.sims);
        let Some(rc) = self.root_point(root, cx, cfg, &mut out) else {
            return out;
        };
        out.searched = true;
        let Some(r0) = self.tree.add(seat, root.dec.kind as u8, NONE, NONE) else {
            return out;
        };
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
            let dec = match self.deal(root, seat, ws) {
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
                points: 0,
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

    /// `World::build` from this search's seat root.
    fn deal(&mut self, root: &Root<'_>, seat: u8, ws: u64) -> Result<Decision, Refuse> {
        let sr = &self.seat_root;
        self.world.build(&mut self.redeal, sr, root, seat, ws)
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
        let dec0 = match self.deal(root, seat, world_seed(cx.seed, 0)) {
            Ok(dec) => dec,
            Err(why) => {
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
        let slots = out.root_keys.iter_mut().zip(out.root_codes.iter_mut());
        for ((k, code), c) in slots.zip(rc.as_slice()) {
            (*k, *code) = (c.key, c.code);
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
            out.root_q[i] = self.tree.q_of(r0, c.key);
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
        loop {
            let mut avail = [0u32; MAX_CANDIDATES];
            // Progressive widening: a node offers its first `width` candidates
            // only, the tail admitted as its visits grow. A key the widening
            // withheld is a cut, as one the node had no room for is.
            let w = width(
                self.tree.node(node).visits,
                sim.cfg.prior_top_k,
                sim.cfg.widen_visits,
                sim.cap,
            );
            let n_cand = usize::from(pt.cands.n);
            let pass = if w >= sim.cap { n_cand } else { w.min(n_cand) };
            let (a, cut) = self
                .tree
                .visit(node, pt.cands.keys().take(pass), sim.cap, &mut avail);
            out.cut += cut + (n_cand.min(sim.cap) - pass) as u32;
            let Some(e) = self.tree.select(node, &avail[..a]) else {
                return false;
            };
            sim.points += 1;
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
            let child = self.tree.edge(e).child;
            if child == NONE {
                let v = self.leaf_at(at, sim, out);
                match self.tree.add(rs, rk, node, e) {
                    Some(c) => {
                        out.max_depth = out.max_depth.max(u32::from(self.tree.node(c).depth));
                        self.tree.backup(c, &v);
                    }
                    None => self.tree.backup_edge(node, e, &v),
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
                out.diverged += 1;
                let v = self.leaf_at(at, sim, out);
                if sim.cfg.diverge_siblings {
                    // The world reached a different point than the edge's first
                    // child: give it a sibling child, so its value reaches the
                    // edge's Q instead of a visit the child never sees.
                    match self.tree.add(rs, rk, node, e) {
                        Some(c) => {
                            out.siblings += 1;
                            out.max_depth = out.max_depth.max(u32::from(self.tree.node(c).depth));
                            self.tree.backup(c, &v);
                        }
                        None => self.tree.backup_edge(node, e, &v),
                    }
                } else {
                    self.tree.backup_edge(node, e, &v);
                }
                return true;
            };
            if self.tree.node(c).leaf() {
                let v = self.leaf(sim.cfg.leaf);
                self.tree.backup(c, &v);
                return true;
            }
            let At::Searched(d) = at else {
                return false;
            };
            (node, dec) = (c, d);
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

    /// The leaf where the world stands. When the simulation reached a searched
    /// point and `cfg.leaf_settle` asks for it, the base policy answers on
    /// through the stack (or the turn) first: the node's `(seat, kind)` was
    /// decided before the settle, so only the value moves. A settle that
    /// stalls is scored where it stalled (`Outcome::settle_stalled`).
    fn leaf_at(&mut self, at: At, sim: &mut Sim, out: &mut Outcome) -> [i64; SEATS] {
        if let At::Searched(dec) = at
            && sim.cfg.leaf_settle != Settle::None
        {
            let cap = sim.cfg.walk_cap.saturating_sub(sim.spent);
            let r = walk::settle(
                &mut self.world,
                &mut self.pols,
                self.program,
                sim.seed,
                dec,
                sim.cfg.leaf_settle,
                cap,
            );
            sim.spent += r.tallies.decisions;
            out.decisions += u64::from(r.tallies.decisions);
            out.turns += u64::from(r.tallies.turns);
            out.settled += u64::from(r.tallies.decisions);
            match r.at {
                At::Capped => out.capped += 1,
                At::Stalled => out.settle_stalled += 1,
                _ => {}
            }
        }
        if !walk::stack_empty(&self.world) {
            out.leaf_stack += 1;
        }
        self.leaf(sim.cfg.leaf)
    }

    /// The leaf where the world stands.
    fn leaf(&mut self, kind: super::super::libsim::Leaf) -> [i64; SEATS] {
        leaf::value_with(
            &self.world.g,
            &mut self.world.d,
            self.program,
            &mut self.world.x,
            kind,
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

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// [`Searcher::run`] with `rec` called once per scored simulation: the
    /// root edge it took, the leaf's value vector and the leaf store's
    /// fingerprints. The statistics and the choice are `run`'s.
    ///
    /// The root edge is read back from the tree: a max-n backup adds one to
    /// the visit count of every edge on the path, so exactly one root edge's
    /// `n` is one more than it was before the simulation.
    pub fn run_rec(
        &mut self,
        root: &Root<'_>,
        cx: &SearchCtx,
        cfg: &Config,
        stop: &mut impl Stop,
        rec: &mut impl FnMut(super::super::Sample),
    ) -> Outcome {
        let mut out = Outcome::default();
        let seat = root.answerer();
        if usize::from(seat) >= SEATS || root.codes.len() <= 1 {
            return out;
        }
        let x = &mut self.world.x;
        let _ = self
            .seat_root
            .of((root.g, root.d), seat, Lists::Exact, &self.program, x);
        self.tree.reserve(cfg.sims);
        let Some(rc) = self.root_point(root, cx, cfg, &mut out) else {
            return out;
        };
        let start = mark(&mut *self.world.g);
        out.searched = true;
        let Some(r0) = self.tree.add(seat, root.dec.kind as u8, NONE, NONE) else {
            return out;
        };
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
            let dec = match self.deal(root, seat, ws) {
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
                points: 0,
            };
            let mut before = [None; MAX_CANDIDATES];
            let mut nb = 0;
            for e in self.tree.edges_of(r0) {
                let (k, n) = (self.tree.edge(e).key, self.tree.edge(e).n);
                before[nb] = Some((k.0, n));
                nb += 1;
            }
            if self.simulate(root.codes, r0, dec, &rc, &mut sim, &mut out) {
                out.scored += 1;
                count_leaf(start, mark(&mut *self.world.g), &sim, &mut out);
                let mut key = 0u64;
                for e in self.tree.edges_of(r0) {
                    let (k, n) = (self.tree.edge(e).key, self.tree.edge(e).n);
                    let was = before[..nb]
                        .iter()
                        .flatten()
                        .find(|(b, _)| *b == k.0)
                        .map_or(0, |(_, b)| *b);
                    if n == was + 1 {
                        key = k.0;
                        break;
                    }
                }
                let v = self.leaf(cfg.leaf);
                rec(super::super::sample(&mut self.world.g, key, v));
            } else {
                out.stalled += 1;
            }
        }
        self.choose(r0, &rc, &mut out);
        out
    }
}

/// The crate's `select/depth.rs`, restated: where the world stands in the
/// game (turn, active seat, seat count).
fn mark<G: EmitStore + ?Sized>(g: &mut G) -> (u32, u8, u32) {
    let r = EmitStore::regions(g);
    let n = usize::from(r.header.seat_fields[0]);
    let seats = if (1..=r.n).contains(&n) { n } else { r.n };
    (r.turn_plan.turn_no, r.turn_plan.active, seats as u32)
}

/// Bins a scored leaf as the crate's `Searcher::count_leaf` does.
fn count_leaf(start: (u32, u8, u32), leaf: (u32, u8, u32), sim: &Sim, out: &mut Outcome) {
    let p = out.leaf_points.len() - 1;
    out.leaf_points[(sim.points as usize).min(p)] += 1;
    let d = out.leaf_decisions.len() - 1;
    out.leaf_decisions[((sim.ord - 1 + sim.spent) as usize).min(d)] += 1;
    let on = leaf.0.saturating_sub(start.0);
    out.next_turn += u32::from(on > 0 && (leaf.1 == sim.searching || on >= start.2));
}
