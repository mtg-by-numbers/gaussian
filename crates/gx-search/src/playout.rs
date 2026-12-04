//! `gx-search::playout`: the smallest planner loop the public engine API
//! carries, over the four-seat layout.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); the
//! proof of concept of the search-performance scope, section 2. This module
//! proves plumbing and cost, never strength: it reads the true store (hidden
//! cards included), so it is a measuring tool and it seats no player
//! (determinisation is a later lane's).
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
//! A child is made and dropped the way the search sim makes one
//! (`crates/gx-bench/src/search_sim.rs`): a [`Child::Mark`] child must re-pose
//! the root with `step` after `rollback`, because a rollback re-bumps the
//! generations it restored, so the root's own decision tag is stale
//! afterwards.

use core::mem::offset_of;

use gx_core::control::{Ctx as Eng, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Policy, answer_with_names};
use gx_state::event::{EmitStore, Event, open_mark, rollback};
use gx_state::fork::n4 as fk;
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4 as lay;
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
const POT: i64 = 65_536;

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
    /// The planner's own seed; see [`sim_seed`].
    pub seed: u64,
    /// How the child is made.
    pub child: Child,
}

/// What one `plan` call decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The chosen index into the root's legal list, ties to the lowest; `0`
    /// when no option was scored.
    pub choice: u16,
    /// Simulations run (options scored x [`Cfg::sims_per_option`]).
    pub sims: u32,
    /// Decisions answered in the rollouts (never the root action's).
    pub decisions: u64,
    /// Simulations whose game ended before the horizon.
    pub ended: u32,
    /// Per option, the sum over its simulations of the leaf value.
    pub value: [[i64; SEATS]; MAX_OPTIONS],
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            choice: 0,
            sims: 0,
            decisions: 0,
            ended: 0,
            value: [[0; SEATS]; MAX_OPTIONS],
        }
    }
}

/// A root decision and what `plan` borrows to play from it: the root's store,
/// `derived` and `Scratch`, the program, and the posed decision with its
/// legal list.
pub struct Root<'a> {
    /// The root store. Written only by [`Child::Mark`], and restored.
    pub g: &'a mut St,
    /// Its `derived`.
    pub d: &'a mut Dv,
    /// The caller's `Scratch`: its posed legal lists.
    pub x: &'a mut Scratch,
    /// The program the game plays.
    pub program: &'a dyn Program,
    /// The posed decision. A [`Child::Mark`] plan re-poses it, so its tag is
    /// current again when `plan` returns.
    pub dec: Decision,
    /// The decision's legal list: `dec.count` codes in the engine's order
    /// ([`legal::posed`], else a listing).
    pub codes: &'a [u32],
}

/// The planner: the working store, `derived` and `Scratch`, allocated once.
pub struct Planner {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Default for Planner {
    fn default() -> Self {
        Self::new()
    }
}

impl Planner {
    /// The work buffers: every allocation a plan ever needs happens here.
    pub fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// Scores `root`'s options and picks one. Allocates nothing.
    ///
    /// Option `i` is scored by `cfg.sims_per_option` simulations; simulation
    /// `j` answers its decisions with `rollout`, restored with `clone_from`
    /// before each simulation so every simulation starts from the caller's
    /// policy, and seeded by [`sim_seed`].
    pub fn plan<P: Policy + Clone>(&mut self, root: &mut Root<'_>, cfg: &Cfg, rollout: &P) -> Plan {
        let mut plan = Plan::default();
        let n = options(root, cfg);
        let answerer = usize::from(root.dec.answerer).min(SEATS - 1);
        if n == 0 || cfg.sims_per_option == 0 {
            return plan;
        }
        let mut pol = rollout.clone();
        for i in 0..n {
            for j in 0..cfg.sims_per_option {
                let leaf = self.sim(root, cfg, i as u16, j, rollout, &mut pol);
                for (sum, v) in plan.value[i].iter_mut().zip(leaf.value) {
                    *sum += v;
                }
                plan.decisions += leaf.decisions;
                plan.ended += u32::from(leaf.ended);
                plan.sims += 1;
            }
        }
        // Every option has the same denominator, so the highest mean is the
        // highest sum; the strict comparison keeps the lowest index on a tie.
        let mut best = 0usize;
        for i in 1..n {
            if plan.value[i][answerer] > plan.value[best][answerer] {
                best = i;
            }
        }
        plan.choice = best as u16;
        plan
    }

