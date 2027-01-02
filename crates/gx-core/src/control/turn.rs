//! `gx-core::control::turn`: Turn (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [500 to 505](../../../../docs/rules/500-505-turn-beginning-main.md).
//!
//! The `Game` frame pushes each `Turn` at pc 0 with `turn_no`, `active` and
//! flags bit 0 for an extra turn (CR 500.7). The handler emits `TurnBegin`,
//! then walks the turn plan: each time it is the top frame it picks the next
//! entry and pushes one `Step` frame for it ([`super::step`]); with nothing
//! left it pops itself and `Game` pushes the next turn.
//!
//! **Plan walk.** The base list is [`step::BASE`] (CR 500.1). Each
//! inserted entry (`AddStep`, CR 500.8 to 500.10) runs after the next node
//! that completes the id it follows: an effect adds it after the step or
//! phase that is running, so that is the one, whatever other entries wait or
//! are over. Only the second entry of a pair ("a combat phase, then a main
//! phase") waits for the first ([`mate`]). After a node completes (a base
//! step, an inserted step, a step of an inserted phase, or an inserted phase
//! as a whole) the entries that follow it run, newest first, each followed by
//! its own, and then the walk goes back up; an entry with [`step::PHASE`] set runs every
//! step of that phase. The active seat's skip bits (500.11) drop its next
//! untap, upkeep or draw step or combat phase, base or inserted, or its next
//! turn, and clear as they are used; a skipped or dropped step leaves the
//! position where it was, so nothing queued after it runs but the main phase of
//! a pair whose combat is skipped. Declare blockers
//! and combat damage are dropped when no creature attacks (508.8); the
//! starting seat skips the first draw at two seats (103.8a).
//!
//! **Position.** The frame's `pc` holds the next base index (low byte) and
//! the last completed node (high byte: a step id, [`ENTRY`] plus an
//! inserted index, [`PSTEP`] plus a phase entry and its step, or
//! [`LAST_NONE`]). Its `taken` byte holds the mask of inserted entries
//! already taken and `phase_at` the phase entry in progress (entry index +
//! 1 in the high nibble, next step offset in the low), read as one u16.
//! Flags bit 1 marks `TurnBegin` done. 04's prose does not describe the
//! `pc` encoding yet (handoff, doc conflicts).

use core::mem::offset_of;

use gx_prog::spell::tally::{span, turn_began};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit, plan_entry, tally};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};

use super::step::{self, BASE, PHASE, Proposed, id, steps_of};
use super::{Ctx, Flow, FrameRef, GameStore, StepError, priority};

const ACTIVE: usize = offset_of!(FrameTurn, active);
const FLAGS: usize = offset_of!(FrameTurn, flags);
const RESERVE: usize = offset_of!(FrameTurn, taken);
const TURN_NO: usize = offset_of!(FrameTurn, turn_no);
const MAINS: usize = offset_of!(FrameTurn, mains);

/// `Turn` frame flag bits (04-frame-turn.toml `flags`).
pub mod flag {
    /// An extra turn taken from the plan's queue (CR 500.7).
    pub const EXTRA: u8 = 1;
    /// `TurnBegin` has been proposed (and the stage moved on).
    pub const BEGUN: u8 = 2;
    /// A `TurnBegin` or a `CeEnd` batch of this turn start went into a
    /// `Replace` frame: the next run re-checks whether the turn happened (the
    /// plan's turn number) and finishes, or drops the turn.
    pub const PROPOSED: u8 = 4;
    /// Where the tag of an extra turn sits that a delayed trigger waits for (four bits, 0 for none):
    /// `trigger::its_turn`.
    pub const TAG_SHIFT: u8 = 4;
}

/// The turn plan's skip bits (`SkipNext` operand, CR 500.11).
pub mod skip {
    /// The next untap step.
    pub const UNTAP: u8 = 0;
    /// The next upkeep step.
    pub const UPKEEP: u8 = 1;
    /// The next draw step.
    pub const DRAW: u8 = 2;
    /// The next combat phase.
    pub const COMBAT: u8 = 3;
    /// The next turn.
    pub const TURN: u8 = 4;
}

/// The position's "last completed" byte before any step has run.
pub const LAST_NONE: u8 = 0xFF;
/// The "last completed" byte for inserted entry `e`, run to its end, is
/// `ENTRY | e`.
pub const ENTRY: u8 = 0x40;
/// The "last completed" byte for step `s` of the inserted phase entry `j`
/// in progress is `PSTEP | j << 4 | s`; step [`BEGUN`] marks the phase begun
/// with no step run yet.
pub const PSTEP: u8 = 0x80;
/// The step nibble of a phase entry begun with no step run.
pub const BEGUN: u8 = 0x0E;

/// Where the walk is (the frame's `pc` and reserve bytes).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pos {
    /// Index of the next base step.
    pub base: u8,
    /// The last completed plan node: a base step id, [`ENTRY`] `| e`,
    /// [`PSTEP`] `| j << 4 | s`, or [`LAST_NONE`].
    pub last: u8,
    /// Inserted entries already taken (bit per entry).
    pub done: u8,
    /// The phase entry in progress: `(e + 1) << 4 | next step offset`, or 0.
    pub prog: u8,
}

/// The turn plan as the walk reads it.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    /// The active seat's packed 3-bit skip counts (CR 500.11, 614.10a).
    pub skips: u16,
    /// Inserted entries in use.
    pub n_ins: u8,
    /// Inserted entries ([`plan_entry`]): step or phase id, then the id it follows.
    pub inserted: [u8; 16],
    /// CR 103.8a: this turn skips its draw step.
    pub no_first_draw: bool,
    /// CR 508.8: whether any creature attacks this combat.
    pub attackers: bool,
}

/// What the walk does next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    /// Push a `Step` frame for this step id.
    Push(u8),
    /// A skip bit was used: clear it, then walk on.
    Skip(u8),
    /// The inserted entry to run next waits more than once: `Edit::Split` it
    /// ([`Pos::split`]), then walk on.
    Split(plan_entry::Edit),
    /// The turn is over.
    End,
}

fn ins(p: &Plan, e: u8) -> (u8, u8) {
    let (id, after, _) = plan_entry::get(&p.inserted, e);
    (id, after)
}

impl Pos {
    /// The position with entry `e` numbered `to(e)`: the entry in progress and
    /// the last completed node; `done` is the caller's.
    fn renumbered(self, done: u8, to: impl Fn(u8) -> u8) -> Self {
        let mut pos = Self { done, ..self };
        if let Some(j) = (self.prog >> 4).checked_sub(1) {
            pos.prog = (to(j) + 1) << 4 | self.prog & 0x0f;
        }
        if self.last == LAST_NONE {
        } else if self.last & PSTEP != 0 {
            pos.last = PSTEP | to(self.last >> 4 & 7) << 4 | self.last & 0x0f;
        } else if self.last & ENTRY != 0 {
            pos.last = ENTRY | to(self.last & 7);
        }
        pos
    }

