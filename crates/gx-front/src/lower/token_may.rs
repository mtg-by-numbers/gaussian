//! `gx-front::lower::token_may`: a replacement that lets the controller make
//! as many tokens of another face as the event would, in their place (CR
//! 614.1a, 616.1).
//!
//! The event is the tokens the controller creates, of every kind. The body is
//! one `ChooseAction` by the controller over programs that each hold one
//! `ModifyEvent` `ReplaceTokens`: an alternative makes as many tokens of one
//! face as the event would (no copy of the event's own, one for each it makes),
//! and the last keeps the event (one copy, no token), which is the answer to
//! take none of them. That shape is [`Repl::TokensMay`]; any other keeps its
//! refusal. The same choice about the first tokens of a turn, for copies of what the source is attached to, is
//! [`Repl::FirstTokensCopyHost`].
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::{change, change_token, you_create};
use super::{args, filter, kind};
use crate::json::Value;
use gx_ir::ability::Repl;
use gx_ir::filter::{PlayerRef, PlayerSet};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The replacement a `ChooseAction` body of a `Tokens` event lowers to, or
/// `None` for any other shape.
pub(super) fn repl(event: &Value, x: &Value) -> Option<Repl> {
    let faces = alternatives(event, x)?.into_iter();
    let faces = faces.map(|made| change_token(made, PlayerRef::You).ok());
    Some(Repl::TokensMay(faces.collect::<Option<_>>()?))
}

/// The same of a `Tokens` event that is the first of its turn: the one alternative is a plain copy of what the
/// source is attached to.
pub(super) fn first(event: &Value, x: &Value) -> Option<Repl> {
    let [made] = alternatives(event, x)?[..] else {
        return None;
    };
    let copy = field(made, "recipe").get("Copy")?;
    let of = field(copy, "object");
    // CR 111.1: an effect is what creates a token, so `effect_only` names the same events either way.
    let by_any = matches!(field(event, "effect_only"), Value::Bool(_));
    (by_any
        && field(made, "words").str() == Some("CreatingEffect")
        && field(copy, "exceptions").arr()?.is_empty()
        && kind(of) == Some("AttachedTo")
        && kind(args(of)) == Some("Source"))
    .then_some(Repl::FirstTokensCopyHost)
}

/// What each alternative makes, as many as the event would.
fn alternatives<'a>(event: &Value, x: &'a Value) -> Option<Vec<&'a Value>> {
    if !you_create(event) || kind(field(event, "tokens")) != Some("Any") {
        return None;
    }
    let [one] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let op = args(one).get("operation")?;
    if kind(one) != Some("Effect")
        || kind(op) != Some("ChooseAction")
        || filter::player_set(field(args(op), "actor")).ok()? != PlayerSet::One(PlayerRef::You)
        // CR 701.55a: a villainous choice is an opponent's, not the controller's.
        || matches!(field(args(op), "villainous"), Value::Bool(true))
    {
        return None;
    }
    let (keep, swaps) = args(op).get("options")?.arr()?.split_last()?;
    if swaps.is_empty() || !is_keep(keep)? {
        return None;
    }
    let mut all = Vec::new();
    for option in swaps {
        let change = one_change(option)?.get("ReplaceTokens")?;
        let [made] = field(change, "tokens").arr()? else {
            return None;
        };
        if field(change, "copies").int() != Some(0)
            || kind(field(made, "amount")) != Some("EventAmount")
        {
            return None;
        }
        all.push(made);
    }
    Some(all)
}

/// The one `ModifyEvent` change of a `Program` option.
fn one_change(option: &Value) -> Option<&Value> {
    let program = (kind(option) == Some("Program")).then(|| args(option))?;
    let [i] = program.get("instructions")?.arr()? else {
        return None;
    };
    change(i)
}

/// Whether `option` is the one that leaves the event alone: one copy, no token.
fn is_keep(option: &Value) -> Option<bool> {
    let c = one_change(option)?.get("ReplaceTokens")?;
    Some(field(c, "copies").int() == Some(1) && field(c, "tokens").arr()?.is_empty())
}
