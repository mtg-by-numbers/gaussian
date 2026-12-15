//! `gx-search::sim::walk`: answer every decision with the base policy until a
//! searched point, the game's end, a frame with no handler, or the decision
//! cap.
//!
//! The walk is what makes a simulation faithful rather than a rollout: it
//! answers every decision the game poses on the way — mana windows and
//! announcements included (D1 (b): the base policy owns them) — and stops
//! *before* the decisions a search scores, which it leaves to the caller.
//!
//! The searched point (D1 (b)) is a decision with at least two legal actions
//! that is one of
//! - `Priority` (CR 117.3d);
//! - a `Choose` with [`Topic::Target`] (CR 601.2c);
//! - the first `DeclareAttackers` or `DeclareBlockers` decision of a
//!   declaration, which is the one whose `(kind, answerer, frame)` differs
//!   from the previous decision's (CR 508.1, 509.1).
//!
//! `stop_at` is a seat mask: flat stops at the searching seat's points, the
//! tree at any seat's. Nothing in the walk is journalled (`NoJournal`): a
//! world is forked per simulation and dropped, never rolled back.
//!
//! [`settle`] is the walk without stops, used where a leaf is scored: a leaf
//! read at the walk's point sees a just-cast spell still on the stack, its card
//! gone from hand and the spell worth nothing (audit F9), so `Config::leaf_settle`
//! answers on with the same policies until the stack is empty or the turn ends.
//!
//! A walked decision with one legal action is offered to the policy's
//! [`Policy::forced`] hook first: when it takes it (`heuristic` and `hbot` take
//! a priority decision whose only action is the pass), the answer is 0 with no
//! view built and no `choose`, and the policy has kept its memory as the ask
//! would have. The `chars` pull a `needs_chars` policy is charged still runs,
//! so the world is the one the ask would have left. At 100 simulations with the
//! `hbot` walk, such passes are 88% of the decisions walked, and skipping their
//! asks saves 6.8% of a search's instructions with every answer unchanged.

use gx_core::control::DecisionKind as Kind;
use gx_core::control::step::id as step_id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, Topic, apply, step,
};
use gx_core::legal;
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::{Board, SeatView};
use gx_policy::repeat::TurnHistory;
use gx_policy::seed::{self, tag};
use gx_policy::{Ctx as PolCtx, Policy, answer_with_names};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_state::zone;
use gx_view::ce::part::Program;

// `super::super`, not `crate`: tests/dup_rollouts compiles this file inside a module.
use super::super::determinise::{Dv, St};

use super::world::World;
use super::{CODES, SEATS, SearchCtx, Settle};

/// What one walk did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tallies {
    /// Decisions answered by the base policy.
    pub decisions: u32,
    /// Turn boundaries the walk crossed.
    pub turns: u32,
}

/// Where a walk stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// A searched point, left unanswered for the caller to search or score.
    Searched(Decision),
    /// The game ended.
    Over,
    /// The decision cap was reached; the leaf is scored here.
    Capped,
    /// An apply error or a frame with no handler.
    Stalled,
}

impl At {
    /// Whether the walk reached a position worth scoring.
    pub fn scored(&self) -> bool {
        !matches!(self, At::Stalled)
    }
}

/// A walk's settings: whose searched points stop it, and how many decisions
/// it may answer before it is [`At::Capped`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkCfg {
    /// The seats whose searched points stop the walk, as a mask.
    pub stop_at: u8,
    /// Decisions the walk may answer.
    pub cap: u32,
}

impl WalkCfg {
    /// A walk that stops only at `seat`'s searched points, capped at `cap`
    /// decisions.
    pub const fn at(seat: u8, cap: u32) -> Self {
        Self {
            stop_at: seat_bit(seat),
            cap,
        }
    }
}

/// Seat `s`'s bit, or none for a seat this four-seat layout does not have.
const fn seat_bit(s: u8) -> u8 {
    if s < SEATS as u8 { 1 << s } else { 0 }
}

/// What a walk reached, and what it did on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    /// Where it stopped.
    pub at: At,
    /// The walk's counts.
    pub tallies: Tallies,
}

