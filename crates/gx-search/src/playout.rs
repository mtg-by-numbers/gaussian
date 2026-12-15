//! `gx-search::playout`: the smallest planner loop the public engine API
//! carries, over the four-seat layout.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); the
//! proof of concept of the search-performance scope, section 2. This module
//! proves plumbing and cost, never strength.
//!
//! # Clairvoyant (D-SEARCH8)
//!
//! This planner reads the true store: library order, hidden hands and the
//! store's own random generator, so every simulation draws and shuffles the
//! game's real future cards. D-SEARCH8 allows such an arm only in benches and
//! gates, never behind a seat. It is fenced three ways: a [`Root`] is built
//! only by [`Root::clairvoyant`] (its fields are private, so a caller cannot
//! build one without naming the fence), no seat or host crate depends on
//! `gx-search` (`tests/playout.rs` checks it), and a plan of a hidden-information
//! position is not an honest search. A planner over determinised worlds
//! (D-SEARCH10) is the follow-up, SP1b; SR1 must not inherit this reading.
//!
//! [`Planner::plan`] scores one option of a posed root decision at a time:
//! for option `i` and simulation `j` it makes a child of the root (a live-byte
//! fork, or an undo mark on the root itself), applies option `i`, answers
//! every following decision with a clone of the caller's rollout policy until
//! [`Cfg::horizon`] decisions are posed or the game ends, reads the leaf and
//! drops the child. An option's value is the sum of its leaves; the plan picks
//! the option with the highest mean for the root's answering seat.
//!
//! The work buffers live in the [`Planner`] and are allocated once, at
//! construction, so a `plan` call allocates nothing and is measurable under
//! the checking allocator.
//!
//! # The printed card facts (HB8)
//!
//! A policy that reads [`CardFacts`] (HB1b) answers from the table the walk
//! attaches to every decision it poses: the caller builds the table once per
//! program and hands it to [`Planner::with_facts`], and `plan` never builds
//! one (reading it allocates, and a `plan` call allocates nothing). Without
//! one every decision the walk poses has no table, so a policy that reads
//! facts answers as if it had none — which is what `random`, `fixed` and
//! `heuristic` do either way.
//!
//! Simulation `j` is seeded by `seed::stream(Cfg::seed, SIMULATION, j)`
//! ([`sim_seed`]) whatever the option, so every option's `j`th simulation sees
//! the same random stream (common random numbers; `docs/seeding.md`).
//!
//! A simulation that cannot finish (the undo buffer is full, an apply fails,
//! a frame has no handler) is counted in [`Plan::stalled`] and its leaf is not
//! scored. A rollback or re-pose that fails leaves the root changed, so it
//! ends the plan with a [`PlanError`].
//!
//! A child is made and dropped the way the search sim makes one
//! (`crates/gx-bench/src/search_sim.rs`): a [`Child::Mark`] child must re-pose
//! the root with `step` after `rollback`, because a rollback re-bumps the
//! generations it restored, so the root's own decision tag is stale
//! afterwards.

use core::mem::offset_of;

use gx_core::control::{Ctx as Eng, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_encode::facts::CardFacts;
use gx_policy::seed::{self, tag};
use gx_policy::{Attach, Ctx as PolCtx, Policy, answer_with_facts};
use gx_state::event::{EmitStore, Event, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::play::fork as fk;
use gx_state::play::scratch::Scratch;
use gx_state::play::store as lay;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

/// Seats of the four-seat layout.
const SEATS: usize = lay::N;
/// At most this many options of a root decision are scored
/// ([`Cfg::max_options`] is clamped to it, so a [`Plan`] is a fixed size).
pub const MAX_OPTIONS: usize = 16;
/// Capacity of one decision's legal list, as the benches pose it.
const CODES: usize = 1024;
/// A won game's pot (CR 104.2a): each winner's share of it, or each live
/// seat's on a draw (CR 104.4a).
pub const POT: i64 = 65_536;

/// This layout's store and `derived`.
type St = lay::Store;
type Dv = lay::Derived;

/// How a simulation makes and drops its child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Child {
    /// Fork the root's live bytes into the planner's buffers, then discard
    /// them. The root is never written.
    Fork,
    /// Open an undo mark on the root itself and roll it back, then re-pose
    /// (the root's buffers hold the child while the simulation runs).
    ///
    /// The mark buffer is finite: a rollout whose events do not fit (a
    /// mulligan round stages a re-shuffled library per seat, CR 103.5) stalls,
    /// and that simulation ends where it stopped. A [`Child::Fork`] child has
    /// no such bound, so the two children agree only at roots a mark reaches.
    Mark,
}

/// One `plan` call's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cfg {
    /// Simulations per option: the mean's denominator.
    pub sims_per_option: u16,
    /// Posed decisions rolled out after the root action; `0` reads the leaf
    /// at the position the root action reaches.
    pub horizon: u32,
    /// At most this many options are scored, and never more than
    /// [`MAX_OPTIONS`].
    pub max_options: u16,
    /// The plan's decision seed; simulation `j` uses [`sim_seed`]`(seed, j)`.
    pub seed: u64,
    /// How the child is made.
    pub child: Child,
}

