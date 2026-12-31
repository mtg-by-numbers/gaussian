//! `gx-front::lower::lanes::pay_by_cast`: an optional cast of one card whose
//! two outcomes, cast or not cast, each have their own steps (CR 608.2g,
//! 608.2c, 608.2d).
//!
//! The release spells it as an optional `PayCost` of the controller with one
//! `PlayerAction` part whose body is one `PlayCards` of `CastSpell` (one card,
//! free or at its cost), then an `If` on that payment: the cast outcome is the
//! `then` arm, the other is a `Not` of the payment or the `otherwise` arm.
//! Choosing to cast is not casting (the pick list has no yes or no), so
//! [`super::pay_by_doing`] takes no cast.
//!
//! The pair lowers to one [`Effect::MayCast`]: the first list is the cast and
//! then the steps of the cast outcome, the second is the steps of the other. The
//! compile reads whether a spell was cast, not whether the player said yes.
//!
//! The cards cast are the hideaway card, the card an earlier exile moved, or
//! any set `filter::set` lowers: one card, free or paid for. Another actor, a
//! count over one, a cast into exile, another term and a second payment keep
//! the refusal. So do the steps of a card not cast that stand only under the
//! condition of the cast ([`told_apart`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use super::pay_by_doing::{field, holds, instrs, is_you as you};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::play::PlayCards;

/// This lane's hooks: none; [`pair`] is called from `ability::instructions`.
pub const HOOKS: Hooks = Hooks::NONE;

/// What the lane read: the `PlayCards` arguments and the steps of each outcome.
struct Plan<'a> {
    cast: &'a Value,
    then: &'a [Value],
    declined: &'a [Value],
}

/// The `PlayCards` arguments of the one cast of an optional payment by the
/// controller, or `None` for any other payment.
fn cast_of(a: &Value) -> Option<&Value> {
    if !matches!(a.get("optional"), Some(Value::Bool(true))) || !you(field(a, "player")) {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let pa = part.get("PlayerAction")?;
    let [one] = instrs(field(pa, "body")) else {
        return None;
    };
    let op = field(args(one), "operation");
    let none =
        matches!(field(args(one), "result"), Value::Int(n) if *n >= super::m1p_implied::UNREAD);
    let actor = field(args(op), "actor");
    (you(field(pa, "player"))
        && kind(one) == Some("Effect")
        && none
        && kind(op) == Some("PlayCards")
        && field(args(op), "action").str() == Some("CastSpell")
        && kind(actor) == Some("One")
        && you(args(actor)))
    .then(|| args(op))
}

/// The pair at `at`, if it is exactly one in `ins`.
fn matched(ins: &[Value], at: usize) -> Option<Plan<'_>> {
    let (pay, iff) = (ins.get(at)?, ins.get(at + 1)?);
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") {
        return None;
    }
    let op = field(args(pay), "operation");
    if kind(op) != Some("PayCost") {
        return None;
    }
    let cast = cast_of(args(op))?;
    let result = field(args(pay), "result");
    let a = args(iff);
    let cond = field(a, "condition");
    let chosen = |c: &Value| kind(c) == Some("PaymentChosen") && args(c) == result;
    let (then, declined) = if chosen(cond) {
        (field(a, "then"), field(a, "otherwise"))
    } else if kind(cond) == Some("Not") && chosen(args(cond)) {
        (field(a, "otherwise"), field(a, "then"))
    } else {
        return None;
    };
    let (then, declined) = (instrs(then), instrs(declined));
    let inner = |x: &Value| holds(x, "PayCost") || holds(x, "PaymentChosen");
    let others = ins
        .iter()
        .enumerate()
        .any(|(i, x)| i != at && i != at + 1 && inner(x));
    (!others && !then.iter().any(inner) && !declined.iter().any(inner)).then_some(Plan {
        cast,
        then,
        declined,
    })
}

/// The index, among the effects of `ins[..at]`, of the move the cast's cards
/// are the result of: an exile of the top card, then a cast of that card
/// (CR 608.2c, 400.7).
fn moved_before(ins: &[Value], at: usize, cards: &Value) -> Result<usize, Refusal> {
    let r = args(args(cards));
    let prev = at.checked_sub(1).and_then(|i| ins.get(i));
    let op = prev.map_or(&Value::Null, |p| field(args(p), "operation"));
    let to_exile = field(args(op), "destination").get("Exile").is_some();
    let same = prev.is_some_and(|p| field(args(p), "result") == field(r, "result"));
    if kind(op) != Some("Move") || !to_exile || !same || field(r, "phase").str() != Some("After") {
        return Err(shape("cast result"));
    }
    crate::lower::results::start(&ins[..at])?
        .checked_sub(1)
        .ok_or_else(|| shape("cast result"))
}

/// The one cast: the hidden card, or one card of a lowered set, free or paid for.
fn cast(a: &Value, ins: &[Value], at: usize) -> Result<Effect, Refusal> {
    if crate::lower::play::hidden(a) {
        crate::lower::play::read_terms(a);
        return Ok(Effect::PlayHidden { link: 0 });
    }
    let (free, into_exile, any_mana_type) = crate::lower::play::terms(a)?;
    let count = field(a, "count");
    if crate::lower::ability::count_one(count).ok() != Some(1) {
        return Err(shape("play cards count"));
    }
    let (cards, asked) = crate::lower::play::peel_matching(field(a, "cards"), None);
    let set = if kind(cards) == Some("One") && kind(args(cards)) == Some("Result") {
        let k = moved_before(ins, at, cards)?;
        gx_ir::filter::ObjSet::Moved(u8::try_from(k).map_err(|_| shape("cast result"))?)
    } else {
        crate::lower::filter::set(cards)?
    };
    let (set, spell_filter) = match asked {
        Some(f) => crate::lower::play::whose_spell(set, crate::lower::filter::filter(f)?)?,
        None => (set, None),
    };
    crate::lower::play::read_terms(a);
    Ok(Effect::PlayCards(Box::new(PlayCards {
        set,
        copies: crate::lower::play::times(a)?,
        by: PlayerRef::You,
        free,
        instead: None,
        count: 1,
        into_exile,
        plays: false,
        any_mana_type,
        spell_filter,
    })))
}

/// Refuses the arms of an `If` whose condition let a card be cast when the steps for "if you don't
/// cast it" stand in that arm alone: they hold for a card that never could be cast as well (CR
/// 608.2c), and a step of the condition only ("... unless you cast it") is nested the same way.
/// With the steps in the other arm too, both are told and nothing refuses.
pub(in crate::lower) fn told_apart(then: &[Effect], otherwise: &[Effect]) -> Result<(), Refusal> {
    let left = |e: &Effect| matches!(e, Effect::MayCast(arms) if !arms[1].is_empty());
    if otherwise.is_empty() && then.iter().any(left) {
        return Err(shape("step for a card not cast"));
    }
    Ok(())
}

/// The effects of the pair at `at` in `ins` and the instructions it took, or
/// `None` for any other shape (`ability::instructions`).
pub fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let p = matched(ins, at)?;
    let res = cast(p.cast, ins, at).and_then(|first| {
        let mut done = vec![first];
        done.extend(instructions(p.then)?);
        Ok(vec![Effect::MayCast(Box::new([
            done,
            instructions(p.declined)?,
        ]))])
    });
    Some((2, res))
}
