//! `gx-front::lower::lanes::once_each_turn`: an optional action limited to once
//! each turn as the whole body of a triggered ability (CR 603.2h, 608.2d): a
//! `PlayersDo` of the controller, optional, limited, with one program. It lowers
//! to [`Effect::MayOnceEachTurn`] around the program's effects; the limit is on
//! the action, not `TriggerEvent::OnceEachTurn`. Any other `PlayersDo` keeps its
//! refusal by name, `exempt` answering false for it.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none, exempt only in [`program`]'s shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the triggered ability and the census exemption.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn is_true(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
}

fn is_false(v: &Value) -> bool {
    matches!(v, Value::Bool(false))
}

/// Whether `v` holds a node of kind `k` anywhere.
fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// The `Triggered` args of `a` (a presentation wrapper aside).
fn trigger_args(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_args(args(a).get("ability")?),
        Some("Triggered") => Some(args(a)),
        _ => None,
    }
}

/// The args of the action's `Program` when `body` is a single `PlayersDo` of
/// the controller, optional, limited, with one program and no "otherwise".
fn once_program(body: &Value) -> Option<&Value> {
    let [inst] = field(body, "instructions").arr()? else {
        return None;
    };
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

/// The args of the action's `Program` when the trigger `x` is exactly "you may
/// do <program>, only once each turn": the whole body one `PlayersDo` of the
/// controller, optional, limited, with nothing else to it. The parser wraps
/// some such triggers twice in the same `PlayersDo` node; one identical wrapper
/// is peeled, while any different nested `PlayersDo` stays refused by name.
fn program(x: &Value) -> Option<&Value> {
    if !x.get("intervening_if").is_none_or(Value::is_null) {
        return None;
    }
    let inner = once_program(field(x, "body"))?;
    let inner = once_program(inner).unwrap_or(inner);
    (!holds(inner, "PlayersDo")).then_some(inner)
}

/// `x` with its body replaced by the action's program.
fn with_body(x: &Value, prog: &Value) -> Value {
    Value::Obj(
        x.obj()
            .unwrap_or(&[])
            .iter()
            .map(|(k, v)| {
                let v = if k == "body" { prog.clone() } else { v.clone() };
                (k.clone(), v)
            })
            .collect(),
    )
}

/// The census exemption: `Operation::PlayersDo` in a trigger this lane lowers.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::PlayersDo" && trigger_args(a).and_then(program).is_some()
}

/// A triggered ability that is the limited action alone (CR 603.2h).
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let prog = program(x)?;
    Some(
        shared_triggered(&with_body(x, prog), ev).and_then(|a| match a {
            // An event condition leads the effects (`flow::filtered`): it is
            // the row's, not the action's.
            Ability::Triggered { body, .. }
                if matches!(body.effects.first(), Some(Effect::Intervening(_))) =>
            {
                Err(shape("once each turn with an event condition"))
            }
            Ability::Triggered { event, mut body } => {
                body.effects = vec![Effect::MayOnceEachTurn(core::mem::take(&mut body.effects))];
                Ok(Ability::Triggered { event, body })
            }
            _ => Err(shape("once each turn outside a trigger")),
        }),
    )
}