    /// One simulation: make the child, apply option `option`, roll out, read
    /// the leaf, drop the child.
    fn sim<P: Policy + Clone>(
        &mut self,
        root: &mut Root<'_>,
        cfg: &Cfg,
        option: u16,
        sim: u16,
        rollout: &P,
        pol: &mut P,
    ) -> Leaf {
        pol.clone_from(rollout);
        let seed = sim_seed(cfg.seed, option, sim);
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
                };
                let o = w.apply_option::<NoJournal>(tag, option);
                w.roll_out(cfg, o, seed, pol)
            }
            Child::Mark => {
                let Ok(h) = open_mark::<Undo, (), St>(&mut *root.g, &()) else {
                    return Leaf::default();
                };
                let leaf = {
                    let mut w = Walk {
                        g: &mut *root.g,
                        d: &mut *root.d,
                        x: &mut *root.x,
                        program,
                    };
                    let o = w.apply_option::<Undo>(tag, option);
                    w.roll_out(cfg, o, seed, pol)
                };
                // Drop the child: roll the mark back, then re-pose the root
                // (the rollback re-bumped the tag it restored).
                let mut keeps = [Event::ZERO; SEATS];
                if rollback::<Undo, (), St>(root.g, root.d, &mut (), h, &mut keeps, &[]).is_ok() {
                    let posed = {
                        let mut w = Walk {
                            g: &mut *root.g,
                            d: &mut *root.d,
                            x: &mut *root.x,
                            program,
                        };
                        w.re_pose()
                    };
                    if let Some(dec) = posed {
                        root.dec = dec;
                    }
                }
                leaf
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
/// root's own under [`Child::Mark`].
struct Walk<'a> {
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    program: &'a dyn Program,
}

impl Walk<'_> {
    /// Applies the answer `ans` (an index into the posed list) to `tag`.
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
    /// reads derived numbers.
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
        answer_with_names(
            pol,
            &mut *self.g,
            chars,
            dec,
            codes,
            cx,
            self.program.choosable_names(),
        )
    }

    /// Answers every decision from `o` with `pol` until `cfg.horizon`
    /// decisions are posed or the game ends, then reads the leaf. A step or
    /// apply error ends the simulation where it stopped (a measuring tool
    /// never aborts a whole plan for one bad rollout).
    fn roll_out<P: Policy + ?Sized>(
        &mut self,
        cfg: &Cfg,
        mut o: Option<Outcome>,
        seed: u64,
        pol: &mut P,
    ) -> Leaf {
        let mut codes = [0u32; CODES];
        let mut leaf = Leaf::default();
        let mut ordinal = 0u32;
        while let Some(Outcome::Decision(dec)) = o {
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
            o = self.apply_option::<NoJournal>(dec.tag, ans);
        }
        leaf.ended = matches!(o, Some(Outcome::Over));
        leaf.value = leaf_value(self.g, leaf.ended);
        leaf
    }
}

/// How many of `root`'s options this cfg scores.
fn options(root: &Root<'_>, cfg: &Cfg) -> usize {
    usize::from(root.dec.count)
        .min(root.codes.len())
        .min(usize::from(cfg.max_options))
        .min(MAX_OPTIONS)
}

/// The simulation's policy seed: `splitmix64` of the cfg seed, the option and
/// the simulation, folded as `splitmix64(seed ^ (option << 32) ^ sim)`.
///
/// `splitmix64` here is the standard finaliser applied to that one word (add
/// `0x9e37_79b9_7f4a_7c15`, then the two multiply-and-shift rounds), a pure
/// function, so the same `(seed, option, sim)` gives the same rollout wherever
/// a plan runs.
pub fn sim_seed(seed: u64, option: u16, sim: u16) -> u64 {
    let mut z = seed ^ (u64::from(option) << 32) ^ u64::from(sim);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A leaf's value: `[i64; SEATS]`, one entry per absolute seat.
///
/// The game is over: the pot split evenly among the winners (CR 104.2a), `0`
/// to a seat that has left (CR 800.4a), and the pot split evenly among the
/// live seats on a draw, which the header's empty winners mark means (CR
/// 104.4a). Otherwise: each live seat's share of the total live life, scaled
/// to the pot, a seat's negative life counting as none.
fn leaf_value(g: &St, over: bool) -> [i64; SEATS] {
    let at = |o: usize| g.header.seat_fields.get(o).copied().unwrap_or(0);
    let left = at(offset_of!(SeatHeader, left));
    let live = all_live() & !left;
    let mut v = [0i64; SEATS];
    if over {
        let winners = at(offset_of!(SeatHeader, winners)) & live;
        let side = if winners == 0 { live } else { winners };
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

/// Every seat of this layout as a bit mask.
const fn all_live() -> u8 {
    ((1u16 << SEATS) - 1) as u8
}
