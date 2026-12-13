//! `gx-search::tree::select::sim`: one simulation — descend the tree by PUCT,
//! play the chosen edge (a code, a declaration's macro, or a cast's payment
//! plan), and walk to the next searched point of any seat.
//!
//! Split out of `select.rs` (the file-length cap): the loop, the point it
//! stands on, and the two macro players.

use gx_core::control::{Decision, Outcome as Step};
use gx_core::legal::operand::{Action, decode};
use gx_policy::Policy;

use crate::sim::walk::{self, At, WalkCfg};
use crate::sim::world::World;
use crate::sim::{CODES, Config, Leaf, MAX_CANDIDATES, Root};
use crate::tree::Outcome;
use crate::tree::key::{Cand, Cands, EdgeKey, candidates_in, sole};
use crate::tree::macros::{
    NO_STEP, Variant, declaration, macro_candidates_for, macro_step, needs_base,
};
use crate::tree::node::{KIND_CAPPED, KIND_OVER, NO_SEAT, NONE};
use crate::tree::pay::{self, Ask, Buf, Plan, Plans};
use crate::tree::rank::{self, Ranker};
use crate::tree::scored::Held;

use super::prior;
use super::resume::{NO_SNAP, ROOT};
use super::{PATH_CAP, RootPoint, Searcher, Sim, Trail, Transposed};

/// A searched point reached in the world: its legal list, candidates and the
/// payment plans its lead cast's edges stand for.
struct Point<'c> {
    codes: &'c mut [u32; CODES],
    n: usize,
    cands: Cands,
    /// The alternative plans computed at this point, in edge order.
    plans: Plans,
    /// The plan of the chosen edge (when it is a plan edge), as its `[u16
    /// slots; 24]` set: the sources to tap and the ability each activates.
    plan: Plan,
    /// How many of `plan.src` are set.
    plan_len: u8,
}

impl Point<'_> {
    /// The plan of the candidate at `key` in this world: its plan when the
    /// candidate is a plan edge and the plan's signature is listed here.
    fn chosen(&mut self, cand: Cand, key: EdgeKey) -> Option<Plan> {
        self.plan = Plan::default();
        self.plan_len = 0;
        if cand.variant != Some(Variant::Plan) {
            return None;
        }
        let p = *self.plans.get(key.state())?;
        self.plan = p;
        self.plan_len = p.n;
        (p.n > 0).then_some(p)
    }
}

/// Where a simulation goes once it has played its edge.
enum Next {
    /// Descend into this child at this decision.
    Descend(u32, Decision),
    /// The simulation ended and its leaf was credited.
    Ended,
    /// It stalled (an apply error): no leaf.
    Stalled,
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// One simulation from the root: `true` when a leaf was backed up.
    ///
    /// The world is built already unless the simulation `resumes` (a held
    /// world with `Config::node_cache` armed): then it descends through the
    /// snapshots its world saved without playing, and goes live (restores the
    /// deepest, or copies the held deal) at the first edge none of them
    /// covers. Live, it saves each point it reaches below a saved one.
    pub(super) fn simulate(
        &mut self,
        root: &Root<'_>,
        r0: u32,
        rp: &RootPoint,
        sim: &mut Sim,
        out: &mut Outcome,
        resumes: bool,
    ) -> bool {
        let mut codes = self
            .sim_codes
            .take()
            .unwrap_or_else(|| Box::new([0u32; CODES]));
        let ok = self.simulate_with(root, (r0, resumes), rp, sim, out, &mut codes);
        self.sim_codes = Some(codes);
        ok
    }

