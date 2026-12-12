//! The `heuristic` baseline: a yardstick with few rules, each one line of
//! reason, read from the seat view with `chars` pulled.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! No search and no lookahead past the current decision. It reads only the
//! seat's [`SeatView`], the [`Pending`] decision and the [`Ctx`]. A target
//! choice breaks a tie with [`draw`] under [`tag::TIEBREAK`]; a combat names
//! the lowest-index seat among those at the lowest life, the same opponent on
//! every declaration (CR 508.1, 119.1), so it draws nothing.
//!
//! # The rules
//!
//! | Decision | Answer | Reason | CR |
//! |---|---|---|---|
//! | mulligan | keep a hand of 2 to 5 lands, else mulligan once | too few lands cannot cast, too many cast nothing | 103.5 |
//! | priority, main, a land listed | play the first listed land | a land every turn is mana every turn | 305.1 |
//! | priority, precombat main | cast the listed sorcery of the highest mana value (ties first listed) | it may clear the way for the attack | 601.2 |
//! | priority, postcombat main | cast the listed non-instant of the highest mana value | nothing it makes is used in combat, so it waits | 601.2 |
//! | priority, an opponent's end step, empty stack | cast the listed instant of the highest mana value | instants stay up through the opponents' turns | 601.2, 513.1 |
//! | priority, anything else | pass | | 117.3d |
//! | declare attackers | see [`combat::attack`] | a safe attack costs nothing, a lethal one wins; one opponent per combat is the lowest-index seat at the lowest life | 508.1 |
//! | declare blockers | see [`combat::block`] | a block that kills and survives its own attacker is free, a chump goes against the biggest attacker | 509.1 |
//! | a mana window | done if listed, else abandon if listed, else the first | the engine pays | 601.2g, 601.2h |
//! | a target | see [`target`] | read from what the list holds | 601.2c |
//! | every other choose, every trigger order | the first listed | | 603.3b |
//!
//! A cast the engine finds unpayable is abandoned (CR 601.2h) and nothing
//! more is cast that turn, so a spell that cannot be paid never loops.

mod combat;
mod rows;
mod target;

use gx_compile::layout::types::{INSTANT, LAND, SORCERY};
use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};

use crate::repeat::TurnHistory;
use crate::seed::tag;
use crate::{Ctx, Info, Policy, Tier, draw};

/// No turn.
const NEVER: u32 = u32::MAX;

/// What the policy remembers between decisions, fixed-size.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// A mulligan was taken: the next hand is kept.
    mulled: bool,
    /// The turn a cast was abandoned in: nothing more is cast in it.
    no_cast: u32,
    /// The turn an attack cost could not be paid in (CR 508.1h): nothing
    /// attacks again in it, so the declaration is not made over and over.
    no_attack: u32,
    /// The last decision answered was an attacker declaration: a mana window
    /// now is its attack cost, not a cast.
    attacking: bool,
    /// The combat rows (first 64) this seat has blocked this combat.
    blocked: u64,
    /// The attacking slots (first 64) this seat has blocked this combat.
    blocked_atk: u64,
    repeat: TurnHistory,
}

impl Memory {
    const NEW: Memory = Memory {
        mulled: false,
        no_cast: NEVER,
        no_attack: NEVER,
        attacking: false,
        blocked: 0,
        blocked_atk: 0,
        repeat: TurnHistory::NEW,
    };

    /// [`Self::NEW`] in place, without rewriting the turn history's arrays.
    fn clear(&mut self) {
        self.mulled = false;
        self.no_cast = NEVER;
        self.no_attack = NEVER;
        self.attacking = false;
        self.blocked = 0;
        self.blocked_atk = 0;
        self.repeat.clear();
    }

