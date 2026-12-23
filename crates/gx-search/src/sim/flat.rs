//! `gx-search::sim::flat`: the flat strategy, the loop's first user.
//!
//! One root, `cfg.sims` simulations, no tree: candidate `j % n` is applied at
//! the root of world [`world_for`]`(j, n, cfg.worlds)`, the walk answers until
//! the searching seat's next searched point (or the game's end, or
//! `cfg.walk_cap`), the leaf is scored there, and the candidate with the best
//! mean for the searching seat wins. Candidates are the base policy's own
//! answer first, then the root's other codes in the engine's canonical order,
//! cut to `cfg.candidates`: ties go to the lower candidate index, so the base
//! answer wins them (D-SEARCH1's "attackers, blockers and single targets",
//! D1 (b)).
//!
//! The budget is counted in simulations and nothing else (D4 (a)): a driver's
//! wall cap arrives as a [`Stop`], and a run that stops early — or that scores
//! no simulation at all — plays the base answer and says so (`stopped`), never
//! a partial set of statistics.
//!
//! The values of one candidate are summed, not averaged per world, and the
//! means are compared by cross-multiplication, because candidates need not end
//! with the same number of scored simulations (a refused or stalled world is
//! counted and dropped, never silently).
//!
//! Determinism: world `w`'s seed is [`world_seed`]`(cx.seed, w)`, simulation
//! `j`'s policy seed is `stream(cx.seed, SIMULATION, j)`, and every policy is
//! one clone per seat, restored with `clone_from` and `reset` before each
//! simulation, so policies carry no state between simulations.
//!
//! Held worlds never replay a `(candidate, world)` pair: [`world_for`] rotates
//! them, one block of `lcm(n, cfg.worlds)` simulations at a time, so the next
//! block deals fresh worlds rather than the same deal and the same chance
//! stream again, which a run would otherwise count as new evidence (the base
//! policies barely use their seed: [`Heuristic::reset`] ignores it and it draws
//! only to break ties, D-SR4). A duplicate is not cached either: a cached
//! repeat is still a sample with no new information, and a new policy seed
//! would only move the tie draws.

use gx_core::control::Decision;
use gx_policy::repeat::TurnHistory;
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Heuristic, Policy};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use crate::clair::Sight;
use crate::determinise::{Redeal, world_seed};
use crate::eval::Evaluator;
use crate::seat::root::SeatRoot;

use super::leaf::{self, Leaf};
use super::walk::{self, At, Tallies, WalkCfg};
use super::world::{Refuse, World};
use super::{Config, MAX_CANDIDATES, Root, SEATS, SearchCtx, Settle, Stop};

/// The world simulation `j` plays over `n` candidates, with `worlds` worlds
/// held: `j` when no world is held (one fresh world per simulation, D3's
/// default), else the `worlds` worlds of block `j / lcm(n, worlds)`. Within one
/// block every `(candidate `j % n`, world)` pair occurs once (the block is
/// `lcm`, so `j % n` and `j % worlds` run through every pair), and the next
/// block takes the next `worlds` world indices: a fresh deal each time.
///
/// `lcm` saturates at `u32::MAX`: a product that does not fit is one block.
pub const fn world_for(j: u32, n: u32, worlds: u32) -> u32 {
    if worlds == 0 {
        return j;
    }
    if n == 0 {
        return j % worlds;
    }
    let block = j / lcm(n, worlds);
    block.saturating_mul(worlds).saturating_add(j % worlds)
}

/// `lcm(a, b)` (`a >= 1`), saturating at `u32::MAX` rather than wrapping.
const fn lcm(a: u32, b: u32) -> u32 {
    let step = a / gcd(a, b);
    match step.checked_mul(b) {
        Some(p) => p,
        None => u32::MAX,
    }
}