/// The legal list of `dec` in this world: the `Scratch`'s posed list when it
/// still holds it, else a listing (as `playout` and the benches list one).
pub(crate) fn list_codes(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn Program,
    dec: &Decision,
    out: &mut [u32; CODES],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

/// The three working buffers of a world, lent together so [`ask_parts`] takes
/// one argument and a caller can still lend its `codes`.
pub(crate) struct Parts<'a> {
    pub(crate) g: &'a mut St,
    pub(crate) d: &'a mut Dv,
    pub(crate) x: &'a mut Scratch,
}

impl Parts<'_> {
    /// The same buffers, lent on for one call.
    pub(crate) fn lend(&mut self) -> Parts<'_> {
        Parts {
            g: &mut *self.g,
            d: &mut *self.d,
            x: &mut *self.x,
        }
    }
}

/// A searched root's place in the searching seat's turn history (CR 732.2a,
/// 104.4b): the turn, the stack depth and the seat-view state key it was
/// observed at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RootKey {
    turn: u32,
    stack: usize,
    key: u64,
}

impl RootKey {
    /// Observes the priority root `dec` of the world `w` in `hist` and returns
    /// where it stands; `None` for any other decision. The searched seat's
    /// walk policies start every simulation empty, so this history, kept by
    /// the searcher across a game's roots, is the only one that sees the
    /// seat's real choices: a candidate that led back to a state seen this
    /// turn is dropped ([`Self::banned`]), however often an action that
    /// changes the state is chosen.
    pub(crate) fn observe(
        w: &mut World,
        program: &dyn Program,
        hist: &mut TurnHistory,
        dec: &Decision,
    ) -> Option<Self> {
        let parts = Parts {
            g: &mut w.g,
            d: &mut w.d,
            x: &mut w.x,
        };
        Self::observe_in(parts, program, hist, dec)
    }

    /// [`Self::observe`] over the three buffers.
    pub(crate) fn observe_in(
        Parts { g, d, x }: Parts<'_>,
        program: &dyn Program,
        hist: &mut TurnHistory,
        dec: &Decision,
    ) -> Option<Self> {
        if dec.kind != Kind::Priority {
            return None;
        }
        let chars = match gx_view::chars::pull(&*g, &mut *d, &program, &mut *x) {
            Ok(_) => Some(gx_view::derive::Buffer::view(&*d)),
            Err(_) => None,
        };
        let v = SeatView::new(Board::new(g, chars), dec.answerer);
        let key = hist.observe(&v);
        Some(Self {
            turn: v.turn(),
            stack: v.stack_len(),
            key,
        })
    }

    /// Whether `code` returned to a state seen this turn.
    pub(crate) fn banned(&self, hist: &TurnHistory, code: u32) -> bool {
        hist.is_banned(self.key, code)
    }

    /// The base answer `base` (an index of `codes`), or the pass when it is
    /// banned.
    pub(crate) fn lead(&self, hist: &TurnHistory, codes: &[u32], base: u16) -> u16 {
        let banned = codes
            .get(usize::from(base))
            .is_some_and(|&c| self.banned(hist, c));
        if !banned {
            return base;
        }
        codes
            .iter()
            .position(|&c| class_of(c) == class::PASS)
            .map_or(base, |i| i as u16)
    }

    /// Records the root's final `choice` when it is an action, not the pass.
    pub(crate) fn record(&self, hist: &mut TurnHistory, codes: &[u32], choice: u16) {
        if let Some(&c) = codes.get(usize::from(choice))
            && class_of(c) != class::PASS
        {
            hist.record(self.turn, self.stack, self.key, c);
        }
    }
}