    /// The position once the entries of `mask` are out of the plan.
    #[must_use]
    pub fn without(self, mask: u8) -> Self {
        let to = |e: u8| e - (mask & ((1 << e) - 1)).count_ones() as u8;
        let left = (0..8).filter(|&e| self.done & !mask & (1 << e) != 0);
        self.renumbered(left.fold(0, |m, e| m | 1 << to(e)), to)
    }

    /// The position once `k` entries stand on their own after entry `e + k - 1`.
    #[must_use]
    pub fn split(self, e: u8, k: u8) -> Self {
        let to = |x: u8| if x >= e + k { (x + k) & 7 } else { x };
        let low = (1u8 << e) - 1;
        self.renumbered(self.done & low | (self.done & !low) << k, to)
    }
}

fn n_ins(p: &Plan) -> u8 {
    p.n_ins.min(8)
}

/// The entry that entry `e` was added together with and follows (CR 500.8):
/// the one just before it, when `e` follows that one's id and is of another
/// kind. Of two phases that is the main phase of a "combat, then main" pair
/// alone: a combat phase added in a main phase follows the one that is running,
/// though the main phase of an older pair stands just before it, and a step added
/// after a phase follows the one that is running, though an older entry of that
/// phase's kind stands just before it. An entry of
/// the kind it follows ("another combat after this one", a second combat damage
/// step) has none either.
fn mate(p: &Plan, e: u8) -> Option<u8> {
    e.checked_sub(1).filter(|&m| pairs(p, e, m))
}

/// Whether entry `m`, standing just before entry `e`, is its [`mate`].
fn pairs(p: &Plan, e: u8, m: u8) -> bool {
    let (id, after) = ins(p, e);
    // Engine point (CR 500.8): wrong, a new combat waits for an older pair's main phase.
    // Engine point (CR 500.8): wrong, a new step waits for an older added phase.
    let pair = is_main(id)
        || after & PHASE == 0
        || id & PHASE == 0 && gx_state::mutant::on("added-step-waits-for-an-older-phase")
        || gx_state::mutant::on("added-combat-waits-for-an-older-main");
    pair && id != after && ins(p, m).0 == after
}

/// Whether entry id `s` is a main phase, of either kind.
fn is_main(s: u8) -> bool {
    matches!(s & !PHASE, step::phase::MAIN1 | step::phase::MAIN2) && s & PHASE != 0
}

/// Entry `e` and the entries that wait for it alone, a bit each: what goes
/// when `e` does not happen (CR 500.11).
fn with_mates(p: &Plan, e: u8) -> u8 {
    let next = (e + 1..n_ins(p)).take_while(|&k| mate(p, k).is_some());
    next.fold(1 << e, |m, k| m | 1 << k)
}

/// The ids node `last` completes: a step, then its phase when a base step
/// closes it.
fn node(last: u8, p: &Plan) -> [u8; 2] {
    const NONE: u8 = LAST_NONE;
    if last == LAST_NONE {
        return [NONE; 2];
    }
    if last & PSTEP != 0 {
        let s = last & 0x0f;
        return [if s == BEGUN { NONE } else { s }, NONE];
    }
    if last & ENTRY != 0 {
        return [ins(p, last & 7).0, NONE];
    }
    let ph = step::phase_of(last);
    let closes = steps_of(ph).1 == last;
    [last, if closes { PHASE | ph } else { NONE }]
}

/// The next inserted entry to run right after node `pos.last`: the newest
/// one not yet taken that follows an id the node completes (CR 500.8, 500.9)
/// and does not wait for its [`mate`]; the entries after the step before
/// those after its phase. An entry is added while what it follows runs, so
/// the first node to complete that id is that one. A turn with no inserted
/// entry pays one test.
#[inline]
pub fn child(pos: &Pos, p: &Plan) -> Option<u8> {
    if p.n_ins == 0 {
        return None;
    }
    waiting_child(pos, p)
}

/// [`child`] of a turn that has inserted entries.
#[cold]
#[inline(never)]
fn waiting_child(pos: &Pos, p: &Plan) -> Option<u8> {
    let left = |e: u8| pos.done & (1 << e) == 0;
    // Engine point (CR 510.4, 500.8): wrong, an entry added while an older
    // added phase waits runs in that phase, not in the one that is running.
    let waits = |e: u8| {
        mate(p, e).is_some_and(left)
            || gx_state::mutant::on("added-step-joins-the-waiting-phase")
                && (0..e).any(|j| left(j) && ins(p, j).0 & PHASE != 0)
    };
    for want in node(pos.last, p).into_iter().filter(|&w| w != LAST_NONE) {
        let hit = (0..n_ins(p))
            .rev()
            .find(|&e| left(e) && ins(p, e).1 == want && !waits(e));
        if hit.is_some() {
            return hit;
        }
    }
    None
}

/// Whether an entry added after `k` still waits to follow it.
fn awaited(pos: &Pos, p: &Plan, k: u8) -> bool {
    let id = ins(p, k).0;
    let waits = |w: u8| pos.done & (1 << w) == 0 && ins(p, w).1 == id;
    (k + 1..n_ins(p)).any(|w| waits(w) && mate(p, w).is_none_or(|m| m == k))
}

/// The entries that are over, a bit each: run or passed over, not in progress,
/// and with nothing that waits for them. An entry between two others stays until
/// the later one runs when that one would take the earlier for its [`mate`]. Of
/// equal ones that ran before an entry that waits for such a phase, it follows
/// the newest: the others are over.
#[cold]
#[inline(never)]
pub fn over(pos: &Pos, p: &Plan) -> u8 {
    let used = |e: u8| pos.done & (1 << e) != 0;
    let here = |e: u8| {
        (pos.prog >> 4).checked_sub(1) == Some(e)
            || pos.last != LAST_NONE
                && (pos.last & PSTEP != 0 && pos.last >> 4 & 7 == e
                    || pos.last & (PSTEP | ENTRY) == ENTRY && pos.last & 7 == e)
    };
    let follows = |w: u8, e: u8| {
        let ran = |k: u8| used(k) && ins(p, k).0 == ins(p, e).0;
        !used(w)
            && ins(p, w).1 == ins(p, e).0
            && match mate(p, w) {
                Some(m) => m == e,
                None => !(e + 1..w).any(ran),
            }
    };
    let awaited = |e: u8| (e + 1..n_ins(p)).any(|w| follows(w, e));
    // Engine point (CR 500.8): wrong, an added phase is forgotten while another waits to follow it.
    let kept = |e: u8| awaited(e) && !gx_state::mutant::on("awaited-phase-is-forgotten");
    let done = |e: u8| used(e) && !here(e) && !kept(e);
    let place = |e: u8| {
        let before = (0..e).rev().find(|&k| !done(k));
        before.is_some_and(|k| pairs(p, e + 1, k))
    };
    (0..n_ins(p))
        .filter(|&e| done(e) && (e + 1 >= n_ins(p) || used(e + 1) || !place(e)))
        .fold(0, |m, e| m | 1 << e)
}