/// The greatest common divisor of `a` and `b`, `b != 0`.
const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// What one run decided, and what it saw on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The chosen index into the root's legal list.
    pub choice: u16,
    /// The base policy's answer at the root: the first candidate, and the
    /// choice whenever the run stopped early or scored nothing.
    pub base: u16,
    /// Simulations attempted, refusals and stalls included.
    pub sims: u32,
    /// Per candidate, the simulations whose leaf is in `value`.
    pub scored: [u32; MAX_CANDIDATES],
    /// Per candidate, the sum of its scored leaves.
    pub value: [[i64; SEATS]; MAX_CANDIDATES],
    /// Simulations whose world the redeal refused.
    pub refused_mark: u32,
    /// Simulations whose world's root list was not the root's.
    pub refused_list: u32,
    /// Simulations that could not finish (an apply error, a halt).
    pub stalled: u32,
    /// Simulations that reached `cfg.walk_cap`; their leaf is scored.
    pub capped: u32,
    /// Codes the root posed that the candidate set left out.
    pub cut: u16,
    /// The run stopped before `cfg.sims` (a [`Stop`], or nothing scored): the
    /// choice is `base` and the partial statistics are not used.
    pub stopped: bool,
    /// Decisions answered over every simulation.
    pub decisions: u64,
    /// Turn boundaries crossed over every simulation.
    pub turns: u64,
    /// Decisions the leaf settles answered (`Config::leaf_settle`).
    pub settled: u64,
    /// Leaves scored with a non-empty stack.
    pub leaf_stack: u32,
    /// Searched points `Config::skip_pass` played the base pass at.
    pub skipped: u32,
    /// Settles that stalled (an apply error or a halt); the leaf is scored
    /// where the settle stopped.
    pub settle_stalled: u32,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            choice: 0,
            base: 0,
            sims: 0,
            scored: [0; MAX_CANDIDATES],
            value: [[0; SEATS]; MAX_CANDIDATES],
            refused_mark: 0,
            refused_list: 0,
            stalled: 0,
            capped: 0,
            cut: 0,
            stopped: false,
            decisions: 0,
            turns: 0,
            settled: 0,
            leaf_stack: 0,
            skipped: 0,
            settle_stalled: 0,
        }
    }
}

impl Outcome {
    /// The codes this run refused or failed on, for a test that must see zero.
    pub fn failures(&self) -> u32 {
        self.refused_mark + self.refused_list + self.stalled
    }
}

/// The flat strategy: the seat root, the world buffers, the world maker and
/// one policy clone per seat, all allocated in a constructor.
pub struct Searcher<'a, P = Heuristic> {
    /// The policy every seat's clone is made from.
    pol: P,
    /// One clone per seat, restored before each simulation.
    pols: [P; SEATS],
    /// The world a simulation plays in.
    world: World,
    /// The world maker's buffers.
    redeal: Redeal,
    /// The evaluator `Leaf::Mix` scores with.
    eval: Evaluator,
    /// The root as the searching seat may know it: every world is dealt from
    /// it, and the base answer falls back to a copy of it.
    seat_root: SeatRoot,
    /// The program the game plays.
    program: &'a dyn Program,
    /// Each seat's turn history at its roots, kept across a game's runs.
    repeat: [TurnHistory; SEATS],
    /// The run's root, observed in `repeat` (a priority root only).
    root_seen: Option<walk::RootKey>,
    /// The repeat guard is on ([`Self::with_repeat_guard`]).
    guard: bool,
}

