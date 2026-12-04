//! The `hbot` baseline: the frame of the default policy port (HB2), gorge's
//! in-walk heuristic bot (`bots/botpolicy` driven by `heuristic.Bot`) ported
//! rule by rule, with every stage not yet ported answering exactly as
//! `heuristic-v0` ([`Heuristic`]) does.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`);
//! `docs/hld/26-policies.md` (proposal §3, §3.1); D-SR4 (owner:
//! `OWNER-DECISIONS.md:267`), D-HB1.
//!
//! # The frame
//!
//! [`choose`](Policy::choose) fills `board::Board` once for the decision,
//! lazily by kind (a priority decision reads the seat's hand, pool and mana
//! producers; a combat decision reads battlefield creatures only), then
//! dispatches on the decision kind and topic to one stage function. A stage
//! returns `Option<usize>`, the index of an answer in `p.codes`; `None` falls
//! back to [`Heuristic`], so an unported stage answers exactly as today's
//! default policy. A stage never draws: every tie goes to the lowest listed
//! index, so the answer is a pure function of `(view, pending, facts,
//! memory)`.
//!
//! # The rules
//!
//! | Decision | Answer | Reason | CR |
//! |---|---|---|---|
//! | mulligan | keep a hand of 2 to 5 lands, else mulligan once (as `heuristic-v0`) | too few lands cannot cast, too many cast nothing | 103.5 |
//! | priority, own main, a land listed | the land `land` ranks L1 to L4 | the drop that covers the hand's largest colour gap is the one that unlocks the most cards | 305.1 |
//! | priority, a cast the engine allows | `cast` (HB3; a stub in HB2) | | 601.2 |
//! | priority, an ability listed | `ability` (HB4; a stub in HB2) | | 602 |
//! | priority, anything else | pass (class `PASS`, entry 0) | | 117.3d |
//! | a mana window | done if listed, else abandon if listed and cast nothing more this turn | the engine pays | 601.2g, 601.2h |
//! | declare attackers | `combat` and `attack` (HB5; a stub in HB2) | | 508.1 |
//! | declare blockers | `block` (HB6; a stub in HB2) | | 509.1 |
//! | a target | `target`: R1 to R7 below | a target of one's own is never taken while an opponent's is listed, and the face ranks below every creature | 601.2c |
//! | a trigger order | `choose`: the most valuable source first, ties to the lowest index | the source the board says is worth most goes on the stack first and resolves last | 603.3b |
//! | an optional trigger, a commander's return, a mode | `choose`: yes, the command zone, the first listed | the offer is a gain, and the command zone is where a commander is castable from | 608.2d, 903.9a, 700.2 |
//! | every other choose | `choose` answers nothing, so `heuristic-v0` does | the stage is not ported | 117.3d |
//!
//! # Overflow
//!
//! Every board table is a fixed array sized by a named constant. A decision
//! that does not fit is counted once in the [`Note`]
//! ([`Note::OVERFLOW`]) and answered by
//! [`Heuristic`] instead, never a panic.
//!
//! # Porting
//!
//! The behaviour is gorge's; the code and docs are gaussian's. Each stage
//! module names the gorge file and the rule labels it ports in its own doc.

mod ability;
mod attack;
mod block;
mod board;
mod cast;
mod choose;
mod combat;
mod land;
mod target;

use gx_compile::layout::types::INSTANT;
use gx_core::control::DecisionKind;
use gx_core::control::Topic;
use gx_core::control::step::id as stepid;
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};

use crate::heuristic::Heuristic;
use crate::obs::Note;
use crate::{Ctx, Info, Policy, Tier};

use board::Board;

/// No turn.
const NEVER: u32 = u32::MAX;

/// What the policy remembers between decisions, fixed-size and `Copy`.
///
/// A later lane keys its own cached derivation by turn or combat here. HB5
/// keys the combat's declared mask by turn and the step cursor, so a clone in
/// a walk recomputes the same declaration; every other fact its rules read is
/// re-derived from the view.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// A mulligan was taken: the next hand is kept.
    mulled: bool,
    /// The turn a cast was abandoned in: nothing more is cast in it.
    no_cast: u32,
    /// A board table overflowed since the last [`reset`](Policy::reset).
    overflow: bool,
    /// The combat the declared mask belongs to: turn and step cursor.
    combat: (u32, u8),
    /// The attacking creatures this combat, one bit per creature-census row.
    declared: u64,
}

impl Memory {
    const NEW: Memory = Memory {
        mulled: false,
        no_cast: NEVER,
        overflow: false,
        combat: (NEVER, 0),
        declared: 0,
    };
}

/// The default policy port, stage by stage.
#[derive(Clone, Copy, Debug)]
pub struct Hbot {
    m: Memory,
    /// `heuristic-v0`: the answer of every stage HB2 has not ported.
    fallback: Heuristic,
}