/// The node to return to once entry `e` and everything after it has run: the
/// newest entry that ran and that another one still waits to follow
/// ([`awaited`]; what follows an entry is newer than it), else the step the
/// turn stands at (of the phase entry in progress, or the last base step run).
/// An entry nothing waits for is no node to return to, so it may be gone.
#[cold]
#[inline(never)]
fn up(pos: &Pos, p: &Plan, e: u8) -> u8 {
    let in_progress = pos.prog >> 4;
    let ran = |k: u8| k != e && pos.done & (1 << k) != 0 && awaited(pos, p, k);
    if let Some(k) = (in_progress..n_ins(p)).rev().find(|&k| ran(k)) {
        return ENTRY | k;
    }
    match (pos.prog >> 4).checked_sub(1) {
        Some(j) => {
            let first = steps_of(ins(p, j).0 & !PHASE).0;
            let off = (pos.prog & 0x0f).saturating_sub(1);
            PSTEP | j << 4 | (first + off)
        }
        None => pos
            .base
            .checked_sub(1)
            .and_then(|i| BASE.get(i as usize).copied())
            .unwrap_or(LAST_NONE),
    }
}

/// The split of entry `e` when it waits more than once: with the main phase
/// that waits for it, when that one waits as often.
fn repeated(p: &Plan, e: u8) -> Option<plan_entry::Edit> {
    let more = |e: u8| plan_entry::get(&p.inserted, e).2;
    // Engine point (CR 500.8): wrong, equal added phases come once.
    if more(e) == 0 || gx_state::mutant::on("repeated-added-phase-comes-once") {
        return None;
    }
    let pair = e + 1 < n_ins(p) && mate(p, e + 1).is_some() && more(e + 1) == more(e);
    Some(plan_entry::Edit::Split {
        e,
        k: 1 + u8::from(pair),
    })
}

/// Whether step `s` is dropped without a skip bit: 508.8 (no attackers) and
/// 103.8a (first draw at two seats).
fn dropped(s: u8, p: &Plan) -> bool {
    match s {
        // Engine point (CR 508.8): wrong, with no attackers combat damage still happens.
        id::DAMAGE if gx_state::mutant::on("damage-step-kept-without-attackers") => false,
        id::BLOCKERS | id::DAMAGE => !p.attackers,
        id::DRAW => p.no_first_draw,
        // Engine point (CR 505.1): a turn with an attack has no second main phase.
        id::MAIN2 => p.attackers && gx_state::mutant::on("main2-dropped-after-attack"),
        _ => false,
    }
}

/// The skip bit that drops step or phase id `s`, if set (CR 500.11: the
/// seat's next untap, upkeep or draw step, or its next combat phase, base
/// or inserted).
fn skip_bit(s: u8, p: &Plan) -> Option<u8> {
    let bit = match s {
        id::UNTAP => skip::UNTAP,
        id::UPKEEP => skip::UPKEEP,
        id::DRAW => skip::DRAW,
        id::BEGIN_COMBAT => skip::COMBAT,
        x if x == PHASE | step::phase::COMBAT => skip::COMBAT,
        _ => return None,
    };
    ((p.skips >> (3 * bit)) & 7 != 0).then_some(bit)
}

/// The step an inserted entry runs as (CR 505.1a): only the turn's first
/// main phase is precombat, so an added main phase, wherever it sits, runs as
/// a postcombat one.
fn postcombat(s: u8) -> u8 {
    if s == id::MAIN1 { id::MAIN2 } else { s }
}

/// Steps through the phase entry in progress: `Some` when it yields a step
/// or uses a skip bit, `None` when the phase is over (the walk then stands
/// at `ENTRY | e`).
fn phase_step(pos: &mut Pos, p: &Plan) -> Option<Next> {
    let e = (pos.prog >> 4).wrapping_sub(1) & 7;
    let (first, last) = steps_of(ins(p, e).0 & !PHASE);
    loop {
        let s = first + (pos.prog & 0x0f);
        if s > last {
            pos.prog = 0;
            pos.last = ENTRY | e;
            return None;
        }
        pos.prog += 1;
        if s != id::BEGIN_COMBAT
            && let Some(bit) = skip_bit(s, p)
        {
            return Some(Next::Skip(bit));
        }
        if p.attackers || !matches!(s, id::BLOCKERS | id::DAMAGE) {
            pos.last = PSTEP | e << 4 | s;
            return Some(Next::Push(postcombat(s)));
        }
    }
}

/// Takes inserted entry `e`: a step is pushed, a phase begins, a skipped or
/// dropped entry is passed over with the walk's position unchanged, and the
/// entries that wait for it alone go with it (CR 500.11: as though it did not
/// exist; 508.8). The main phase added with a combat phase still comes when the
/// combat is skipped, as the turn's own does (CR 505.1a, 500.11): the walk then
/// stands at the skipped entry.
fn take(pos: &mut Pos, p: &Plan, e: u8) -> Option<Next> {
    pos.done |= 1 << e;
    let entry = ins(p, e).0;
    if let Some(bit) = skip_bit(entry, p) {
        // Engine point (CR 500.11): wrong, the main phase goes with the skipped combat.
        let lost = gx_state::mutant::on("skipped-combat-takes-its-added-main");
        if !lost && e + 1 < n_ins(p) && mate(p, e + 1).is_some() && is_main(ins(p, e + 1).0) {
            pos.last = ENTRY | e;
        } else {
            pos.done |= with_mates(p, e);
        }
        return Some(Next::Skip(bit));
    }
    if entry & PHASE != 0 {
        // A phase that follows a step of a phase in progress is not run (one
        // phase in progress at a time; handoff).
        if pos.prog == 0 {
            pos.prog = (e + 1) << 4;
            pos.last = PSTEP | e << 4 | BEGUN;
        } else {
            pos.done |= with_mates(p, e);
        }
        return None;
    }
    if matches!(entry, id::BLOCKERS | id::DAMAGE) && !p.attackers {
        pos.done |= with_mates(p, e);
        return None;
    }
    pos.last = ENTRY | e;
    Some(Next::Push(postcombat(entry)))
}