impl<'a> Searcher<'a, Heuristic> {
    /// The flat strategy over `program`, with [`Heuristic`] as its base policy
    /// (D-SR4: not `Fixed` and not `Random`).
    pub fn new(program: &'a dyn Program) -> Self {
        Self::with_policy(program, Heuristic::new())
    }
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// The flat strategy over `program` with `pol` as its base policy.
    pub fn with_policy(program: &'a dyn Program, mut pol: P) -> Self {
        // A walk hashes no view for the policy's own repeat check: the root's
        // history ([`Self::with_repeat_guard`]) guards the real game.
        pol.track_repeat(false);
        let pols = core::array::from_fn(|_| pol.clone());
        Self {
            pol,
            pols,
            world: World::new(),
            redeal: Redeal::new(),
            eval: Evaluator::default(),
            seat_root: SeatRoot::new(),
            program,
            repeat: [TurnHistory::NEW; SEATS],
            guard: false,
            root_seen: None,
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

    /// The evaluator `Leaf::Mix` scores with ([`Evaluator::default`], the
    /// played leaf, until set).
    pub fn with_eval(mut self, eval: Evaluator) -> Self {
        self.eval = eval.ready();
        self
    }

    /// Resets per-game state (repeat guard) so this searcher can play another
    /// game identically to a freshly constructed one.
    pub fn reset_game(&mut self) {
        self.repeat = [TurnHistory::NEW; SEATS];
        self.root_seen = None;
    }

    /// The world of the last run, and its held-world counters.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world buffers, for a test that switches the hold off.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Searches `root`: the candidate means, the choice and the counts.
    /// Allocates only when the held ring grows (inside
    /// `alloc_scope!(search.fork)`) and reads no clock.
    ///
    /// A root with fewer than two codes has nothing to choose: it returns
    /// code 0 with `sims == 0`, and so does a root whose answering seat is not
    /// a seat of this layout.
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
        // The one read of the true root: every world below is dealt from the
        // seat root. A refused one refuses each world, counted where it is.
        let _ = self
            .seat_root
            .of_root(root, Sight::Masked, &mut self.world.x);
        // Each world this search plays is dealt once and copied after.
        self.world.hold(cfg.worlds);
        // The base answer: world 0's view is the searching seat's, which a
        // redeal cannot change, so it is also the answer any world gives. A
        // world the redeal refuses still leaves the answer readable from a
        // plain copy of the seat root, which is what the fallback asks.
        let seed0 = seed::stream(cx.seed, tag::SIMULATION, 0);
        self.reset(seed0);
        let ws0 = world_seed(cx.seed, 0);
        out.base = self.base_at_root(root, seat, (seed0, ws0), &mut out);
        let (cand, n_cand) = candidates(root, cfg, &mut out, |i| self.banned_at(root, seat, i));
        let walk_cfg = WalkCfg::at(seat, cfg.walk_cap);
        for j in 0..cfg.sims {
            if stop.stop(j) {
                out.stopped = true;
                break;
            }
            out.sims += 1;
            let c = (j as usize) % n_cand;
            let ws = world_seed(cx.seed, world_for(j, n_cand as u32, cfg.worlds));
            self.reset(seed::stream(cx.seed, tag::SIMULATION, j as u64));
            let dec = match self
                .world
                .build(&mut self.redeal, &self.seat_root, root, seat, ws)
            {
                Ok(dec) => dec,
                Err(why) => {
                    self.count_refusal(&mut out, why);
                    continue;
                }
            };
            let Some(o) = walk::answer(
                &mut self.world.g,
                &mut self.world.d,
                &mut self.world.x,
                self.program,
                dec.tag,
                cand[c],
            ) else {
                out.stalled += 1;
                continue;
            };
            let r = if cfg.skip_pass {
                let (r, n) = walk::walk_skipping(
                    &mut self.world,
                    &mut self.pols,
                    self.program,
                    cx,
                    j,
                    o,
                    &walk_cfg,
                );
                out.skipped += n;
                r
            } else {
                walk::walk(
                    &mut self.world,
                    &mut self.pols,
                    self.program,
                    cx,
                    j,
                    o,
                    &walk_cfg,
                )
            };
            spend(&mut out, r.tallies);
            if !r.at.scored() {
                out.stalled += 1;
                continue;
            }
            if r.at == At::Capped {
                out.capped += 1;
            }
            self.settle_at(r.at, r.tallies.decisions, cx, j, cfg, &mut out);
            if !walk::stack_empty(&self.world) {
                out.leaf_stack += 1;
            }
            self.score(c, seat, cfg, &mut out);
        }
        // No score, or a stop before the budget: the base answer, and the
        // partial statistics are dropped (D4 (a)).
        match choice(&out, usize::from(seat)) {
            Some(c) if !out.stopped => out.choice = cand[c],
            _ => {
                out.choice = out.base;
                out.stopped = true;
            }
        }
        self.note_root(root, out.choice);
        out
    }

    /// The base answer at the root, in world 0 or (a refused redeal) a plain
    /// copy of the seat root, then checked against the turn history.
    fn base_at_root(
        &mut self,
        root: &Root<'_>,
        seat: u8,
        seeds: (u64, u64),
        out: &mut Outcome,
    ) -> u16 {
        let (seed0, ws0) = seeds;
        let base = match self
            .world
            .build(&mut self.redeal, &self.seat_root, root, seat, ws0)
        {
            Ok(dec) => self.root_answer(root, &dec, seat, seed0),
            Err(why) => {
                self.count_refusal(out, why);
                self.world.copy(&self.seat_root);
                self.root_answer(root, &root.dec, seat, seed0)
            }
        };
        self.observe_root(root, seat, base)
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

    /// Whether code `i` of the root led back to a state seen this turn.
    fn banned_at(&self, root: &Root<'_>, seat: u8, i: usize) -> bool {
        let hist = &self.repeat[usize::from(seat)];
        self.root_seen
            .as_ref()
            .is_some_and(|rk| rk.banned(hist, root.codes[i]))
    }

    /// Records the root's choice, so a return to its state is seen.
    fn note_root(&mut self, root: &Root<'_>, choice: u16) {
        if let Some(rk) = self.root_seen {
            let hist = &mut self.repeat[usize::from(root.answerer())];
            rk.record(hist, root.codes, choice);
        }
    }

    /// The base policy's answer at the root, asked in the world `dec` is
    /// posed in. Reads only.
    fn root_answer(&mut self, root: &Root<'_>, dec: &Decision, seat: u8, seed: u64) -> u16 {
        let turn = EmitStore::regions(&mut *self.world.g).turn_plan.turn_no;
        let cx = PolCtx {
            seed,
            seat,
            ordinal: 0,
            turn,
        };
        let pol = &mut self.pols[usize::from(seat)];
        walk::ask(&mut self.world, self.program, pol, dec, root.codes, &cx)
    }

    /// Answers the stack or the turn out at `at` when `cfg.leaf_settle` asks
    /// for it (audit F9), within [`Config::settle_budget`] after the `spent`
    /// decisions the walk already used, so the leaf is read after the settle
    /// instead of at the walk's point. A settle that stalls is scored where it
    /// stalled; one the cap stopped counts a capped leaf.
    fn settle_at(
        &mut self,
        at: At,
        spent: u32,
        cx: &SearchCtx,
        j: u32,
        cfg: &Config,
        out: &mut Outcome,
    ) {
        let At::Searched(dec) = at else {
            return;
        };
        if cfg.leaf_settle == Settle::None {
            return;
        }
        let seed = seed::stream(cx.seed, tag::SIMULATION, j as u64);
        let cap = cfg.settle_budget(spent);
        let s = walk::settle(
            &mut self.world,
            &mut self.pols,
            self.program,
            seed,
            dec,
            cfg.leaf_settle,
            cap,
        );
        spend(out, s.tallies);
        out.settled += u64::from(s.tallies.decisions);
        match s.at {
            At::Capped => out.capped += 1,
            At::Stalled => out.settle_stalled += 1,
            _ => {}
        }
    }

    /// Scores the leaf at candidate `c`: its value added to the candidate's
    /// sum, and its count moved on. Under [`Leaf::Mix`] the leaf is the
    /// searcher's evaluator as the searching `seat` sees the world.
    fn score(&mut self, c: usize, seat: u8, cfg: &Config, out: &mut Outcome) {
        let w = &mut self.world;
        let v = match cfg.leaf {
            Leaf::Mix => self
                .eval
                .value(&mut w.g, &mut w.d, self.program, &mut w.x, seat),
            kind => leaf::value_with(&w.g, &mut w.d, self.program, &mut w.x, kind),
        };
        for (sum, x) in out.value[c].iter_mut().zip(v) {
            *sum += x;
        }
        out.scored[c] += 1;
    }

    /// Restores and resets every seat's policy for one simulation.
    fn reset(&mut self, seed: u64) {
        for (s, p) in self.pols.iter_mut().enumerate() {
            p.fork_from(&self.pol);
            p.reset(seed, s as u8);
        }
    }

    fn count_refusal(&self, out: &mut Outcome, why: Refuse) {
        match why {
            Refuse::Mark => out.refused_mark += 1,
            Refuse::List => out.refused_list += 1,
        }
    }
}

/// The root's candidates: the base answer first, then the other codes in list
/// order, cut to `cfg.candidates`, and how many there are.
fn candidates(
    root: &Root<'_>,
    cfg: &Config,
    out: &mut Outcome,
    banned: impl Fn(usize) -> bool,
) -> ([u16; MAX_CANDIDATES], usize) {
    let cap = usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8));
    let mut cand = [0u16; MAX_CANDIDATES];
    cand[0] = out.base;
    let mut n = 1;
    for i in 0..root.codes.len() {
        if n >= cap {
            break;
        }
        if i as u16 == out.base || banned(i) {
            continue;
        }
        cand[n] = i as u16;
        n += 1;
    }
    out.cut = (root.codes.len() - n) as u16;
    (cand, n)
}

/// Adds one walk's counts to the run's.
fn spend(out: &mut Outcome, t: Tallies) {
    out.decisions += u64::from(t.decisions);
    out.turns += u64::from(t.turns);
}

/// The candidate with the highest mean for `seat`, ties to the lower index:
/// the means are compared by cross-multiplication, since a refused or stalled
/// simulation leaves the candidates with different denominators.
fn choice(out: &Outcome, seat: usize) -> Option<usize> {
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