/// `hbot`'s description.
pub static INFO: Info = Info {
    name: "hbot",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

impl Hbot {
    /// A fresh `hbot`.
    pub const fn new() -> Self {
        Hbot {
            m: Memory::NEW,
            fallback: Heuristic::new(),
        }
    }

    /// CR 103.5: keep 2 to 5 lands, else mulligan once (as `heuristic-v0`;
    /// gorge's library-ratio rule needs the library land count, deferred).
    fn mulligan(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        let lands = v
            .objects()
            .filter(|o| o.place == Place::Hand && o.types & gx_compile::layout::types::LAND != 0)
            .count();
        let keep = self.m.mulled || (2..=5).contains(&lands);
        let i = if keep {
            first(p, class::KEEP)
        } else {
            first(p, class::MULLIGAN)
        };
        if i.is_some_and(|i| {
            p.codes
                .get(i)
                .is_some_and(|&c| class_of(c) == class::MULLIGAN)
        }) {
            self.m.mulled = true;
        }
        i
    }

    /// Priority (CR 117): land, cast, ability, pass, in gorge's order
    /// (`policy.go:518-633`).
    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>, b: &Board) -> Option<usize> {
        if v.stack_len() != 0 {
            return pass(p);
        }
        let t = v.turn();
        if v.active() != 0 {
            // CR 513.1: an opponent's end step, an instant only.
            if v.step() == stepid::END && self.m.no_cast != t && cast_listed(v, p, true) {
                return cast::choose(v, p, b);
            }
            return pass(p);
        }
        let step = v.step();
        if step != stepid::MAIN1 && step != stepid::MAIN2 {
            return pass(p);
        }
        // CR 305.1: the land drop ranks before the cast (gorge's own order).
        if let Some(i) = land::choose(v, p, b) {
            return Some(i);
        }
        if self.m.no_cast == t {
            return pass(p);
        }
        if cast_listed(v, p, false) {
            return cast::choose(v, p, b);
        }
        if activate_listed(p) {
            return ability::choose(v, p, b);
        }
        pass(p)
    }

    /// A mana window (CR 601.2g).
    fn window(&mut self, p: &Pending<'_>, turn: u32) -> Option<usize> {
        if let Some(i) = p.codes.iter().position(|&c| decode(c) == Action::Done) {
            return Some(i);
        }
        let i = p.codes.iter().position(|&c| decode(c) == Action::Abandon)?;
        // CR 601.2h: give the cast up, and cast nothing more this turn.
        self.m.no_cast = turn;
        Some(i)
    }
}

impl Default for Hbot {
    fn default() -> Self {
        Self::new()
    }
}

/// The first listed code of class `c`.
fn first(p: &Pending<'_>, c: u8) -> Option<usize> {
    p.codes.iter().position(|&x| class_of(x) == c)
}

/// The pass: the `PASS` code, entry 0 of a priority list (CR 117.3d).
fn pass(p: &Pending<'_>) -> Option<usize> {
    first(p, class::PASS)
}

/// The object `n` names, if the seat lists it.
fn object(v: &SeatView<'_>, n: Named) -> Option<Object> {
    match n {
        Named::Object(at) => v.objects().nth(usize::from(at)),
        _ => None,
    }
}

/// Whether the list holds a cast the gate takes: an instant while
/// `instants_only`, else any cast.
fn cast_listed(v: &SeatView<'_>, p: &Pending<'_>, instants_only: bool) -> bool {
    let Ok(o) = v.options(p) else {
        return false;
    };
    o.iter().any(|a| {
        a.class == class::CAST
            && object(v, a.subject).is_some_and(|c| !instants_only || c.types & INSTANT != 0)
    })
}

/// Whether the list holds an activated ability.
fn activate_listed(p: &Pending<'_>) -> bool {
    p.codes.iter().any(|&c| class_of(c) == class::ACTIVATE)
}

impl Policy for Hbot {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.m = Memory::NEW;
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        // `heuristic-v0` answers every decision, not only the ones a stage
        // leaves `None`: its memory holds the mulligan, the abandoned cast
        // and the combat's block rows, so skipping a decision would leave it
        // stale at the next one. The answer is used whenever a stage says
        // `None` (and on a table overflow).
        let fallback = self.fallback.choose(v, p, cx);
        self.m.overflow = false;
        // One fill per decision, lazily by kind.
        let b = match p.kind {
            DecisionKind::Priority => Board::priority(v, p),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => Board::combat(v, p),
            DecisionKind::Choose if p.topic == Topic::Target => Board::target(v, p),
            DecisionKind::TriggerOrder => Board::trigger(v, p),
            _ => Board::EMPTY,
        };
        if b.overflow {
            self.m.overflow = true;
            return fallback;
        }
        let i = match p.kind {
            DecisionKind::Mulligan => self.mulligan(v, p),
            DecisionKind::Priority => self.priority(v, p, &b),
            DecisionKind::DeclareAttackers => combat::choose(v, p, &b, &mut self.m),
            DecisionKind::DeclareBlockers => block::choose(v, p, &b),
            DecisionKind::Choose if p.topic == Topic::Mana => self.window(p, v.turn()),
            DecisionKind::Choose if p.topic == Topic::Target => target::choose(v, p, &b),
            DecisionKind::Choose | DecisionKind::TriggerOrder => choose::choose(v, p, &b),
        };
        i.and_then(|i| u16::try_from(i).ok()).unwrap_or(fallback)
    }

    fn note(&self) -> Note {
        Note {
            has: if self.m.overflow { Note::OVERFLOW } else { 0 },
            ..Note::NONE
        }
    }
}