/// Base step `s` does not happen. When it is the last of its phase (a draw
/// step) and the turn has inserted entries, the phase is over all the same: it
/// stands as the last node, for the entries that follow the phase (CR 500.8),
/// and those that wait for the step itself are passed over (CR 500.11). Else
/// nothing changes and the answer is false. The caller asks only of a turn with
/// inserted entries.
#[cold]
#[inline(never)]
fn closed_without(pos: &mut Pos, p: &Plan, s: u8) -> bool {
    if s > id::CLEANUP
        || steps_of(step::phase_of(s)).1 != s
        // Engine point (CR 500.8): wrong, the phase never ends.
        || gx_state::mutant::on("phase-without-its-last-step-never-ends")
    {
        return false;
    }
    let waits = (0..n_ins(p)).filter(|&e| ins(p, e).1 == s);
    pos.done = waits.fold(pos.done, |m, e| m | with_mates(p, e));
    pos.last = s;
    true
}

/// The next base step: pushed, or skipped or dropped with the position's
/// last node unchanged, so nothing queued after a step that did not happen
/// runs (CR 500.11, 508.8); but see [`closed_without`].
fn base_step(pos: &mut Pos, p: &Plan) -> Option<Next> {
    let Some(&s) = BASE.get(pos.base as usize) else {
        return Some(Next::End);
    };
    pos.base += 1;
    if let Some(bit) = skip_bit(s, p) {
        // Engine point (CR 614.10a): the skipped step stands as the last
        // node, so what was queued to follow it still runs.
        if gx_state::mutant::on("queue-after-skipped-step-runs") {
            pos.last = s;
        }
        if bit == skip::COMBAT {
            pos.base = id::MAIN2;
        }
        if p.n_ins != 0 {
            closed_without(pos, p, s);
        }
        return Some(Next::Skip(bit));
    }
    if dropped(s, p) {
        if p.n_ins != 0 {
            closed_without(pos, p, s);
        }
        return None;
    }
    pos.last = s;
    Some(Next::Push(s))
}

/// One move of the plan walk (pure: reads `p`, advances `pos`). After each
/// node (a base step, an inserted step, a step of an inserted phase, an
/// inserted phase as a whole) the entries that follow it run, newest first,
/// each followed by its own; then the walk returns to that node ([`up`]).
pub fn plan_next(pos: &mut Pos, p: &Plan) -> Next {
    plan_next_prev(pos, p).0
}

/// [`plan_next`], with the last completed node as it was just before the
/// move that returned (a pushed step's `prev`, put back if it is skipped).
fn plan_next_prev(pos: &mut Pos, p: &Plan) -> (Next, u8) {
    for _ in 0..64 {
        let prev = pos.last;
        let next = if let Some(e) = child(pos, p) {
            match repeated(p, e) {
                Some(edit) => Some(Next::Split(edit)),
                None => take(pos, p, e),
            }
        } else if pos.last & PSTEP != 0 && pos.last != LAST_NONE {
            phase_step(pos, p)
        } else if pos.last & ENTRY != 0 && pos.last != LAST_NONE {
            pos.last = up(pos, p, pos.last & 7);
            None
        } else {
            base_step(pos, p)
        };
        if let Some(n) = next {
            return (n, prev);
        }
    }
    (Next::End, pos.last)
}

/// A step the `Turn` frame on top pushed did not happen (CR 614.10a): the
/// position's last completed node goes back to `prev`, the node before it,
/// so nothing that follows the skipped step runs (500.11); but see
/// [`closed_without`]. A `Step` frame with another frame below (a host's)
/// changes nothing.
pub fn step_skipped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prev: u8,
) -> Result<(), StepError> {
    let Some(f) = cx.top().filter(|t| t.kind == super::FrameKind::Turn) else {
        return Ok(());
    };
    if (f.pc >> 8) as u8 == prev {
        return Ok(());
    }
    if cx.g.regions().turn_plan.n_ins() != 0 {
        let old = read_pos(cx, f);
        let (p, mut pos) = (read_plan(cx, f), old);
        if closed_without(&mut pos, &p, old.last) {
            return write_pos(cx, f, old, pos);
        }
    }
    cx.set_pc(f.at, (f.pc & 0xff) | u16::from(prev) << 8)
}

fn read_pos<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Pos {
    let r = cx.read(f.at as usize + RESERVE, 2) as u16;
    Pos {
        base: (f.pc & 0xff) as u8,
        last: (f.pc >> 8) as u8,
        done: (r & 0xff) as u8,
        prog: (r >> 8) as u8,
    }
}

pub(super) fn write_pos<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    old: Pos,
    pos: Pos,
) -> Result<(), StepError> {
    if (old.base, old.last) != (pos.base, pos.last) {
        cx.set_pc(f.at, pos.base as u16 | (pos.last as u16) << 8)?;
    }
    if (old.done, old.prog) != (pos.done, pos.prog) {
        let v = pos.done as u64 | (pos.prog as u64) << 8;
        cx.set(f.at as usize + RESERVE, 2, v)?;
    }
    Ok(())
}

fn read_plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Plan {
    let turn_no = cx.read(f.at as usize + TURN_NO, 4) as u32;
    let seat = cx.read(f.at as usize + ACTIVE, 1) as usize;
    // CR 800.1: a game is multiplayer by the seats it began with. Engine
    // point: the wrong engine counts the seats still in the game.
    let n = if gx_state::mutant::on("multiplayer-by-live-seats") {
        cx.live_mask().count_ones() as u8
    } else {
        cx.seats() as u8
    };
    let attackers = step::attackers_declared(cx.g);
    let r = cx.g.regions();
    // CR 103.8a: the format row says whether the starting seat draws.
    let format = r
        .header
        .seat_fields
        .get(HEADER_FORMAT)
        .copied()
        .unwrap_or(0);
    // Engine point (CR 800.7): wrong, the starting seat skips its first draw
    // whatever the seat count.
    let draws = gx_prog::format::format(format).is_none_or(|x| x.starting_player_draws(n))
        && !gx_state::mutant::on("starting-seat-skips-draw");
    let t = &*r.turn_plan;
    // The active seat's own skips (CR 500.11: "skip your next ...").
    let mut skips = t.skips.get(seat).copied().unwrap_or(0);
    let (n_ins, inserted) = (t.n_ins(), t.inserted);
    // Asked where a combat phase may be next: past the first main phase, or with a phase added.
    let near = f.pc as u8 == id::BEGIN_COMBAT || n_ins != 0;
    if near && skips & COMBATS == 0 && super::player_rules::skips_combat(cx, seat as u8).is_some() {
        skips |= 1 << (3 * skip::COMBAT);
    }
    Plan {
        skips,
        n_ins,
        inserted,
        // Engine point (CR 103.8a): wrong, the starting seat draws at two seats.
        no_first_draw: !draws && turn_no == 1 && !gx_state::mutant::on("first-draw-kept"),
        attackers,
    }
}