    fn simulate_with(
        &mut self,
        root: &Root<'_>,
        (r0, resumes): (u32, bool),
        rp: &RootPoint,
        sim: &mut Sim,
        out: &mut Outcome,
        codes: &mut [u32; CODES],
    ) -> bool {
        let mut pt = Point {
            codes,
            n: root.codes.len(),
            cands: rp.cands,
            plans: rp.plans,
            plan: Plan::default(),
            plan_len: 0,
        };
        pt.codes[..pt.n].copy_from_slice(root.codes);
        let (mut node, mut dec) = (r0, root.dec);
        let mut trail = Trail::EMPTY;
        // The snapshot the world stands at: its root until a point is saved,
        // `NO_SNAP` without resume or below a point the pool could not keep.
        let mut cur = if sim.resume { ROOT } else { NO_SNAP };
        let mut live = !resumes;
        loop {
            let mut avail = [0u32; MAX_CANDIDATES];
            let (keys, pass) = self.offered(node, &pt.cands, sim, out);
            let cap = sim.cap_for(self.tree.node(node).seat);
            let (a, cut) = self
                .tree
                .visit(node, keys[..pass].iter().copied(), cap, &mut avail);
            out.cut += cut;
            let Some(e) = self.tree.select(node, &avail[..a]) else {
                return false;
            };
            sim.points += 1;
            let key = self.tree.edge(e).key;
            let Some(&cand) = pt.cands.find(key) else {
                return false;
            };
            let plan = pt.chosen(cand, key);
            if !live {
                if let Some((s, c)) = self.resumable(e, cur, &trail, sim) {
                    // Today's `descend` would return `Descend(c, d)` here:
                    // take it from the snapshot without playing.
                    let snap = self.snaps.get(s);
                    let Some(d) = snap.dec else {
                        return false;
                    };
                    trail.at[trail.n] = (node, e);
                    trail.n += 1;
                    (node, dec, cur) = (c, d, s);
                    pt.n = snap.n;
                    pt.codes[..pt.n].copy_from_slice(&snap.codes[..snap.n]);
                    (pt.cands, pt.plans) = (snap.cands, snap.plans);
                    (sim.ord, sim.spent) = (snap.ord, snap.spent);
                    out.resumed += 1;
                    continue;
                }
                if !self.go_live(root, cur, sim, out) {
                    return false;
                }
                live = true;
            }
            let replay = self.tree.edge(e).child != NONE;
            let Some((o, steps)) =
                self.play(&dec, &pt.codes[..pt.n], cand, plan.as_ref(), sim, out)
            else {
                return false;
            };
            if replay {
                out.replayed += u64::from(steps);
            }
            let Some(at) = self.advance(o, sim, out, &mut pt) else {
                return false;
            };
            // Only snapshot revisited internal edges (`replay`): 1-visit leaves
            // never waste a 220 KB fork copy or burn a world's quota.
            if replay
                && cur != NO_SNAP
                && let At::Searched(d) = at
            {
                cur = self.save_point((cur, e), d, &pt, sim, out);
            }
            let here = (&pt.codes[..pt.n], &pt.cands);
            match self.descend((node, e), at, here, &mut trail, sim, out) {
                Next::Descend(c, d) => (node, dec) = (c, d),
                Next::Ended => return true,
                Next::Stalled => return false,
            }
        }
    }

    /// The snapshot played from `cur` by edge `e` in this world, and the child
    /// it stands for, when today's `descend` would descend into that child
    /// from it: the edge has a child, the snapshot's `(seat, kind)` finds it
    /// (the first child must match with siblings off), it is not a leaf, and
    /// the path is below the cap. Every other case reads the world.
    fn resumable(&self, e: u32, cur: u16, trail: &Trail, sim: &Sim) -> Option<(u16, u32)> {
        let s = self.snaps.find(sim.world.0, cur, e)?;
        let d = self.snaps.get(s).dec?;
        let child = self.tree.edge(e).child;
        if child == NONE || trail.n == PATH_CAP {
            return None;
        }
        let (rs, rk) = (d.answerer, d.kind as u8);
        let c = if sim.cfg.diverge_siblings {
            self.tree.child_for(e, rs, rk)?
        } else {
            let cn = self.tree.node(child);
            ((cn.seat, cn.kind) == (rs, rk)).then_some(child)?
        };
        (!self.tree.node(c).leaf()).then_some((s, c))
    }

    /// Puts the world where snapshot `cur` stands: the held deal copied and
    /// the policies reset at the root, else the snapshot restored (the
    /// counters were taken from it on the way down). `false` if the held
    /// deal could not be copied.
    fn go_live(&mut self, root: &Root<'_>, cur: u16, sim: &Sim, out: &mut Outcome) -> bool {
        if cur == ROOT {
            out.root_starts += 1;
            self.reset(sim.seed);
            return self
                .world
                .build(
                    &mut self.redeal,
                    &self.seat_root,
                    root,
                    sim.searching,
                    sim.world.1,
                )
                .is_ok();
        }
        self.snaps.restore(cur, &mut self.world, &mut self.pols);
        out.restores += 1;
        true
    }