/// What one `plan` call decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The chosen index into the root's legal list: the highest mean over
    /// the option's scored simulations for the answering seat, ties to the
    /// lowest; `0` when no option was scored.
    pub choice: u16,
    /// Simulations run (options scored x [`Cfg::sims_per_option`]),
    /// stalled ones included.
    pub sims: u32,
    /// Simulations that could not finish (no undo room, an apply error, a
    /// frame with no handler). Their leaves are not in `value`.
    pub stalled: u32,
    /// Options the root posed beyond [`Cfg::max_options`] (and
    /// [`MAX_OPTIONS`]), not scored; the first options in the engine's legal
    /// order are kept. The candidate set belongs to SR1.
    pub truncated: u16,
    /// Per option, the simulations whose leaf is in `value`.
    pub scored: [u32; MAX_OPTIONS],
    /// Decisions answered in the rollouts (never the root action's).
    pub decisions: u64,
    /// Simulations whose game ended before the horizon.
    pub ended: u32,
    /// Per option, the sum over its scored simulations of the leaf value.
    pub value: [[i64; SEATS]; MAX_OPTIONS],
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            choice: 0,
            sims: 0,
            stalled: 0,
            truncated: 0,
            scored: [0; MAX_OPTIONS],
            decisions: 0,
            ended: 0,
            value: [[0; SEATS]; MAX_OPTIONS],
        }
    }
}

/// A root decision and what `plan` borrows to play from it: the root's store,
/// `derived` and `Scratch`, the program, and the posed decision with its
/// legal list.
///
/// Clairvoyant (D-SEARCH8): the store is the true one, hidden cards and the
/// future random draws included. Build one only through
/// [`Root::clairvoyant`].
pub struct Root<'a> {
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    program: &'a dyn Program,
    dec: Decision,
    codes: &'a [u32],
}

impl<'a> Root<'a> {
    /// A root over the TRUE store (D-SEARCH8: clairvoyant, bench and gate use
    /// only; never behind a seat).
    ///
    /// `g` is written only by [`Child::Mark`], and restored. `d` is its
    /// `derived`, `x` the caller's `Scratch` (its posed legal lists), `program`
    /// the program the game plays, `dec` the posed decision and `codes` its
    /// legal list: `dec.count` codes in the engine's order ([`legal::posed`],
    /// else a listing).
    pub fn clairvoyant(
        g: &'a mut St,
        d: &'a mut Dv,
        x: &'a mut Scratch,
        program: &'a dyn Program,
        dec: Decision,
        codes: &'a [u32],
    ) -> Self {
        Self {
            g,
            d,
            x,
            program,
            dec,
            codes,
        }
    }

    /// The posed decision. A [`Child::Mark`] plan re-poses it, so its tag is
    /// current again when `plan` returns.
    pub fn dec(&self) -> Decision {
        self.dec
    }
}

/// Why a plan stopped without a result: the root may have been left changed,
/// so no partial plan is returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The root decision's answering seat is not a seat of this layout.
    Answerer(u8),
    /// A [`Child::Mark`] rollback failed at option `option`, simulation `sim`.
    Rollback { option: u16, sim: u16 },
    /// Re-posing the root after a rollback failed.
    RePose { option: u16, sim: u16 },
}