/// Engine point (CR 702.26m): the phasing event still happens when the untap
/// step is skipped. Debug builds only.
#[cold]
fn phasing_point() -> bool {
    gx_state::mutant::on("phasing-despite-skipped-untap")
}

/// The count of skipped combat phases in a seat's skips.
const COMBATS: u16 = 7 << (3 * skip::COMBAT);

/// Whether the combat phase that `seat` skips is skipped by an effect that lasts (CR 611.2a, 614.10), not by one of
/// the counted skips of the plan; an effect about the next one alone ends with it. A counted skip goes first: it would
/// outlast the turn, so the player who chooses between them (CR 616.1) loses nothing by it.
fn effect_skips<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bit: u8,
) -> Result<bool, StepError> {
    let counted = cx.g.regions().turn_plan.skips.get(usize::from(seat));
    if bit != skip::COMBAT || counted.is_some_and(|s| s & COMBATS != 0) {
        return Ok(false);
    }
    let Some((k, once)) = super::player_rules::skips_combat(cx, seat) else {
        return Ok(false);
    };
    // Engine point (CR 614.10): wrong, a skip of the next one is a skip of each.
    if once && !gx_state::mutant::on("next-combat-skip-is-kept") {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
    }
    Ok(true)
}

fn clear_skip<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bit: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::SkipNext, b)
        .with_seat(seat)
        .with_c(bit as u32)
        .with_flags(1);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The seat header's format byte (13-seat-header.toml, `GameSetup`).
const HEADER_FORMAT: usize = 6;

/// Starts the turn: the store controller follows layer 2 (613.1b,
/// `control::follow`), then `act(TurnBegin)` (CR 500.1, 500.7; D4, W4-2),
/// and only once the plan's turn number says the turn happened end the
/// "until your next turn" durations of the seat (611.2, `CeEnd` batches) and
/// follow layer 2 once more as the turn begins (611.2b, 302.6: a permanent
/// whose control returns is its controller's before the turn's first step, so
/// `TurnBegin`'s sickness clear is not the last word for it).
/// A `CeEnd` batch that waits in a `Replace` frame ends this entry; the next
/// one ends the rest (an ended record is not live) and goes on ([`ended`]).
/// With no live effect record this is one free-mask test. A set skip-turn bit
/// (500.11) drops the seat's next turn of either kind instead (W4-9): the bit
/// clears, an extra turn leaves the queue (`DropTurn`), and the frame pops
/// with no `TurnBegin`, so the `Game` frame takes the next turn as though the
/// skipped one did not exist (the turn number unchanged). A `TurnBegin` that
/// a replacement drops (614.10) skips the turn the same way, and ends no
/// duration: a turn that never began is no beginning. The stage is written
/// before the proposal, so a suspended `TurnBegin` is never proposed twice.
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + ACTIVE, 1) as u8;
    let extra = fl & flag::EXTRA != 0;
    let skips =
        cx.g.regions()
            .turn_plan
            .skips
            .get(seat as usize)
            .copied()
            .unwrap_or(0);
    if (skips >> (3 * skip::TURN)) & 7 != 0 {
        clear_skip(cx, seat, skip::TURN)?;
        return no_turn(cx, seat, extra);
    }
    // An 800.4c exile that waits on a replacement choice runs first; the
    // turn start runs again once it is done.
    if super::follow::sync(cx)? {
        return Ok(Flow::Continue);
    }
    if !cx.env.derive.prog.history_kept().is_empty() {
        keep_history(cx)?;
    }
    super::last_attacks::keep(cx)?;
    cx.set(at + FLAGS, 1, (fl | flag::BEGUN) as u64)?;
    cx.set_pc(f.at, (LAST_NONE as u16) << 8)?;
    let ev = Event::new(K::TurnBegin, 0)
        .with_seat(seat)
        .with_flags(fl & flag::EXTRA);
    match step::propose_one(cx, f.at, ev)? {
        Proposed::Done(_) => {
            // An instead routine emits other rows: whether the turn began is
            // the plan's turn number, not the count.
            let want = cx.read(at + TURN_NO, 4) as u32;
            if cx.g.regions().turn_plan.turn_no != want {
                return no_turn(cx, seat, extra);
            }
            ended(cx, f, fl)
        }
        Proposed::Suspended => {
            cx.set(at + FLAGS, 1, (fl | flag::BEGUN | flag::PROPOSED) as u64)?;
            Ok(Flow::Continue)
        }
    }
}

/// Writes what the program keeps of the turn that is over (CR 500.1, 603.4; `Program::history_kept`),
/// before `TurnBegin` clears its counts and after everything that happened in it, a second cleanup
/// step (514.3a) included. A turn that then does not begin (500.11, 614.10) changes nothing: the
/// counts still stand, and the next turn's start writes the same rows from them. Every seat has its
/// rows, one that left the game too (800.4i), and before the first turn there was none.
/// Cost: a program that keeps nothing pays one length test a turn.
#[cold]
#[inline(never)]
fn keep_history<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let plan = &cx.g.regions().turn_plan;
    let (began, active) = (plan.turn_no != 0, usize::from(plan.active));
    if !began {
        return Ok(());
    }
    let n = crate::exec::seats(&mut *cx.g);
    for (k, row) in prog
        .history_kept()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.span != span::TURN_BEGAN)
    {
        let id = tally::HISTORY_FROM + k;
        for s in 0..n {
            let mut held = |id: usize| cx.g.regions().history.get(s)?.get(id).copied();
            let (was, now) = (held(id), held(usize::from(row.of)));
            let (was, now) = (was.unwrap_or(0), now.unwrap_or(0));
            // Engine point (wrong, CR 500.1): the seat's own turn does not start the count again.
            let own = s == active && !gx_state::mutant::on("own-turn-keeps-the-count");
            let mut next = row.next(was, now, own);
            if row.span == span::LAST_TURN {
                // Engine points (wrong, CR 500.1): what happened in any turn before, or in the seat's
                // own last turn, for the last turn's.
                if gx_state::mutant::on("last-turn-is-any-turn-before") {
                    next = was.max(now);
                } else if s != active && gx_state::mutant::on("last-turn-is-your-last-turn") {
                    next = was;
                }
            }
            // Engine point (wrong, CR 500.1): what a player did in any turn is what they did in their own.
            if row.span == span::OWN_LAST_TURN
                && gx_state::mutant::on("own-last-turn-is-the-last-turn")
            {
                next = now;
            }
            // Engine point (wrong, CR 500.7): what happened in this game is what happened in the last turn.
            if row.span == span::THIS_GAME && gx_state::mutant::on("this-game-forgets-older-turns")
            {
                next = now;
            }
            if next == was {
                continue;
            }
            let b = cx.batch()?;
            let ev = Event::new(K::Tally, b)
                .with_seat(s as u8)
                .with_c(id as u32 | u32::from(next) << 8);
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}

/// A turn that does not happen (CR 500.11, 614.10): an extra turn leaves
/// the queue with `DropTurn`, and the frame pops.
fn no_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    extra: bool,
) -> Result<Flow, StepError> {
    if extra {
        drop_extra(cx, seat)?;
    }
    cx.pop()?;
    Ok(Flow::Continue)
}