    /// Saves the point this simulation reached from `parent` by edge `e`,
    /// unless its world has it already: the snapshot it now stands at, or
    /// `NO_SNAP` when the pool is full.
    fn save_point(
        &mut self,
        (parent, e): (u16, u32),
        d: Decision,
        pt: &Point<'_>,
        sim: &Sim,
        out: &mut Outcome,
    ) -> u16 {
        let w = sim.world.0;
        if let Some(s) = self.snaps.find(w, parent, e) {
            return s;
        }
        match self.snaps.save(
            (w, parent, e),
            &self.world,
            &self.pols,
            (d, &pt.codes[..pt.n], &pt.cands, &pt.plans),
            (sim.ord, sim.spent),
            |e| self.tree.edge(e).n,
        ) {
            Some((s, replaced)) => {
                out.snapshots += 1;
                out.slots_replaced += u32::from(replaced);
                s
            }
            None => {
                out.resume_full += 1;
                NO_SNAP
            }
        }
    }

    /// Where the played edge leads: the child this world's reached point
    /// belongs in (adding it, or linking a transposition, when there is none),
    /// or the simulation's end with its leaf credited.
    fn descend(
        &mut self,
        (node, e): (u32, u32),
        at: At,
        here: (&[u32], &Cands),
        trail: &mut Trail,
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> Next {
        let (rs, rk) = match at {
            At::Searched(d) => (d.answerer, d.kind as u8),
            At::Over => (NO_SEAT, KIND_OVER),
            At::Capped => {
                out.capped += 1;
                (NO_SEAT, KIND_CAPPED)
            }
            At::Stalled => return Next::Stalled,
        };
        // The world's next point: the edge's child, or the node the table
        // already holds for the same position (a transposition).
        let mut child = self.tree.edge(e).child;
        let mut key = None;
        if child == NONE {
            match self.transposed(e, (rs, rk), &*trail, sim, out) {
                Transposed::Cycle => {
                    // The position is above us on this path: the world is
                    // looping, so the simulation ends where it stands.
                    let v = self.leaf(sim);
                    self.end(trail, (node, e), None, &v);
                    return Next::Ended;
                }
                Transposed::Linked(h) => child = h,
                Transposed::Miss(k) => key = Some(k),
                Transposed::Off => {}
            }
        }
        if child == NONE {
            let (v, prior) = self.leaf_prior(at, here, sim, out);
            match self.tree.add(rs, rk, node, e) {
                Some(c) => {
                    self.seed(c, prior.as_ref(), out);
                    out.max_depth = out.max_depth.max(u32::from(self.tree.node(c).depth));
                    if let Some(k) = key
                        && let Some(tt) = self.tt.as_mut()
                        && !tt.insert(k, c)
                    {
                        out.tt_full += 1;
                    }
                    self.end(trail, (node, e), Some(c), &v);
                }
                None => self.end(trail, (node, e), None, &v),
            }
            return Next::Ended;
        }
        // The child this world's reached point belongs in: with siblings on,
        // the one with the reached `(seat, kind)`; otherwise the edge's first
        // child, which must match.
        let hit = if sim.cfg.diverge_siblings {
            self.tree.child_for(e, rs, rk)
        } else {
            let cn = *self.tree.node(child);
            ((cn.seat, cn.kind) == (rs, rk)).then_some(child)
        };
        let Some(c) = hit else {
            self.diverged((at, (rs, rk)), here, (node, e), trail, sim, out);
            return Next::Ended;
        };
        if self.tree.node(c).leaf() {
            let v = self.leaf(sim);
            self.end(trail, (node, e), Some(c), &v);
            return Next::Ended;
        }
        let At::Searched(d) = at else {
            return Next::Stalled;
        };
        if trail.n == PATH_CAP {
            // A path at the cap: the node the world stands on is the leaf.
            let v = self.leaf(sim);
            self.tree.backup_path(&trail.at[..trail.n], Some(node), &v);
            return Next::Ended;
        }
        trail.at[trail.n] = (node, e);
        trail.n += 1;
        Next::Descend(c, d)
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
        pt: &mut Point<'_>,
    ) -> Option<At> {
        loop {
            let stop_at = sim.stop_at;
            let wcfg = WalkCfg {
                stop_at,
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
                pt.codes,
            );
            let reads = self.eval.evals();
            let (cands, plans, base) = self.point(&d, &pt.codes[..pt.n], sim);
            out.net_reads += (self.eval.evals() - reads) as u32;
            pt.cands = cands;
            pt.plans = plans;
            pt.plan = Plan::default();
            pt.plan_len = 0;
            out.raw_keyed += u32::from(pt.cands.raw);
            out.cut += u32::from(pt.cands.cut);
            match pt.cands.n {
                0 => return None,
                1 => {
                    let c = pt.cands.c[0];
                    o = self.play(&d, &pt.codes[..pt.n], c, None, sim, out)?.0;
                }
                _ if sim.cfg.skip_pass
                    && walk::skippable(&mut self.world.g, &d, &pt.codes[..pt.n], base) =>
                {
                    // The base passes in a window this arm does not search:
                    // play it as a single-candidate point, not a node.
                    out.skipped += 1;
                    let c = pt.cands.c[0];
                    o = self.play(&d, &pt.codes[..pt.n], c, None, sim, out)?.0;
                }
                _ if sim.cfg.land_first && walk::land_first(&d, &pt.codes[..pt.n], base) => {
                    // The base plays a land: played as a single-candidate
                    // point, as at the root (`land_first`).
                    out.lands_first += 1;
                    let c = pt.cands.c[0];
                    o = self.play(&d, &pt.codes[..pt.n], c, None, sim, out)?.0;
                }
                _ => return Some(r.at),
            }
        }
    }

    /// The candidates at a searched point of this world, and the base answer
    /// (asked of a probe clone of the acting seat's policy). An opponent's
    /// point keeps at most `opponent_limit` of them.
    ///
    /// A point that is not a declaration and whose list has one code that is
    /// not a priority mana ability has that code as its only candidate
    /// whatever the base answers ([`sole`]), and the probe is thrown away
    /// after the ask, so that point asks nothing: it makes only the `chars`
    /// pull the ask would have made, and stands its one code in for the
    /// base. Payment plans and `skip_pass` read the base, so with either on
    /// every point asks.
    ///
    /// With `drop_in_force` the candidates after the base answer that repeat
    /// an effect already in force are dropped ([`super::super::in_force`]):
    /// the point is a function of the world's state, so every visit to a node
    /// drops the same ones and no edge a visit made is orphaned.
    fn point(&mut self, dec: &Decision, codes: &[u32], sim: &Sim) -> (Cands, Plans, u16) {
        let mut r = self.point_all(dec, codes, sim);
        if sim.cfg.drop_in_force && !declaration(dec) {
            super::super::in_force::drop_in_force(&self.world.g, self.program, codes, &mut r.0);
        }
        r
    }

    fn point_all(&mut self, dec: &Decision, codes: &[u32], sim: &Sim) -> (Cands, Plans, u16) {
        let (searching, cap, state) =
            (sim.searching, sim.cap_for(dec.answerer), sim.cfg.edge_state);
        let s = usize::from(dec.answerer);
        if !declaration(dec)
            && sim.cfg.payment_plans <= 1
            && !sim.cfg.skip_pass
            && let Some(one) = sole(codes)
        {
            let World { g, d, x, .. } = &mut self.world;
            let order = sim.cfg.cand_order;
            let ranked = rank::pull(order, dec, g, d, self.program, x);
            if !ranked && self.pols[s].info().needs_chars {
                let _ = gx_view::chars::pull(&**g, &mut **d, &self.program, &mut **x);
            }
            let ask = Ask {
                dec,
                searching,
                codes,
                base: one,
                cap,
                edge_state: state,
            };
            let r = ranked.then(|| Ranker::new(order, dec, d)).flatten();
            return (candidates_in(g, &ask, r.as_ref()), Plans::default(), one);
        }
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
            return (
                self.decl_cands(dec, codes, (searching, base), (cap, &sim.cfg)),
                Plans::default(),
                base,
            );
        }
        let ask = Ask {
            dec,
            searching,
            codes,
            base,
            cap,
            edge_state: state,
        };
        let max = sim.cfg.payment_plans;
        let order = sim.cfg.cand_order;
        let heads = dec.answerer == searching
            && self.eval.reads_net()
            && sim.cfg.leaf == Leaf::Mix
            && self.oracle.is_none();
        let read = prior::net_read(
            &mut self.eval,
            &mut self.world,
            self.program,
            &ask,
            &sim.cfg,
            heads,
        );
        let net = read.map(|(l, _)| Ranker::scored(l));
        let World { g, d, x, .. } = &mut self.world;
        let mut buf = Buf { g, d, x };
        let (mut c, p) = if max > 1 {
            pay::planned(&mut buf, self.program, &ask, &sim.cfg, net.as_ref())
        } else {
            let ranked = rank::pull(order, dec, &*buf.g, &mut *buf.d, self.program, &mut *buf.x);
            let own = ranked.then(|| Ranker::new(order, dec, &*buf.d)).flatten();
            let c = candidates_in(&*buf.g, &ask, net.as_ref().or(own.as_ref()));
            (c, Plans::default())
        };
        if let Some((l, h)) = read {
            c.held = Held::of(c.as_slice(), l, h);
        }
        (c, p, base)
    }

