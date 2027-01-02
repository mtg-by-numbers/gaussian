//! `gx-front::lower::lanes::once_each_turn`: an optional action limited to once
//! each turn as the end of a triggered ability (CR 603.2h, 608.2d): a
//! `PlayersDo` of the controller, optional, limited, with one program. It lowers
//! to [`Effect::MayOnceEachTurn`] around the program's effects; the limit is on
//! the action, not `TriggerEvent::OnceEachTurn`. Steps before it are done each time the
//! ability resolves; they are read for one cast only. Any other `PlayersDo` is for its reader to refuse.

use crate::lower::{field, holds};
use super::super::{args, kind, shape};
use super::m1_thisway::with;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

/// This lane's hooks: the triggered ability.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    ..Hooks::NONE
};

fn is_true(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
}

fn is_false(v: &Value) -> bool {
    matches!(v, Value::Bool(false))
}

/// The args of the action's `Program` when the instruction `inst` is a `PlayersDo` of
/// the controller, optional, limited, with one program and no "otherwise".
fn once_program(inst: &Value) -> Option<&Value> {
    let op = field(args(inst), "operation");
    if kind(inst) != Some("Effect") || kind(op) != Some("PlayersDo") {
        return None;
    }
    let a = args(op);
    let you = field(a, "players");
    let one_you = kind(you) == Some("One") && kind(args(you)) == Some("AbilityController");
    let [prog] = field(a, "body").arr()? else {
        return None;
    };
    let ok = one_you
        && is_true(field(a, "optional"))
        && is_true(field(a, "once_each_turn"))
        && is_false(field(a, "any_one"))
        && field(a, "otherwise").arr().is_some_and(<[Value]>::is_empty)
        && kind(prog) == Some("Program");
    ok.then(|| args(prog))
}

/// The steps before the action and the args of its `Program` when the trigger `x` ends with exactly
/// "you may do <program>, only once each turn": one `PlayersDo` of the
/// controller, optional, limited, with nothing after it. The parser wraps
/// some such triggers twice in the same `PlayersDo` node; one identical wrapper
/// is peeled, while any different nested `PlayersDo` stays refused by name.
fn program(x: &Value) -> Option<(&[Value], &Value)> {
    if !x.get("intervening_if").is_none_or(Value::is_null) {
        return None;
    }
    let steps = |body| field(body, "instructions").arr();
    let (last, before) = steps(field(x, "body"))?.split_last()?;
    let prog = once_program(last)?;
    let prog = match steps(prog) {
        Some([inst]) => once_program(inst).unwrap_or(prog),
        _ => prog,
    };
    let plain = !holds(prog, "PlayersDo") && !before.iter().any(|i| holds(i, "PlayersDo"));
    plain.then_some((before, prog))
}

/// `prog` with the steps `before` put first, so that it can name what they observed.
fn joined(before: &[Value], prog: &Value) -> Value {
    let steps = field(prog, "instructions").arr().unwrap_or(&[]);
    with(prog, "instructions", Value::Arr([before, steps].concat()))
}

/// A triggered ability that is the limited action, alone or after other steps (CR 603.2h).
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let (before, prog) = program(x)?;
    Some(
        shared_triggered(&with(x, "body", joined(before, prog)), ev).and_then(|a| match a {
            Ability::Triggered { event, mut body } => {
                // An event condition leads the effects (`flow::filtered`): it is
                // the row's, not the action's.
                let led = matches!(body.effects.first(), Some(Effect::Intervening(_)));
                let mut steps = body.effects.split_off(usize::from(led));
                // Of the steps read as one only the last, the cast, is the action: the pick of it is the yes.
                if !before.is_empty() {
                    let Some(cast @ Effect::PlayCards(_)) = steps.pop() else {
                        return Err(shape("once each turn after other steps"));
                    };
                    body.effects.append(&mut steps);
                    steps = vec![Effect::May(vec![cast])];
                }
                body.effects.push(Effect::MayOnceEachTurn(steps));
                Ok(Ability::Triggered { event, body })
            }
            _ => Err(shape("once each turn outside a trigger")),
        }),
    )
}