/// `DropTurn`: the newest queued extra turn, `seat`'s, leaves the queue
/// with no `TurnBegin` (CR 500.11, 800.4j). A batch of one, with its own id
/// (03 "Event batches"; replay takes the id the row names, #486).
pub fn drop_extra<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let (tag, has_clock) = {
        let r = cx.g.regions();
        let tag = if r.turn_plan.n_extra() > 0 {
            r.turn_plan.extra_turns.get(1).copied().unwrap_or(0)
        } else {
            0
        };
        (tag, r.header.ce_clock != 0)
    };
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::DropTurn, b).with_seat(seat), &[])?;
    if tag != 0 && has_clock {
        step::added_extra_turn(cx, u32::from(tag), false)?;
    }
    Ok(())
}

/// The turn is known to have begun: the seat's "until your next turn"
/// durations end (611.2), the control they return follows as the turn begins
/// (611.2b, 302.6), the seat's turns-begun count grows (500.1) and the turn
/// marks clear. The `PROPOSED` bit covers
/// a `CeEnd` batch as well as a `TurnBegin`: a batch that waits in a `Replace`
/// frame leaves it set, so the next run re-enters through [`after_proposed`]
/// and ends the rest (an ended record is not live).
fn ended<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + ACTIVE, 1) as u8;
    let (_, ended) = step::end_turn_start(cx, f.at, seat)?;
    if cx.top().map(|t| t.at) != Some(f.at) {
        // The batch waits in a `Replace` frame: mark the stage so the next
        // run re-enters through [`after_proposed`] and ends the rest.
        cx.set(at + FLAGS, 1, (fl | flag::BEGUN | flag::PROPOSED) as u64)?;
        return Ok(Flow::Continue);
    }
    // CR 611.2b, 302.6: a control effect that ended here returned its permanent
    // "as that turn begins", before the turn's first step, so layer 2 follows
    // now, inside the turn-begin window: the returned permanent has been this
    // seat's since the turn began and is not summoning sick (the common path
    // with no control effect is one header bit and no walk).
    // Only a row that ended a record can return a control.
    if ended && super::follow::sync_as_turn_begins(cx)? {
        cx.set(at + FLAGS, 1, (fl | flag::BEGUN | flag::PROPOSED) as u64)?;
        return Ok(Flow::Continue);
    }
    // CR 611.2a: what waited for this turn applies from now on.
    step::wake(cx, seat)?;
    // CR 500.7, 611.2a: what waited for this tagged extra turn applies until its end.
    let tag = fl >> flag::TAG_SHIFT;
    if (tag != 0 || fl & flag::EXTRA != 0 && gx_view::ce::wakes_on_any_extra())
        && cx.g.regions().header.ce_clock != 0
    {
        step::added_extra_turn(cx, u32::from(tag), true)?;
    }
    // CR 500.1: the seat's turns begun is this turn, the one that began. The
    // write is after the proposal and its turn-number test, so a `TurnBegin` a
    // replacement drops (614.10) counts nothing, and before the turn's own
    // steps run. The field only grows: no `Undesignate`.
    let old =
        cx.g.regions()
            .seat_facts
            .get(usize::from(seat))
            .map_or(0, |f| f.turns_taken);
    let next = old.saturating_add(1);
    let b = cx.batch()?;
    let ev = Event::new(K::Designate, b)
        .with_seat(seat)
        .with_c(u32::from(facts::id::TURNS_TAKEN) | (u32::from(next) << 8));
    cx.emit_with(&ev, &[])?;
    // `BEGUN` is already set (`begin` wrote it before the proposal, and
    // `after_proposed` kept it): with nothing waiting, this path adds no write.
    super::activate::costs::clear_turn_marks(cx)?;
    crate::facts::clear_turn_history(cx)?;
    if cx
        .env
        .derive
        .prog
        .history_kept()
        .iter()
        .any(|r| r.span == span::TURN_BEGAN)
    {
        keep_turn_began(cx)?;
    }
    Ok(Flow::Continue)
}

/// Writes what the program records of each seat as the turn begins (`span::TURN_BEGAN`, CR 500.1):
/// life total, cards in hand, untapped lands controlled (before the untap step, CR 502.1), or
/// whether the seat is the monarch (CR 726.2). Runs only after `TurnBegin` commits, so a skipped
/// turn (CR 500.11, 614.10) leaves the prior turn's snapshots intact.
/// Cost: zero when no `TURN_BEGAN` row is in `history_kept`.
#[cold]
#[inline(never)]
fn keep_turn_began<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    // Engine point (CR 500.1, 608.2h): wrong, nothing is recorded as the turn begins.
    if gx_state::mutant::on("turn-began-snapshot-skipped") {
        return Ok(());
    }
    let needs_chars = cx
        .env
        .derive
        .prog
        .history_kept()
        .iter()
        .any(|r| r.span == span::TURN_BEGAN && r.of == turn_began::UNTAPPED_LANDS);
    if needs_chars {
        cx.pull(ViewId::Chars)?;
    }
    let n = crate::exec::seats(&mut *cx.g);
    let len = cx.env.derive.prog.history_kept().len();
    for k in 0..len {
        let Some(&row) = cx.env.derive.prog.history_kept().get(k) else {
            continue;
        };
        if row.span != span::TURN_BEGAN {
            continue;
        }
        let id = tally::HISTORY_FROM + k;
        for s in 0..n {
            let next = turn_began_value(cx, row.of, s);
            let was =
                cx.g.regions()
                    .history
                    .get(s)
                    .and_then(|h| h.get(id))
                    .copied()
                    .unwrap_or(0);
            if next == was {
                continue;
            }
            let b = cx.batch()?;
            let ev = Event::new(K::Tally, b)
                .with_seat(s as u8)
                .with_c(id as u32 | u32::from(next) << 8);
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}

/// The value recorded for seat `s` as the turn begins (`turn_began::*`).
fn turn_began_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    what: u16,
    s: usize,
) -> u16 {
    match what {
        turn_began::LIFE => {
            cx.g.regions()
                .seats
                .get(s)
                .map_or(0, |seat| seat.life.clamp(0, i32::from(u16::MAX)) as u16)
        }
        turn_began::CARDS_IN_HAND => {
            let r = cx.g.regions();
            let hand = zone::segment(r.order, r.zones, r.index, zone::hand(s));
            let count = hand
                .iter()
                .filter(|&&i| {
                    r.slots
                        .get(usize::from(i))
                        .is_some_and(|sl| !zone::no_card(sl, r.n))
                })
                .count();
            count.min(usize::from(u16::MAX)) as u16
        }
        turn_began::UNTAPPED_LANDS => {
            let v = cx.d.view();
            let r = cx.g.regions();
            let bf = zone::battlefield(r.n);
            let land = gx_prog::subtype_kinds::ty::LAND;
            let count = r
                .slots
                .iter()
                .enumerate()
                .filter(|&(i, sl)| {
                    sl.zone == bf
                        && sl.status & (zone::status::TAPPED | zone::status::PHASED_OUT) == 0
                        && gx_view::chars::get(&v, i).is_some_and(|e| {
                            usize::from(e.controller()) == s
                                && (gx_view::chars::types(&e) & land) != 0
                        })
                })
                .count();
            count.min(usize::from(u16::MAX)) as u16
        }
        turn_began::MONARCH => {
            let bit = 1u8 << designation::MONARCH;
            u16::from(
                cx.g.regions()
                    .seats
                    .get(s)
                    .is_some_and(|seat| seat.designations & bit != 0),
            )
        }
        _ => 0,
    }
}