    /// `src`'s memory but the turn history, which starts empty.
    fn fork_from(&mut self, src: &Self) {
        self.mulled = src.mulled;
        self.no_cast = src.no_cast;
        self.no_attack = src.no_attack;
        self.attacking = src.attacking;
        self.blocked = src.blocked;
        self.blocked_atk = src.blocked_atk;
        self.repeat.clear();
    }
}

/// The heuristic policy.
#[derive(Clone, Copy, Debug)]
pub struct Heuristic {
    m: Memory,
}

/// `heuristic`'s description.
pub static INFO: Info = Info {
    name: "heuristic",
    tier: Tier::Baseline,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

impl Heuristic {
    /// A fresh heuristic.
    pub const fn new() -> Self {
        Heuristic { m: Memory::NEW }
    }

    /// Syncs [`Heuristic`]'s memory for a decision kind whose stage does not
    /// mutate `Memory` beyond the common `blocked` / `attacking` updates
    /// (`Priority`, `DeclareAttackers`, `TriggerOrder`, and non-`Mana`
    /// `Choose`), avoiding a redundant [`Heuristic::choose`] call when a
    /// wrapper policy (such as [`crate::Hbot`]) handles the decision itself.
    #[inline]
    pub(crate) fn sync_without_choose(&mut self, kind: DecisionKind) {
        if combat::row_resets(kind == DecisionKind::DeclareBlockers) {
            self.m.blocked = 0;
            self.m.blocked_atk = 0;
        }
        match kind {
            DecisionKind::DeclareAttackers => self.m.attacking = true,
            DecisionKind::Priority | DecisionKind::DeclareBlockers => self.m.attacking = false,
            _ => {}
        }
    }

    /// CR 103.5: keep 2 to 5 lands, else mulligan once.
    fn mulligan(&self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        let lands = v
            .objects()
            .filter(|o| o.place == Place::Hand && o.types & LAND != 0)
            .count();
        let keep = self.m.mulled || (2..=5).contains(&lands);
        if keep {
            first(p, class::KEEP)
        } else {
            first(p, class::MULLIGAN)
        }
    }

    /// Priority (CR 117).
    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        let t = v.turn();
        let step = v.step();
        let may_act = v.stack_len() == 0
            && p.codes.len() > 1
            && ((v.active() != 0 && step == stepid::END && self.m.no_cast != t)
                || (v.active() == 0 && (step == stepid::MAIN1 || step == stepid::MAIN2)));
        if !may_act {
            self.m.repeat.settle_if_pending(v);
            return None;
        }
        let key = self.m.repeat.observe(v);
        let chosen = if v.active() != 0 {
            best_cast(v, p, &self.m.repeat, key, |o| o.types & INSTANT != 0)
        } else if let Some(i) = p.codes.iter().position(|&c| {
            matches!(decode(c), Action::PlayLand { .. }) && !self.m.repeat.is_banned(key, c)
        }) {
            Some(i)
        } else if self.m.no_cast == t {
            None
        } else if step == stepid::MAIN1 {
            best_cast(v, p, &self.m.repeat, key, |o| {
                o.types & SORCERY != 0 && o.types & INSTANT == 0
            })
        } else {
            best_cast(v, p, &self.m.repeat, key, |o| o.types & INSTANT == 0)
        };
        self.m.repeat.finish(v, p, key, chosen)
    }

    /// A mana window (CR 601.2g).
    fn window(&mut self, p: &Pending<'_>, turn: u32) -> Option<usize> {
        if let Some(i) = p.codes.iter().position(|&c| decode(c) == Action::Done) {
            return Some(i);
        }
        let i = p.codes.iter().position(|&c| decode(c) == Action::Abandon)?;
        if self.m.attacking {
            // CR 508.1h: an attack cost that cannot be paid undoes the
            // declaration; attack with nothing more this turn.
            self.m.no_attack = turn;
        } else {
            // CR 601.2h: give the cast up, and cast nothing more this turn.
            self.m.no_cast = turn;
        }
        Some(i)
    }
}