/// The planner: the working store, `derived` and `Scratch`, allocated once,
/// and the printed card facts its rollouts are handed when the caller has
/// built them ([`Planner::with_facts`], HB8).
pub struct Planner<'p> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    facts: Option<&'p CardFacts>,
}

impl Default for Planner<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'p> Planner<'p> {
    /// The work buffers: every allocation a plan ever needs happens here.
    ///
    /// No card facts are attached: every decision the rollouts pose carries
    /// no table, so a policy that reads facts answers as if it had none.
    pub fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            facts: None,
        }
    }

    /// Hands `facts` to every decision the rollouts pose (HB8): a policy that
    /// reads printed card facts ([`gx_encode::SeatView::facts_of`]) answers
    /// from this table instead of `None`.
    ///
    /// The caller builds the table ([`CardFacts::build`]) once per program and
    /// owns it: `plan` never builds one, because reading it allocates and a
    /// `plan` call allocates nothing. The fence stays (HB1b): `facts_of`
    /// answers only for an object the seat's view knows, so a table of the
    /// whole program leaks nothing about a hidden card.
    #[must_use]
    pub fn with_facts(self, facts: &'p CardFacts) -> Self {
        Self {
            facts: Some(facts),
            ..self
        }
    }

    /// Scores `root`'s options and picks one. Allocates nothing.
    ///
    /// Option `i` is scored by `cfg.sims_per_option` simulations; simulation
    /// `j` answers its decisions with `rollout`, restored with `clone_from`
    /// before each simulation so every simulation starts from the caller's
    /// policy, and seeded by [`sim_seed`] (the same stream for every option).
    ///
    /// # Errors
    ///
    /// A [`PlanError`] when the answering seat is out of range or a rollback
    /// or re-pose failed: the root may then differ from the one passed in.
    pub fn plan<P: Policy + Clone>(
        &mut self,
        root: &mut Root<'_>,
        cfg: &Cfg,
        rollout: &P,
    ) -> Result<Plan, PlanError> {
        let mut plan = Plan::default();
        let answerer = usize::from(root.dec.answerer);
        if answerer >= SEATS {
            return Err(PlanError::Answerer(root.dec.answerer));
        }
        let n = options(root, cfg);
        let posed = usize::from(root.dec.count).min(root.codes.len());
        plan.truncated = (posed - n) as u16;
        if n == 0 || cfg.sims_per_option == 0 {
            return Ok(plan);
        }
        let mut pol = rollout.clone();
        for i in 0..n {
            for j in 0..cfg.sims_per_option {
                plan.sims += 1;
                let Some(leaf) = self.sim(root, cfg, i as u16, j, rollout, &mut pol)? else {
                    plan.stalled += 1;
                    continue;
                };
                for (sum, v) in plan.value[i].iter_mut().zip(leaf.value) {
                    *sum += v;
                }
                plan.decisions += leaf.decisions;
                plan.ended += u32::from(leaf.ended);
                plan.scored[i] += 1;
            }
        }
        // Stalled simulations are not scored, so the denominators differ: the
        // means are compared by cross-multiplication. An option with no scored
        // simulation has no mean and is never chosen over one that has.
        let mut best: Option<usize> = None;
        for i in 0..n {
            if plan.scored[i] == 0 {
                continue;
            }
            best = match best {
                Some(b)
                    if i128::from(plan.value[i][answerer]) * i128::from(plan.scored[b])
                        <= i128::from(plan.value[b][answerer]) * i128::from(plan.scored[i]) =>
                {
                    Some(b)
                }
                _ => Some(i),
            };
        }
        plan.choice = best.unwrap_or(0) as u16;
        Ok(plan)
    }

    /// One simulation: make the child, apply option `option`, roll out, read
    /// the leaf, drop the child. `Ok(None)` is a stalled simulation; `Err` is
    /// a root that could not be restored.
    fn sim<P: Policy + Clone>(
        &mut self,
        root: &mut Root<'_>,
        cfg: &Cfg,
        option: u16,
        sim: u16,
        rollout: &P,
        pol: &mut P,
    ) -> Result<Option<Leaf>, PlanError> {
        pol.clone_from(rollout);
        let seed = sim_seed(cfg.seed, sim);
        let tag = root.dec.tag;
        let program = root.program;
        match cfg.child {
            Child::Fork => {
                fk::fork(&*root.g, &*root.d, &mut self.g, &mut self.d);
                let mut w = Walk {
                    g: &mut self.g,
                    d: &mut self.d,
                    x: &mut self.x,
                    program,
                    facts: self.facts,
                };
                let o = w.apply_option::<NoJournal>(tag, option);
                Ok(w.roll_out::<NoJournal, P>(cfg, o, seed, pol))
            }
            Child::Mark => {
                // No room for a mark: nothing was written, the simulation
                // stalls.
                let Ok(h) = open_mark::<Undo, (), St>(&mut *root.g, &()) else {
                    return Ok(None);
                };
                let leaf = {
                    let mut w = Walk {
                        g: &mut *root.g,
                        d: &mut *root.d,
                        x: &mut *root.x,
                        program,
                        facts: self.facts,
                    };
                    let o = w.apply_option::<Undo>(tag, option);
                    w.roll_out::<Undo, P>(cfg, o, seed, pol)
                };
                // Drop the child: roll the mark back, then re-pose the root
                // (the rollback re-bumped the tag it restored). Either failing
                // leaves the root changed, so the plan stops.
                let mut keeps = [Event::ZERO; SEATS];
                if rollback::<Undo, (), St>(root.g, root.d, &mut (), h, &mut keeps, &[]).is_err() {
                    return Err(PlanError::Rollback { option, sim });
                }
                let mut w = Walk {
                    g: &mut *root.g,
                    d: &mut *root.d,
                    x: &mut *root.x,
                    program,
                    facts: self.facts,
                };
                match w.re_pose() {
                    Some(dec) => root.dec = dec,
                    None => return Err(PlanError::RePose { option, sim }),
                }
                Ok(leaf)
            }
        }
    }
}