/// Asks `pol` for one decision, pulling `chars` first when the policy reads
/// derived numbers.
#[inline(never)]
pub(crate) fn ask<P: Policy + ?Sized>(
    w: &mut World,
    program: &dyn Program,
    pol: &mut P,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> u16 {
    let parts = Parts {
        g: &mut w.g,
        d: &mut w.d,
        x: &mut w.x,
    };
    ask_parts(parts, program, pol, dec, codes, cx)
}

/// [`ask`] over the three buffers separately, so a caller holding a [`World`]
/// can lend its `codes` while it asks.
#[inline(never)]
pub(crate) fn ask_parts<P: Policy + ?Sized>(
    parts: Parts<'_>,
    program: &dyn Program,
    pol: &mut P,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> u16 {
    let Parts { g, d, x } = parts;
    let chars = if pol.info().needs_chars {
        match gx_view::chars::pull(&*g, &mut *d, &program, &mut *x) {
            Ok(_) => Some(gx_view::derive::Buffer::view(&*d)),
            Err(_) => None,
        }
    } else {
        None
    };
    answer_with_names(
        pol,
        &mut *g,
        chars,
        dec,
        codes,
        cx,
        program.choosable_names(),
    )
}

/// [`ask_parts`] for a walked decision: one with a single legal action that
/// the policy's [`Policy::forced`] hook takes is answered 0 without a view or
/// a `choose`, after the same `chars` pull [`ask_parts`] would have made, so
/// the world and the policy's memory are what the ask would have left.
fn ask_walked<P: Policy + ?Sized>(
    parts: Parts<'_>,
    program: &dyn Program,
    pol: &mut P,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> u16 {
    if dec.count == 1 && pol.forced(dec.kind) {
        if pol.info().needs_chars {
            let Parts { g, d, x } = parts;
            let _ = gx_view::chars::pull(&*g, &mut *d, &program, &mut *x);
        }
        return 0;
    }
    ask_parts(parts, program, pol, dec, codes, cx)
}

/// Applies answer `ans` at `tag`; on a stale tag, re-poses with `step` and
/// tries once more (04 "Flow": a caller that reaches a decision through a
/// copy can hold a tag the derived generation no longer has).
pub(crate) fn answer(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn Program,
    tag: u32,
    ans: u16,
) -> Option<Outcome> {
    match apply_at(g, d, x, program, tag, ans) {
        Ok(o) => Some(o),
        Err(StepError::Stale) => {
            let dec = re_pose(g, d, x, program)?;
            apply_at(g, d, x, program, dec.tag, ans).ok()
        }
        Err(_) => None,
    }
}

/// `apply` in the walk's world, on [`NoJournal`].
fn apply_at(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn Program,
    tag: u32,
    ans: u16,
) -> Result<Outcome, StepError> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, tag, ans)
}

/// `step` re-poses the pending decision, returning it with its current tag.
fn re_pose(g: &mut St, d: &mut Dv, x: &mut Scratch, program: &dyn Program) -> Option<Decision> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    match step::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env) {
        Ok(Outcome::Decision(dec)) => Some(dec),
        _ => None,
    }
}

/// The searched-point rule of this module's header.
pub fn searched(dec: &Decision, prev: Option<(DecisionKind, u8, u16)>) -> bool {
    if dec.count < 2 {
        return false;
    }
    match dec.kind {
        DecisionKind::Priority => true,
        DecisionKind::Choose => dec.topic == Topic::Target,
        DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
            prev != Some((dec.kind, dec.answerer, dec.frame))
        }
        _ => false,
    }
}

/// Whether a searched point is one `skip_pass` does not search: a priority
/// decision outside a main phase (CR 505.1) with an empty stack (CR 117.3a)
/// where the base answer `base` (an index into `codes`) is the pass.
pub fn skippable(g: &mut St, dec: &Decision, codes: &[u32], base: u16) -> bool {
    if dec.kind != DecisionKind::Priority {
        return false;
    }
    let step = EmitStore::regions(&mut *g).turn_plan.cursor;
    if step == step_id::MAIN1 || step == step_id::MAIN2 {
        return false;
    }
    g.zone_slots(zone::stack(SEATS)).is_empty()
        && codes
            .get(usize::from(base))
            .is_some_and(|&c| decode(c) == Action::Pass)
}

/// Whether a searched point is one `land_first` does not search: a priority
/// decision whose base answer `base` (an index into `codes`) plays a land
/// (CR 305.1). The engine lists a land play only where one may be made (a
/// main phase of the seat's own turn with an empty stack and a land play
/// left, CR 305.2, 505.6b), so the answer alone says it.
pub fn land_first(dec: &Decision, codes: &[u32], base: u16) -> bool {
    dec.kind == DecisionKind::Priority
        && codes
            .get(usize::from(base))
            .is_some_and(|&c| matches!(decode(c), Action::PlayLand { .. }))
}