impl Default for Heuristic {
    fn default() -> Self {
        Self::new()
    }
}

/// The first listed code of class `c`.
fn first(p: &Pending<'_>, c: u8) -> Option<usize> {
    p.codes.iter().position(|&x| class_of(x) == c)
}

/// The object `n` names, if the seat lists it.
fn object(v: &SeatView<'_>, n: Named) -> Option<Object> {
    match n {
        Named::Object(at) => v.object_at(at),
        _ => None,
    }
}

/// The listed cast of the highest mana value among the cards `want` accepts
/// that `repeat` has not dropped at `key`; the first listed on a tie.
fn best_cast(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    repeat: &TurnHistory,
    key: u64,
    want: impl Fn(&Object) -> bool,
) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    let mut best: Option<(u8, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != class::CAST || repeat.is_banned_at(p, key, i) {
            continue;
        }
        let Some(card) = object(v, a.subject) else {
            continue;
        };
        if want(&card) && best.is_none_or(|(mv, _)| card.mana_value > mv) {
            best = Some((card.mana_value, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Among `n` equally good choices, the one `draw` picks (the one tie-breaker).
fn tie(cx: &Ctx, n: usize) -> usize {
    draw(cx, tag::TIEBREAK, u32::try_from(n).unwrap_or(u32::MAX)) as usize
}

impl Policy for Heuristic {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.m.clear();
    }

    fn track_repeat(&mut self, on: bool) {
        self.m.repeat.track(on);
    }

    fn fork_from(&mut self, src: &Self)
    where
        Self: Sized + Clone,
    {
        self.m.fork_from(&src.m);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        // CR 500.8: the block memory belongs to one combat, and a combat poses
        // a DeclareAttackers decision before its DeclareBlockers decisions, so
        // leaving the latter empties it.
        if combat::row_resets(p.kind == DecisionKind::DeclareBlockers) {
            self.m.blocked = 0;
            self.m.blocked_atk = 0;
        }
        let i = match p.kind {
            DecisionKind::Mulligan => {
                let i = self.mulligan(v, p);
                if i.is_some_and(|i| {
                    p.codes
                        .get(i)
                        .is_some_and(|&c| class_of(c) == class::MULLIGAN)
                }) {
                    self.m.mulled = true;
                }
                i
            }
            DecisionKind::Priority => self.priority(v, p),
            DecisionKind::DeclareAttackers if self.m.no_attack == v.turn() => first(p, class::DONE),
            DecisionKind::DeclareAttackers => combat::attack(v, p, cx),
            DecisionKind::DeclareBlockers => combat::block(&mut self.m, v, p, cx),
            DecisionKind::Choose if p.topic == Topic::Mana => self.window(p, v.turn()),
            DecisionKind::Choose if p.topic == Topic::Target => target::pick(v, p, cx),
            DecisionKind::Choose if p.topic == Topic::YesNo => first(p, class::CHOOSE),
            _ => None,
        };
        match p.kind {
            DecisionKind::DeclareAttackers => self.m.attacking = true,
            DecisionKind::Priority | DecisionKind::DeclareBlockers => self.m.attacking = false,
            _ => {}
        }
        i.and_then(|i| u16::try_from(i).ok()).unwrap_or(0)
    }

    /// A priority decision with one legal action (the pass, CR 117.3d) is
    /// answered without a `choose`: there `choose` changes only the block
    /// rows, which it empties at any decision but a declare-blockers one
    /// (CR 500.8), and `attacking`, which a priority decision ends;
    /// `priority` writes nothing. Every other kind asks.
    fn forced(&mut self, kind: DecisionKind) -> bool {
        if kind != DecisionKind::Priority || self.m.repeat.has_pending() {
            return false;
        }
        if combat::row_resets(false) {
            self.m.blocked = 0;
            self.m.blocked_atk = 0;
        }
        self.m.attacking = false;
        true
    }
}