/// What one simulation ended with.
#[derive(Clone, Copy, Debug, Default)]
struct Leaf {
    /// Each absolute seat's share of the leaf.
    value: [i64; SEATS],
    /// Decisions answered in the rollout.
    decisions: u64,
    /// The simulation reached the end of the game before the horizon.
    ended: bool,
}

/// The buffers and the program one rollout plays in: the planner's, or the
/// root's own under [`Child::Mark`], with the printed card facts the planner
/// attaches to every decision it poses (HB8).
struct Walk<'a> {
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    program: &'a dyn Program,
    facts: Option<&'a CardFacts>,
}

impl Walk<'_> {
    /// Applies the answer `ans` (an index into the posed list) to `tag`.
    ///
    /// `None` is an apply error (for example the undo buffer is full).
    fn apply_option<J: Journal>(&mut self, tag: u32, ans: u16) -> Option<Outcome> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.program, &mut *self.x);
        apply::<J, (), St, StoreRng>(self.g, self.d, &mut (), &mut env, tag, ans).ok()
    }

    /// `step` re-poses the root decision after a rollback.
    fn re_pose(&mut self) -> Option<Decision> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.program, &mut *self.x);
        match step::<NoJournal, (), St, StoreRng>(self.g, self.d, &mut (), &mut env) {
            Ok(Outcome::Decision(dec)) => Some(dec),
            _ => None,
        }
    }

    /// The legal list of `dec` into `out`, returning its length: the
    /// `Scratch`'s posed list when it still holds it, else a listing.
    fn list_codes(&mut self, dec: &Decision, out: &mut [u32; CODES]) -> usize {
        if let Some(codes) = legal::posed(&*self.x, &*self.g, dec)
            && let Some(dst) = out.get_mut(..codes.len())
        {
            dst.copy_from_slice(codes);
            return codes.len();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.program, &mut *self.x);
        let mut log = ();
        let mut cx =
            Eng::<NoJournal, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let Some(f) = cx.frame(dec.frame) else {
            return 0;
        };
        let n = usize::from(dec.count).min(out.len());
        let mut sink = legal::Sink::all(&mut out[..n]);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        n
    }

    /// Asks `pol` for one decision, pulling `chars` first when the policy
    /// reads derived numbers, with the planner's card facts attached when it
    /// has them (HB8).
    #[inline(never)]
    fn ask<P: Policy + ?Sized>(
        &mut self,
        pol: &mut P,
        dec: &Decision,
        codes: &[u32],
        cx: &PolCtx,
    ) -> u16 {
        let chars = if pol.info().needs_chars {
            match gx_view::chars::pull(&*self.g, &mut *self.d, &self.program, &mut *self.x) {
                Ok(_) => Some(self.d.view()),
                Err(_) => None,
            }
        } else {
            None
        };
        let attach = Attach {
            names: self.program.choosable_names(),
            facts: self.facts,
        };
        answer_with_facts(pol, &mut *self.g, chars, dec, codes, cx, attach)
    }

    /// Answers every decision from `o` with `pol` until `cfg.horizon`
    /// decisions are posed or the game ends, then reads the leaf. `None` is a
    /// stalled simulation: an apply error, or an outcome with no handler.
    /// Rollout steps run under journal `J` (`Undo` under a mark, as the
    /// bench's search sim does).
    fn roll_out<J: Journal, P: Policy + ?Sized>(
        &mut self,
        cfg: &Cfg,
        mut o: Option<Outcome>,
        seed: u64,
        pol: &mut P,
    ) -> Option<Leaf> {
        let mut codes = [0u32; CODES];
        let mut leaf = Leaf::default();
        // The walk-wide count: every seat's decisions, not one seat's.
        let mut ordinal = 0u32;
        loop {
            match o? {
                Outcome::Decision(dec) => {
                    if ordinal >= cfg.horizon {
                        break;
                    }
                    let n = self.list_codes(&dec, &mut codes);
                    let cx = PolCtx {
                        seed,
                        seat: dec.answerer,
                        ordinal,
                        turn: EmitStore::regions(&mut *self.g).turn_plan.turn_no,
                    };
                    let ans = self.ask(pol, &dec, &codes[..n], &cx);
                    leaf.decisions += 1;
                    ordinal += 1;
                    o = self.apply_option::<J>(dec.tag, ans);
                }
                Outcome::Over => {
                    leaf.ended = true;
                    break;
                }
                Outcome::Halt(_) => return None,
            }
        }
        leaf.value = leaf_value(self.g, leaf.ended);
        Some(leaf)
    }
}