/// [`walk`] that plays the base answer at every [`skippable`] searched point
/// instead of stopping there (`Config::skip_pass`), and walks on. The decision
/// cap and the tallies span the whole run; the second value counts the points
/// played. The seat's own policy answers, as `walk` would have.
pub fn walk_skipping<P: Policy>(
    w: &mut World,
    pols: &mut [P; SEATS],
    program: &dyn Program,
    cx: &SearchCtx,
    j: u32,
    from: Outcome,
    cfg: &WalkCfg,
) -> (Reached, u32) {
    let seed = seed::stream(cx.seed, tag::SIMULATION, j as u64);
    let (mut spent, mut turns, mut skipped) = (0u32, 0u32, 0u32);
    let (mut o, mut c) = (from, *cfg);
    loop {
        c.cap = cfg.cap.saturating_sub(spent);
        let mut r = walk(w, pols, program, cx, j, o, &c);
        r.tallies.decisions += spent;
        r.tallies.turns += turns;
        let At::Searched(d) = r.at else {
            return (r, skipped);
        };
        let n = list_codes(&mut w.g, &mut w.d, &mut w.x, program, &d, &mut w.codes);
        let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
        let pcx = PolCtx {
            seed,
            seat: d.answerer,
            ordinal: r.tallies.decisions,
            turn,
        };
        let parts = Parts {
            g: &mut w.g,
            d: &mut w.d,
            x: &mut w.x,
        };
        let base = ask_parts(
            parts,
            program,
            &mut pols[usize::from(d.answerer)],
            &d,
            &w.codes[..n],
            &pcx,
        );
        if !skippable(&mut w.g, &d, &w.codes[..n], base) {
            return (r, skipped);
        }
        let Some(next) = answer(&mut w.g, &mut w.d, &mut w.x, program, d.tag, base) else {
            r.at = At::Stalled;
            return (r, skipped);
        };
        skipped += 1;
        spent = r.tallies.decisions + 1;
        turns = r.tallies.turns;
        if matches!(next, Outcome::Decision(_))
            && EmitStore::regions(&mut *w.g).turn_plan.turn_no != turn
        {
            turns += 1;
        }
        o = next;
    }
}

/// Walks `w` from `from` (the outcome that applying the root action returned)
/// with the base policy, simulation `j` of `cx`, until a searched point of a
/// seat in `cfg.stop_at`, the game's end, a halt, or `cfg.cap` decisions
/// answered. A searched point wins over the cap it sits at: the walk never
/// answers more than `cfg.cap` decisions either way.
///
/// Every seat's policy is one clone of the caller's, and the `Ctx` seed is
/// `stream(cx.seed, SIMULATION, j)` (the caller has already reset the
/// policies with it). `ordinal` counts the decisions this walk answers.
pub fn walk<P: Policy>(
    w: &mut World,
    pols: &mut [P; SEATS],
    program: &dyn Program,
    cx: &SearchCtx,
    j: u32,
    from: Outcome,
    cfg: &WalkCfg,
) -> Reached {
    let seed = seed::stream(cx.seed, tag::SIMULATION, j as u64);
    let mut tallies = Tallies::default();
    let mut prev: Option<(DecisionKind, u8, u16)> = None;
    let mut last_turn: Option<u32> = None;
    let mut o = from;
    loop {
        let dec = match o {
            Outcome::Decision(dec) => dec,
            Outcome::Over => {
                return Reached {
                    at: At::Over,
                    tallies,
                };
            }
            Outcome::Halt(_) => {
                return Reached {
                    at: At::Stalled,
                    tallies,
                };
            }
        };
        let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
        if last_turn.is_some_and(|t| t != turn) {
            tallies.turns += 1;
        }
        last_turn = Some(turn);
        if cfg.stop_at & seat_bit(dec.answerer) != 0 && searched(&dec, prev) {
            return Reached {
                at: At::Searched(dec),
                tallies,
            };
        }
        if tallies.decisions >= cfg.cap {
            return Reached {
                at: At::Capped,
                tallies,
            };
        }
        let Some(pol) = pols.get_mut(usize::from(dec.answerer)) else {
            return Reached {
                at: At::Stalled,
                tallies,
            };
        };
        let n = list_codes(&mut w.g, &mut w.d, &mut w.x, program, &dec, &mut w.codes);
        let pcx = PolCtx {
            seed,
            seat: dec.answerer,
            ordinal: tallies.decisions,
            turn,
        };
        let ans = ask_walked(
            Parts {
                g: &mut w.g,
                d: &mut w.d,
                x: &mut w.x,
            },
            program,
            pol,
            &dec,
            &w.codes[..n],
            &pcx,
        );
        prev = Some((dec.kind, dec.answerer, dec.frame));
        tallies.decisions += 1;
        o = match answer(&mut w.g, &mut w.d, &mut w.x, program, dec.tag, ans) {
            Some(o) => o,
            None => {
                return Reached {
                    at: At::Stalled,
                    tallies,
                };
            }
        };
    }
}