    /// Applies `c` at `dec`: one code, a declaration's macro, or a cast's
    /// payment plan (its sources at priority, then the cast). Returns the
    /// outcome after it and the decisions applied; `None` on an apply error.
    fn play(
        &mut self,
        dec: &Decision,
        codes: &[u32],
        c: Cand,
        plan: Option<&Plan>,
        sim: &mut Sim,
        out: &mut Outcome,
    ) -> Option<(Step, u32)> {
        let Some(v) = c.variant else {
            let o = self.apply(dec, c.code)?;
            sim.ord += 1;
            return Some((o, 1));
        };
        let mut buf = self
            .play_codes
            .take()
            .unwrap_or_else(|| Box::new([0u32; CODES]));
        let res = self.play_variant((dec, codes), (c, v), plan, (sim, out), &mut buf);
        self.play_codes = Some(buf);
        res
    }

    fn play_variant(
        &mut self,
        (dec, codes): (&Decision, &[u32]),
        (c, v): (Cand, Variant),
        plan: Option<&Plan>,
        (sim, out): (&mut Sim, &mut Outcome),
        buf: &mut [u32; CODES],
    ) -> Option<(Step, u32)> {
        let mut n = codes.len();
        buf[..n].copy_from_slice(codes);
        let (mut d, mut steps, mut failed, mut counted) = (*dec, 0u32, false, false);
        loop {
            let mut idx = if v == Variant::Base || failed {
                NO_STEP
            } else if v == Variant::Plan {
                self.plan_idx(plan, (&buf[..n], &d), &mut counted, out)
            } else if steps == 0 {
                c.code
            } else {
                let (step, missed) = self.later_step(v, &d, &buf[..n], sim);
                if missed && !failed {
                    failed = true;
                    out.macro_failed += 1;
                }
                step
            };
            if idx == NO_STEP {
                if v != Variant::Base && !failed {
                    failed = true;
                    out.macro_failed += 1;
                }
                idx = self.ask_base(&d, &buf[..n], sim);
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
                        buf,
                    );
                }
                _ => return Some((o, steps)),
            }
        }
    }

    /// The code index the payment plan plays next at `d` ([`NO_STEP`] when it
    /// has none). The plan's sources are all tapped and the cast is next: its
    /// pool either covers the plan's total (a surplus floats, CR 500.4) or the
    /// rule pays the rest; counted once.
    fn plan_idx(
        &mut self,
        plan: Option<&Plan>,
        (codes, d): (&[u32], &Decision),
        counted: &mut bool,
        out: &mut Outcome,
    ) -> u16 {
        let step = plan.and_then(|p| pay::plan_step(&mut self.world.g, codes, p));
        if let Some(p) = plan
            && !*counted
            && step.is_some_and(|i| matches!(decode(codes[usize::from(i)]), Action::Cast { .. }))
        {
            *counted = true;
            pay::count_pool(&mut self.world.g, d.answerer, p, out);
        }
        step.unwrap_or(NO_STEP)
    }

    /// The macro candidates of a declaration's first decision.
    pub(super) fn decl_cands(
        &self,
        dec: &Decision,
        codes: &[u32],
        (searching, base): (u8, u16),
        (cap, cfg): (usize, &Config),
    ) -> Cands {
        let focus = cfg.attack_focus;
        macro_candidates_for(&self.world.g, dec, codes, (searching, base), (cap, focus))
    }

    /// The code index variant `v` plays at a later decision of its
    /// declaration, and whether it had no legal step there (the base answers
    /// instead). A variant that reads the base asks it once a step, and its
    /// own fallback is that answer, never a failure.
    fn later_step(&mut self, v: Variant, d: &Decision, codes: &[u32], sim: &Sim) -> (u16, bool) {
        if needs_base(v) {
            let base = self.ask_base(d, codes, sim);
            let step = macro_step(v, &self.world.g, d, codes, base);
            return (if step == NO_STEP { base } else { step }, false);
        }
        let step = macro_step(v, &self.world.g, d, codes, NO_STEP);
        if step != NO_STEP {
            return (step, false);
        }
        (self.ask_base(d, codes, sim), true)
    }

    /// The acting seat's walk policy's answer at `d`.
    fn ask_base(&mut self, d: &Decision, codes: &[u32], sim: &Sim) -> u16 {
        let pcx = self.pcx(d.answerer, sim.seed, sim.ord);
        let pol = &mut self.pols[usize::from(d.answerer)];
        walk::ask(&mut self.world, self.program, pol, d, codes, &pcx)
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
}