/// How many of `root`'s options this cfg scores.
fn options(root: &Root<'_>, cfg: &Cfg) -> usize {
    usize::from(root.dec.count)
        .min(root.codes.len())
        .min(usize::from(cfg.max_options))
        .min(MAX_OPTIONS)
}

/// Simulation `j`'s policy seed: `seed::stream(seed, SIMULATION, j)` (the
/// contract of `docs/seeding.md`), where `seed` is the plan's decision seed.
///
/// The option is not an input: option `i`'s `j`th simulation and option
/// `k`'s see the same stream, so the options are compared on common random
/// numbers.
pub const fn sim_seed(seed: u64, sim: u16) -> u64 {
    seed::stream(seed, tag::SIMULATION, sim as u64)
}

/// A leaf's value: `[i64; SEATS]`, one entry per absolute seat.
///
/// The game is over: the pot split evenly among the winners (CR 104.2a), `0`
/// to a seat that has left (CR 800.4a), and the pot split evenly among the
/// live seats on a draw, which the header's empty winners mark means (CR
/// 104.4a). A draw with no live seat (everyone left at once) splits the pot
/// evenly among all the seats: the game is a draw, so no seat scores `0`
/// for it (D-SEARCH9). Otherwise: each live seat's share of the total live life, scaled
/// to the pot, a seat's negative life counting as none.
fn leaf_value(g: &St, over: bool) -> [i64; SEATS] {
    let at = |o: usize| g.header.seat_fields.get(o).copied().unwrap_or(0);
    let all = crate::sim::leaf::all(g);
    let left = at(offset_of!(SeatHeader, left));
    let live = all & !left;
    let mut v = [0i64; SEATS];
    if over {
        let winners = at(offset_of!(SeatHeader, winners)) & live;
        let side = match (winners, live) {
            (0, 0) => all,
            (0, _) => live,
            _ => winners,
        };
        let k = i64::from(side.count_ones());
        if k > 0 {
            for (s, v) in v.iter_mut().enumerate() {
                if side & (1 << s) != 0 {
                    *v = POT / k;
                }
            }
        }
        return v;
    }
    let mut life = [0i64; SEATS];
    let mut total = 0i64;
    for (s, seat) in g.seats.iter().take(SEATS).enumerate() {
        if live & (1 << s) != 0 {
            life[s] = i64::from(seat.life).max(0);
            total += life[s];
        }
    }
    if total > 0 {
        for (v, l) in v.iter_mut().zip(life) {
            *v = l * POT / total;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const N_SEATS: usize = offset_of!(SeatHeader, n_seats);
    const LEFT: usize = offset_of!(SeatHeader, left);
    const WINNERS: usize = offset_of!(SeatHeader, winners);

    /// A store with the given life totals, left mask and winners mask.
    fn store(life: [i32; SEATS], left: u8, winners: u8) -> Box<St> {
        let mut g = Box::new(St::EMPTY);
        for (s, l) in life.into_iter().enumerate() {
            g.seats[s].life = l;
        }
        g.header.seat_fields[LEFT] = left;
        g.header.seat_fields[WINNERS] = winners;
        g
    }

    #[test]
    fn one_winner_takes_the_pot() {
        let g = store([10, 0, 0, 0], 0b1110, 0b0001);
        assert_eq!(leaf_value(&g, true), [POT, 0, 0, 0]);
    }

    #[test]
    fn two_winners_split_it() {
        let g = store([5, 5, 0, 0], 0b1100, 0b0011);
        assert_eq!(leaf_value(&g, true), [POT / 2, POT / 2, 0, 0]);
    }

    #[test]
    fn no_winners_with_live_seats_is_a_draw_among_them() {
        let g = store([5, 5, 5, 0], 0b1000, 0);
        let v = leaf_value(&g, true);
        assert_eq!(v, [POT / 3, POT / 3, POT / 3, 0]);
    }

    #[test]
    fn everyone_left_is_a_draw_split_among_all() {
        let g = store([0, -3, 0, 0], 0b1111, 0);
        assert_eq!(leaf_value(&g, true), [POT / 4; SEATS]);
    }

    #[test]
    fn a_seat_that_left_scores_zero_mid_game_whatever_its_life() {
        let g = store([10, 30, -5, 20], 0b0100, 0);
        let v = leaf_value(&g, false);
        assert_eq!(v[2], 0);
        assert_eq!(v[0], 10 * POT / 60);
        assert_eq!(v[1], 30 * POT / 60);
        assert_eq!(v[3], 20 * POT / 60);
    }

    #[test]
    fn a_winner_that_also_left_is_not_a_winner() {
        // CR 800.4a: a seat in the left mask never scores; the mark then
        // reads as a draw among the live seats.
        let g = store([5, 5, 0, 0], 0b0001, 0b0001);
        assert_eq!(leaf_value(&g, true), [0, POT / 3, POT / 3, POT / 3]);
    }

    #[test]
    fn total_life_zero_is_zero_for_every_seat() {
        let g = store([0, -1, 0, 0], 0, 0);
        assert_eq!(leaf_value(&g, false), [0; SEATS]);
    }

    #[test]
    fn two_seat_game_scores_only_in_game_seats() {
        let mut g = store([20, 20, 20, 20], 0, 0);
        g.header.seat_fields[N_SEATS] = 2;
        assert_eq!(leaf_value(&g, false), [POT / 2, POT / 2, 0, 0]);
        assert_eq!(leaf_value(&g, true), [POT / 2, POT / 2, 0, 0]);
        g.header.seat_fields[LEFT] = 0b0011;
        assert_eq!(leaf_value(&g, true), [POT / 2, POT / 2, 0, 0]);
    }

    #[test]
    fn simulation_streams_ignore_the_option_and_use_the_contract() {
        assert_eq!(
            sim_seed(7, 3),
            seed::stream(7, tag::SIMULATION, 3),
            "docs/seeding.md: stream(seed, SIMULATION, j)"
        );
        // The old fold collided here.
        assert_ne!(sim_seed(1, 0), sim_seed(0, 1));
        assert_ne!(sim_seed(7, 0), sim_seed(7, 1));
    }
}