/// Whether the stacked objects are resolved (the stack zone is empty).
pub(crate) fn stack_empty(w: &World) -> bool {
    w.g.zone_slots(zone::stack(SEATS)).is_empty()
}

/// Answers from `dec` with the base policy, every decision and no stops,
/// until `mode`'s condition holds at a posed decision, the game ends, a halt
/// stops it, or `cap` decisions are answered. [`Settle::None`] returns at once
/// at `dec`, and a settle that stops on its condition returns the decision it
/// stopped at ([`At::Searched`]) so the caller scores the leaf there.
///
/// The policy context is `walk`'s: `seed` is the simulation's
/// `stream(cx.seed, SIMULATION, j)`, one clone per seat from the caller's
/// (already reset for simulation `j`), and `ordinal` counts the decisions this
/// settle answers. Reads and writes only `w`, whose seated policies are the
/// caller's for simulation `j`.
pub fn settle<P: Policy>(
    w: &mut World,
    pols: &mut [P; SEATS],
    program: &dyn Program,
    seed: u64,
    dec: Decision,
    mode: Settle,
    cap: u32,
) -> Reached {
    let mut tallies = Tallies::default();
    if mode == Settle::None {
        return Reached {
            at: At::Searched(dec),
            tallies,
        };
    }
    let start_turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
    let mut last_turn = start_turn;
    let mut o = Outcome::Decision(dec);
    loop {
        let dec = match o {
            Outcome::Decision(dec) => dec,
            Outcome::Over => {
                return Reached {
                    at: At::Over,
                    tallies,
                };
            }
            Outcome::Halt(_) => {
                return Reached {
                    at: At::Stalled,
                    tallies,
                };
            }
        };
        let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
        if turn != last_turn {
            tallies.turns += 1;
            last_turn = turn;
        }
        let settled = match mode {
            Settle::Stack => stack_empty(w),
            Settle::Turn => turn != start_turn,
            Settle::Turns(n) => tallies.turns >= u32::from(n),
            Settle::None => true,
        };
        if settled {
            return Reached {
                at: At::Searched(dec),
                tallies,
            };
        }
        if tallies.decisions >= cap {
            return Reached {
                at: At::Capped,
                tallies,
            };
        }
        let Some(pol) = pols.get_mut(usize::from(dec.answerer)) else {
            return Reached {
                at: At::Stalled,
                tallies,
            };
        };
        let n = list_codes(&mut w.g, &mut w.d, &mut w.x, program, &dec, &mut w.codes);
        let pcx = PolCtx {
            seed,
            seat: dec.answerer,
            ordinal: tallies.decisions,
            turn,
        };
        let ans = ask_walked(
            Parts {
                g: &mut w.g,
                d: &mut w.d,
                x: &mut w.x,
            },
            program,
            pol,
            &dec,
            &w.codes[..n],
            &pcx,
        );
        tallies.decisions += 1;
        o = match answer(&mut w.g, &mut w.d, &mut w.x, program, dec.tag, ans) {
            Some(o) => o,
            None => {
                return Reached {
                    at: At::Stalled,
                    tallies,
                };
            }
        };
    }
}