/// After a `TurnBegin` that waited in a `Replace` frame, or a `CeEnd` batch
/// that did: whether the turn happened (the plan's turn number is the frame's)
/// decides whether the turn goes on or is dropped.
fn after_proposed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    cx.set(at + FLAGS, 1, (fl & !flag::PROPOSED) as u64)?;
    let seat = cx.read(at + ACTIVE, 1) as u8;
    let want = cx.read(at + TURN_NO, 4) as u32;
    if cx.g.regions().turn_plan.turn_no != want {
        return no_turn(cx, seat, fl & flag::EXTRA != 0);
    }
    ended(cx, f, fl)
}

/// The number of entries from which the walk first takes out what is over
/// ([`tidy`]): a turn with fewer pays one test.
const TIDY_AT: u8 = 4;

/// Changes the plan's entries by `edit` and gives the position in the new
/// numbers.
#[cold]
#[inline(never)]
fn edit_plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    edit: plan_entry::Edit,
    pos: Pos,
) -> Result<Pos, StepError> {
    let (flags, c, pos) = match edit {
        plan_entry::Edit::Split { e, k } => (
            plan_entry::SPLIT,
            u32::from(e) | u32::from(k) << 8,
            pos.split(e, k),
        ),
        plan_entry::Edit::Drop(m) => (plan_entry::DROP, u32::from(m), pos.without(m)),
        plan_entry::Edit::Add { .. } => return Ok(pos),
    };
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::AddStep, b).with_c(c).with_flags(flags), &[])?;
    Ok(pos)
}

/// Takes the entries that are over out of the plan (CR 500.8 sets no limit to
/// the phases of a turn; the plan holds eight that run or wait).
#[cold]
#[inline(never)]
fn tidy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    old: Pos,
) -> Result<Pos, StepError> {
    let p = read_plan(cx, f);
    let m = over(&old, &p);
    if m == 0 {
        return Ok(old);
    }
    let pos = edit_plan(cx, plan_entry::Edit::Drop(m), old)?;
    write_pos(cx, f, old, pos)?;
    Ok(pos)
}

/// Where the `Turn` frame of the running turn is: it lies on the `Game` frame.
fn turn_frame<G: EmitStore + ?Sized>(g: &mut G) -> Option<usize> {
    let r = g.regions();
    let at = size_of::<FrameGame>();
    let kind = |at: usize| r.frames.get(at + emit::frame::KIND).copied();
    (usize::from(r.control.used) >= at + size_of::<FrameTurn>()
        && kind(0) == Some(super::FrameKind::Game as u8)
        && kind(at) == Some(super::FrameKind::Turn as u8))
    .then_some(at)
}

/// The main phases of the running turn that have begun, 2 for more. Triggers on the beginning of one are
/// found before it is counted (CR 505.1b).
pub(crate) fn mains<G: EmitStore + ?Sized>(g: &mut G) -> u8 {
    let at = turn_frame(g);
    let n = at.and_then(|at| g.regions().frames.get(at + MAINS).copied());
    n.unwrap_or(0)
}

/// Counts the main phase whose step has begun ([`mains`]).
pub(super) fn main_began<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let n = mains(cx.g);
    match turn_frame(cx.g) {
        Some(at) if n < 2 => cx.set(at + MAINS, 1, u64::from(n) + 1),
        _ => Ok(()),
    }
}

/// The tag of the running turn ([`flag::TAG_SHIFT`]), 0 for none.
pub(crate) fn running_tag<G: EmitStore + ?Sized>(g: &mut G) -> u8 {
    let at = turn_frame(g);
    let fl = at.and_then(|at| g.regions().frames.get(at + FLAGS).copied());
    fl.unwrap_or(0) >> flag::TAG_SHIFT
}

/// Whether the running turn is an extra turn taken from the queue (CR 500.7).
pub(crate) fn is_extra<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    let at = turn_frame(g);
    let fl = at.and_then(|at| g.regions().frames.get(at + FLAGS).copied());
    fl.unwrap_or(0) & flag::EXTRA != 0
}

/// Whether the running step is the first end step of the turn (CR 513.1, 500.8):
/// the base end step (`pos.last & ENTRY == 0`), not an added end step.
pub(crate) fn is_first_end_step<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    if g.regions().turn_plan.cursor != id::END {
        return false;
    }
    let at = turn_frame(g);
    let last = at.and_then(|at| g.regions().frames.get(at + emit::frame::PC + 1).copied());
    last.is_none_or(|l| l & ENTRY == 0)
}

/// The operand `b` of an `AddStep` that adds an entry now
/// (`plan_entry::joined`): the newest entry that waits, so that an equal one is
/// that entry once more. The `Turn` frame, which knows what has begun, lies on
/// the `Game` frame; without one it is 0.
#[must_use]
pub fn join_newest<G: EmitStore>(g: &mut G) -> u32 {
    let there = turn_frame(g);
    let r = g.regions();
    let done = there.and_then(|at| r.frames.get(at + RESERVE).copied());
    let done = done.unwrap_or(0);
    let n = r.turn_plan.n_ins().min(8);
    let newest = (0..n).rev().find(|&e| done & (1 << e) == 0);
    match newest.filter(|_| there.is_some()) {
        Some(e) => u32::from(plan_entry::joined(e, n)),
        None => 0,
    }
}

/// Whether `ev` adds a combat phase to the turn (CR 500.8).
pub(crate) fn adds_combat(ev: &Event) -> bool {
    ev.event_kind() == Some(K::AddStep)
        && ev.flags() == 0
        && ev.c() as u8 == PHASE | step::phase::COMBAT
}

