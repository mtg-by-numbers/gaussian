//! The search loop's own pieces, compiled into the measurement.
//!
//! A strategy's buffers are private to their module: `World`'s store, its
//! `derived` and its `Scratch` are `pub(crate)`, and where a simulation's leaf
//! is read is inside `run`. A test outside the crate sees a run's `Outcome`
//! (sums, counts, a choice) but not one simulation's leaf, which is exactly
//! what the duplicate measure needs.
//!
//! So this module compiles `sim/walk.rs` and `sim/world.rs` unedited (the
//! pattern `crates/gx-bench/tests/revisit_rate.rs` uses for the sim) and
//! writes the flat strategy's loop out in [`Flat`]: `run`'s loop with a
//! recorder where it reads the leaf. A `run` cannot be extended in place — the
//! crate's sources begin with `//!` module docs, which `include!` cannot splice
//! after an item — so the loop is written here, and every recorded run is
//! compared with the library searcher's `Outcome` (`super::assert_faithful`).
//! That comparison is what keeps the copy honest: a loop that walked a
//! different world, candidate or leaf would not produce the same statistics.
//!
//! `Root` is the other copy. Its fields are `pub(crate)`, and `sim.rs` cannot
//! be included (its `pub mod` list would pull in the real `flat`), so its
//! forty-odd lines — the constructor, the fields and the accessors — are
//! written out. `leaf`, `Config`, `Stop`, `SearchCtx`, `Redeal` and `St` are
//! the crate's own types, re-exported or imported below.

pub use gx_search::sim::{
    CODES, Config, MAX_CANDIDATES, Never, SEATS, SearchCtx, Settle, Stop, leaf, width, world_index,
};

use gx_core::control::{Decision, DecisionKind};
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Heuristic, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::Sample;
use super::determinise::{Dv, Redeal, St, world_seed};
use super::seat::root::{Lists, SeatRoot};

#[path = "../../src/sim/walk.rs"]
#[allow(dead_code)]
pub mod walk;
#[path = "../../src/sim/world.rs"]
#[allow(dead_code)]
pub mod world;

use walk::{At, WalkCfg};
use world::{Refuse, World};

/// The position a search plays from (`gx_search::sim::Root`): the root's
/// store, `derived` and program, the posed decision and its legal list.
pub struct Root<'a> {
    pub(crate) g: &'a St,
    pub(crate) d: &'a Dv,
    pub(crate) program: &'a dyn Program,
    pub(crate) dec: Decision,
    pub(crate) codes: &'a [u32],
    /// The decision answered just before this one, as `(kind, answerer,
    /// frame)`; `None` reads as a first decision.
    pub(crate) prev: Option<(DecisionKind, u8, u16)>,
}

#[allow(dead_code)]
impl<'a> Root<'a> {
    /// A root over a live position.
    pub fn new(
        g: &'a St,
        d: &'a Dv,
        program: &'a dyn Program,
        dec: Decision,
        codes: &'a [u32],
    ) -> Self {
        Self {
            g,
            d,
            program,
            dec,
            codes,
            prev: None,
        }
    }

    /// The same root, with the decision answered just before it.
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

/// The flat strategy: `gx-search`'s loop (`sim/flat.rs`'s `Searcher`) with a
/// recorder at the leaf.
pub struct Flat {
    pols: [Heuristic; SEATS],
    world: World,
    redeal: Redeal,
    seat_root: SeatRoot,
}

impl Default for Flat {
    fn default() -> Self {
        Self::new()
    }
}

impl Flat {
    /// The searcher, with its buffers allocated.
    pub fn new() -> Self {
        Self {
            pols: core::array::from_fn(|_| Heuristic::new()),
            world: World::new(),
            redeal: Redeal::new(),
            seat_root: SeatRoot::new(),
        }
    }

