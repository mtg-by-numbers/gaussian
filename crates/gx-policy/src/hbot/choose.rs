//! The other choices of `hbot` (HB7): YES_NO, STATE_BASED, ANNOUNCE and the
//! trigger order, on every `Choose` and every `TriggerOrder` decision the
//! frame sends here. The behaviour is gorge's (`bots/botpolicy/policy.go:683-719`
//! for the optional trigger and the commander's return,
//! `bots/botpolicy/trigger.go:1-40` for the trigger order,
//! `bots/botpolicy/policy.go:1282-1365` for the modes); the code and the docs
//! are gaussian's.
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | an optional trigger | yes: the listed `CHOOSE \| 1` | an offered effect that costs nothing is taken; a "you may pay" ask is only posed when the payer can pay it | 603.3b, 608.2d, 118.12 |
//! | an optional choice taken before at this very state, this turn | no: the listed `CHOOSE \| 0` | taking it led back to itself, and only the seat's own "no" ends a loop of optional choices (#6577) | 732.2a, 104.4b |
//! | a commander's return | the command zone: the listed `CHOOSE \| 1` | the offer is posed only for a commander in a graveyard or exile (903.9a), and the command zone is where it is castable from | 903.9a, 903.8 |
//! | the legend rule | the first listed | the rule keeps one of the seat's own; nothing here distinguishes them, and nothing draws | 704.5j |
//! | a mode or a share | the first listed | gorge answers the first of `Min` options in offer order | 700.2, 601.2b |
//! | a trigger order | the source's worth, most valuable first, ties to the lowest listed index | `30 + 4 * power` for a creature, else its mana value: the trigger the board says is worth most goes on the stack first and resolves last | 603.3b |
//! | a cost paid with permanents | [`price`](super::price) | a pick past the cost buys nothing | 601.2h |
//! | `hbot-v3`: a creature type or a colour | [`own`](super::own): the one most of the seat's known creatures have | what the choice names is most often helped | 614.1c, 205.3m, 105.1 |
//! | anything else | `None`, so the frame answers as `heuristic-v0` | the stage is not ported | 117.3d |
//!
//! Two cases the view cannot tell, each answered the way gorge does when its
//! marker is absent:
//!
//! - the decline gorge takes for an effect's delayed body with no host
//!   (`policy.go:683-692`) is keyed on a decision marker gaussian does not
//!   put in the seat view, so every optional ask is taken: a "you may" posed
//!   by an effect always has a resolver to hand the answer to.
//! - the "leave it where it is" answer for a commander in a zone it is
//!   castable from under a permission the move would end (`policy.go:693-719`)
//!   is keyed on an option mode: gaussian lists the 903.9a offer as two bare
//!   numbers (`CHOOSE | 0`, `CHOOSE | 1`, `control/commander.rs`), so no
//!   permission is readable and the command zone is taken.
//!
//! The X of an announcement has no arm for the same reason: a mode, an X and
//! a share are one `Topic::Announce` number in the view, so the first listed
//! value is the answer for all three (as it already was under `heuristic-v0`).
//! Neither case is exercised by the four fixed decks: none of their cards
//! prints `{X}`, and no commander is offered while a permission holds it.

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::{class, class_of};
use gx_encode::{Pending, SeatView};

use super::board::Board;
use crate::repeat::TurnHistory;

/// The `CHOOSE` argument of "yes" (`control/choose::flow`).
const YES: u32 = 1;
/// The `CHOOSE` argument of "no".
const NO: u32 = 0;

/// The listed number a 903.9a answer puts the commander in the command zone
/// with (`control/commander.rs`: `CHOOSE | 0` stays, `CHOOSE | 1` moves).
const COMMAND_ZONE: i32 = 1;

/// The trigger order (CR 603.3b): the listed `ORDER` codes ranked by their
/// source's worth, most valuable first, ties to the lowest listed index.
fn trigger_order(b: &Board) -> Option<usize> {
    let mut best: Option<(i32, usize)> = None;
    for i in 0..b.n_ord {
        let worth = b.ord.get(i).copied().unwrap_or(0);
        if best.is_none_or(|(w, _)| worth > w) {
            best = Some((worth, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The listed `CHOOSE | arg`.
fn listed(p: &Pending<'_>, arg: u32) -> Option<usize> {
    p.codes
        .iter()
        .position(|&c| class_of(c) == class::CHOOSE && gx_core::legal::arg_of(c) == arg)
}

/// An optional choice: yes (CR 608.2d, 118.12), unless the yes already led
/// back to this state this turn (CR 732.2a, 104.4b).
pub(super) fn optional(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    repeat: &mut TurnHistory,
) -> Option<usize> {
    let yes = listed(p, YES)?;
    if repeat.taken_before(v) {
        return listed(p, NO).or(Some(yes));
    }
    Some(yes)
}

/// A state-based choice: a commander's return goes to the command zone
/// (CR 903.9a), the legend rule keeps the first listed (CR 704.5j).
fn state_based(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let o = v.options(p).ok()?;
    // The 903.9a offer is the one `Number` operand a state-based choice has
    // (`SeatView::options` reads it from the `Sba` frame's choice byte); the
    // legend rule lists objects, which read as `Unknown`.
    if o.operand() != gx_encode::view::Operand::Number {
        return (!o.is_empty()).then_some(0);
    }
    o.iter()
        .position(|a| a.class == class::CHOOSE && a.value == COMMAND_ZONE)
}

/// A mode, an X or a share (CR 700.2, 601.2b): the first listed.
fn first_listed(p: &Pending<'_>) -> Option<usize> {
    p.codes.iter().position(|&c| class_of(c) == class::CHOOSE)
}

/// The listed answer the rules above pick, or `None` for a decision the port
/// leaves to `heuristic-v0`.
///
/// `v3` adds the rules `hbot-v3` has over `hbot`.
pub(super) fn choose(v: &SeatView<'_>, p: &Pending<'_>, b: &Board, v3: bool) -> Option<usize> {
    if p.kind == DecisionKind::TriggerOrder {
        return trigger_order(b);
    }
    match p.topic {
        Topic::StateBased => state_based(v, p),
        Topic::Announce => first_listed(p),
        Topic::Permanent => {
            super::price::choose(v, p).or_else(|| v3.then(|| super::price::least(v, p)).flatten())
        }
        Topic::Hand if v3 => super::price::least(v, p),
        Topic::Plain if v3 => super::own::choose(v, p),
        _ => None,
    }
}