/// How many combat phases among the first `n` entries of `plan` wait, `done` being those that are over or run.
fn waiting_combats(done: u8, plan: &[u8; 16], n: u8) -> u32 {
    (0..n)
        .filter(|&e| done & (1 << e) == 0)
        .map(|e| plan_entry::get(plan, e))
        .filter(|&(id, ..)| id == PHASE | step::phase::COMBAT)
        .map(|(.., more)| 1 + u32::from(more))
        .sum()
}

/// How many added combat phases of plan `p` wait at `pos`.
fn waiting_in(p: &Plan, pos: Pos) -> u32 {
    waiting_combats(pos.done, &p.inserted, n_ins(p))
}

/// How many added combat phases of this turn wait. The newest of them is always the next, so the number names one
/// of them until it begins: an effect made for that one keeps it (`dur::DURING_ADDED_COMBAT`).
pub(crate) fn combats_waiting<G: EmitStore + ?Sized>(g: &mut G) -> u32 {
    let there = turn_frame(g);
    let r = g.regions();
    let done = there.and_then(|at| r.frames.get(at + RESERVE).copied());
    waiting_combats(
        done.unwrap_or(0),
        &r.turn_plan.inserted,
        r.turn_plan.n_ins().min(8),
    )
}

/// What the skip `bit` of a step of `seat` leaves to do: what goes with an untap step, and the end of the skip that is
/// used up (CR 614.10).
fn skipped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bit: u8,
) -> Result<(), StepError> {
    if bit == skip::UNTAP {
        if phasing_point() {
            super::phasing::untap(cx)?;
        }
        super::follow::while_out::untap_skipped(cx, seat)?;
    }
    if effect_skips(cx, seat, bit)? {
        return Ok(());
    }
    clear_skip(cx, seat, bit)
}

/// The `Turn` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    if fl & flag::BEGUN == 0 {
        return begin(cx, f, fl);
    }
    if fl & flag::PROPOSED != 0 {
        return after_proposed(cx, f, fl);
    }
    let mut old = read_pos(cx, f);
    let seat = cx.read(f.at as usize + ACTIVE, 1) as u8;
    if super::turn_end::ending(cx) {
        return super::turn_end::advance_turn(cx, f, old, seat);
    }
    if cx.g.regions().turn_plan.n_ins() >= TIDY_AT {
        old = tidy(cx, f, old)?;
    }
    let mut pos = old;
    let mut skip_mask = 0u16;
    // A walk past that many skips goes on when the frame runs again.
    for _ in 0..16 {
        let mut p = read_plan(cx, f);
        p.skips &= !skip_mask;
        let before = pos;
        match plan_next_prev(&mut pos, &p) {
            (Next::Push(s), prev) => {
                if s == id::BEGIN_COMBAT && pos.prog != 0 {
                    step::added_combat(cx, waiting_in(&p, before), true)?;
                }
                write_pos(cx, f, old, pos)?;
                step::push(cx, s, prev)?;
                return Ok(Flow::Continue);
            }
            (Next::Skip(bit), _) => {
                // An added phase is taken as it is skipped.
                if bit == skip::COMBAT && before.done != pos.done {
                    step::added_combat(cx, waiting_in(&p, before), false)?;
                }
                if super::turn_end::defer_step_skip(cx, seat, bit)? {
                    skip_mask |= 7u16 << (3 * bit);
                    pos = before;
                    continue;
                }
                skipped(cx, seat, bit)?;
            }
            (Next::Split(edit), _) => {
                pos = edit_plan(cx, edit, pos)?;
            }
            (Next::End, _) => {
                cx.pop()?;
                return Ok(Flow::Continue);
            }
        }
    }
    if pos == old {
        return Err(StepError::BadFrame(f.at));
    }
    write_pos(cx, f, old, pos)?;
    Ok(Flow::Continue)
}

/// Enters a game mid-turn, for hosts that write a position directly (a
/// scenario's `turn` and `priority` lines, 16): pushes a `Game` frame at
/// `game::pc::PLAYING` (starting seat = the plan's active seat), a begun
/// `Turn` frame for the plan's turn number and active seat positioned just
/// after `step`, and that step's `Step` frame with its turn-based actions
/// done. A step with priority gets its `Priority` frame at once, for the
/// holder the header names (a scenario's `priority p2`), and the `Step`
/// frame waits at its end stage; untap and cleanup end at the next `step`.
/// The store must have no frames, and the header's active seat must be the
/// plan's (the frames, the header and the plan agree, so
/// nothing reads a stale active seat or turn number).
pub fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step_id: u8,
) -> Result<(), StepError> {
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    let base = BASE
        .iter()
        .position(|&s| s == step_id)
        .ok_or(StepError::BadSetup)?;
    let (turn_no, active, header_active, holder) = {
        let r = cx.g.regions();
        let at = |o: usize| r.header.seat_fields.get(o).copied().unwrap_or(0);
        (
            r.turn_plan.turn_no,
            r.turn_plan.active,
            at(offset_of!(SeatHeader, active)),
            at(offset_of!(SeatHeader, priority)),
        )
    };
    if header_active != active || active as usize >= cx.seats() {
        return Err(StepError::BadSetup);
    }
    let h = FrameHeader::SIZE;
    let mut game = [0u8; FrameGame::SIZE - FrameHeader::SIZE];
    let gs = offset_of!(FrameGame, start) - h;
    if let Some(b) = game.get_mut(gs) {
        *b = active;
    }
    cx.push(super::FrameKind::Game, super::game::pc::PLAYING, &game)?;
    let mut body = [0u8; FrameTurn::SIZE - FrameHeader::SIZE];
    if let Some(b) = body.get_mut(TURN_NO - h..TURN_NO - h + 4) {
        b.copy_from_slice(&turn_no.to_le_bytes());
    }
    if let Some(b) = body.get_mut(ACTIVE - h) {
        *b = active;
    }
    if let Some(b) = body.get_mut(FLAGS - h) {
        *b = flag::BEGUN;
    }
    // CR 505.1b: a turn entered in or after a phase has had the main phases up to it.
    if let Some(b) = body.get_mut(MAINS - h) {
        *b = u8::from(step_id >= id::MAIN1) + u8::from(step_id >= id::MAIN2);
    }
    let pc = (base as u16 + 1) | (step_id as u16) << 8;
    cx.push(super::FrameKind::Turn, pc, &body)?;
    let at = step::push(cx, step_id, LAST_NONE)?;
    step::mark_actions_done(cx, at)?;
    if !step::has_priority(step_id) {
        return cx.set_pc(at, step::pc::PRIORITY);
    }
    cx.set_pc(at, step::pc::END)?;
    priority::push(cx, holder)?;
    Ok(())
}
