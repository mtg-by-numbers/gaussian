//! `gx-search::tree::select::sim`: one simulation — descend the tree by PUCT,
//! play the chosen edge (a code or a declaration's macro), and walk to the
//! next searched point of any seat.
//!
//! Split out of `select.rs` (the file-length cap): the loop, the point it
//! stands on, and the macro player.

use gx_core::control::{Decision, Outcome as Step};
use gx_policy::Policy;

use crate::sim::walk::{self, At, WalkCfg};
use crate::sim::{CODES, MAX_CANDIDATES};
use crate::tree::Outcome;
use crate::tree::key::{Cand, Cands, candidates};
use crate::tree::macros::{NO_STEP, Variant, declaration, macro_candidates, macro_step};
use crate::tree::node::{KIND_CAPPED, KIND_OVER, NO_SEAT, NONE};

use super::{ALL_SEATS, PATH_CAP, Searcher, Sim, Trail, Transposed};

/// A searched point reached in the world: its legal list and candidates.
struct Point {
    codes: [u32; CODES],
    n: usize,
    cands: Cands,
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// One simulation from the root of a built world: `true` when a leaf was
    /// backed up.
    pub(super) fn simulate(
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
}