    /// `Searcher::run`: the candidate means, the choice and the counts, with
    /// `rec` called once per scored simulation — its candidate code, the
    /// leaf's value vector and the leaf store's fingerprints.
    pub fn run(
        &mut self,
        root: &Root<'_>,
        program: &dyn Program,
        cx: &SearchCtx,
        cfg: &Config,
        stop: &mut impl Stop,
        rec: &mut impl FnMut(Sample),
    ) -> super::libsim::flat::Outcome {
        let mut out = super::libsim::flat::Outcome::default();
        let seat = root.answerer();
        if usize::from(seat) >= SEATS || root.codes.len() <= 1 {
            return out;
        }
        let sr = &mut self.seat_root;
        let _ = sr.of(
            (root.g, root.d),
            seat,
            Lists::Exact,
            &program,
            &mut self.world.x,
        );
        let seed0 = seed::stream(cx.seed, tag::SIMULATION, 0);
        self.reset(seed0);
        let ws0 = world_seed(cx.seed, 0);
        match self
            .world
            .build(&mut self.redeal, &self.seat_root, root, seat, ws0)
        {
            Ok(dec) => out.base = self.answer(root, program, &dec, seat, seed0),
            Err(why) => {
                self.count(&mut out, why);
                self.world.copy(&self.seat_root);
                out.base = self.answer(root, program, &root.dec, seat, seed0);
            }
        }
        let cap = usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8));
        let mut cand = [0u16; MAX_CANDIDATES];
        cand[0] = out.base;
        let mut n_cand = 1;
        for i in 0..root.codes.len() {
            if n_cand >= cap {
                break;
            }
            if i as u16 == out.base {
                continue;
            }
            cand[n_cand] = i as u16;
            n_cand += 1;
        }
        out.cut = (root.codes.len() - n_cand) as u16;
        let walk_cfg = WalkCfg::at(seat, cfg.walk_cap);
        for j in 0..cfg.sims {
            if stop.stop(j) {
                out.stopped = true;
                break;
            }
            out.sims += 1;
            let c = (j as usize) % n_cand;
            let ws = world_seed(
                cx.seed,
                gx_search::sim::flat::world_for(j, n_cand as u32, cfg.worlds),
            );
            self.reset(seed::stream(cx.seed, tag::SIMULATION, j as u64));
            let dec = match self
                .world
                .build(&mut self.redeal, &self.seat_root, root, seat, ws)
            {
                Ok(dec) => dec,
                Err(why) => {
                    self.count(&mut out, why);
                    continue;
                }
            };
            let Some(o) = walk::answer(
                &mut self.world.g,
                &mut self.world.d,
                &mut self.world.x,
                program,
                dec.tag,
                cand[c],
            ) else {
                out.stalled += 1;
                continue;
            };
            let r = walk::walk(
                &mut self.world,
                &mut self.pols,
                program,
                cx,
                j,
                o,
                &walk_cfg,
            );
            let t = r.tallies;
            out.decisions += u64::from(t.decisions);
            out.turns += u64::from(t.turns);
            if !r.at.scored() {
                out.stalled += 1;
                continue;
            }
            if r.at == At::Capped {
                out.capped += 1;
            }
            if !walk::stack_empty(&self.world) {
                out.leaf_stack += 1;
            }
            let v = leaf::value_with(
                &self.world.g,
                &mut self.world.d,
                program,
                &mut self.world.x,
                cfg.leaf,
            );
            let key = u64::from(root.codes[usize::from(cand[c])]);
            rec(super::sample(&mut self.world.g, key, v));
            for (sum, x) in out.value[c].iter_mut().zip(v) {
                *sum += x;
            }
            out.scored[c] += 1;
        }
        match choice(&out, usize::from(seat)) {
            Some(c) if !out.stopped => out.choice = cand[c],
            _ => {
                out.choice = out.base;
                out.stopped = true;
            }
        }
        out
    }

    /// The base policy's answer at the root, asked in the world `dec` is posed
    /// in.
    fn answer(
        &mut self,
        root: &Root<'_>,
        program: &dyn Program,
        dec: &Decision,
        seat: u8,
        seed: u64,
    ) -> u16 {
        let turn = EmitStore::regions(&mut *self.world.g).turn_plan.turn_no;
        let cx = PolCtx {
            seed,
            seat,
            ordinal: 0,
            turn,
        };
        let pol = &mut self.pols[usize::from(seat)];
        walk::ask(&mut self.world, program, pol, dec, root.codes, &cx)
    }

    /// Restores and resets every seat's policy for one simulation.
    fn reset(&mut self, seed: u64) {
        for (s, p) in self.pols.iter_mut().enumerate() {
            *p = Heuristic::new();
            p.reset(seed, s as u8);
        }
    }

    fn count(&self, out: &mut super::libsim::flat::Outcome, why: Refuse) {
        match why {
            Refuse::Mark => out.refused_mark += 1,
            Refuse::List => out.refused_list += 1,
        }
    }
}

/// The candidate with the highest mean for `seat`, ties to the lower index
/// (`sim/flat.rs`'s `choice`, by cross-multiplication).
fn choice(out: &super::libsim::flat::Outcome, seat: usize) -> Option<usize> {
    let mut best: Option<usize> = None;
    for i in 0..MAX_CANDIDATES {
        if out.scored[i] == 0 {
            continue;
        }
        best = match best {
            Some(b)
                if i128::from(out.value[i][seat]) * i128::from(out.scored[b])
                    <= i128::from(out.value[b][seat]) * i128::from(out.scored[i]) =>
            {
                Some(b)
            }
            _ => Some(i),
        };
    }
    best
}
