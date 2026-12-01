//! `gx-front::lower::modal`: the modal lowering family: a spell that says
//! "choose one", its mode chosen as the spell is cast (CR 700.2, 700.2a,
//! 601.2b), and each mode's own targets (CR 700.2c, 601.2c).
//!
//! A spell ability whose `modes` asks exactly one (the minimum and the
//! maximum the constant 1), its chooser the controller, availability any,
//! repetition once each, acceptance required, lowers to a body of one
//! [`Effect::Modal`]. The modes' targets are concatenated in mode order
//! into the body's one target list, and each mode's `Target(i)` is renumbered
//! by the number of targets before it, so the compiled routine reads a mode's
//! targets from the same registers whichever mode is chosen.
//!
//! Refused by name: any other count (`shape:modes count`: choose two, one or
//! more, a conditional count), another shape (`shape:modes rules`,
//! `shape:modes budget`, `shape:modes outer`, `shape:mode requires`), more
//! than [`MAX_MODES`] modes (`engine:modes`) and more than [`MAX_TARGETS`]
//! targets in all (`engine:mode targets`). A triggered or activated modal
//! ability keeps today's `ModeSelection` (its mode stage is in the trigger
//! and activate frames).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, body};
use super::{Refusal, args, empty, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::Body;
use gx_ir::modal::{MAX_MODES, MAX_TARGETS, Modal};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "ModeChooser::Controller",
    "ModeMechanism::Announced",
    "ModeAvailability::Any",
    "ModePicking::PlayerChoice",
    "ModeRepetition::OnceEach",
    "ModeAcceptance::Required",
    "ModeTargetPolicy::MayShare",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "modal/1";

/// The ability a `Spell` ability's arguments `x` whose announcement has
/// modes lower to, or `None` for today's `ModeSelection` refusal
/// (`super::ability::ability`): a spell with modes lowers here, and `None`
/// is for arguments that have none.
pub fn spell(x: &Value) -> Option<Result<Ability, Refusal>> {
    let modes = x.get("announcement")?.get("modes")?;
    if modes.is_null() {
        return None;
    }
    Some(lower(x, modes).map(Ability::Spell))
}

/// The constant `v` names, if it is one.
fn constant(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    if kind(v) != Some("Constant") {
        return None;
    }
    args(v).int()
}

/// Whether member `k` of `v` is the string `want`.
fn is(v: &Value, k: &str, want: &str) -> bool {
    v.get(k).and_then(Value::str) == Some(want)
}

/// One "choose one" spell: its `modes` checked and each mode lowered.
fn lower(x: &Value, modes: &Value) -> Result<Body, Refusal> {
    let count = modes.get("count");
    let one = |k| constant(count.and_then(|c| c.get(k))) == Some(1);
    if !one("minimum") || !one("maximum") {
        return Err(shape("modes count"));
    }
    let announced = modes
        .get("mechanism")
        .and_then(|m| m.get("Announced"))
        .is_some_and(|a| is(a, "chooser", "Controller") && is(a, "method", "PlayerChoice"));
    let rules = modes.get("rules");
    let rule = |k: &str, want: &str| rules.is_some_and(|r| is(r, k, want));
    if !announced
        || !rule("acceptance", "Required")
        || !rule("availability", "Any")
        || !rule("repetition", "OnceEach")
        || !rule("targets", "MayShare")
        || !null(rules.and_then(|r| r.get("surcharge")))
    {
        return Err(shape("modes rules"));
    }
    if !null(modes.get("budget")) {
        return Err(shape("modes budget"));
    }
    // The spell's own targets and instructions are the modes' alone.
    let outer = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .is_some_and(|i| !empty(Some(i)));
    let own = x
        .get("announcement")
        .and_then(|a| a.get("targets"))
        .is_some_and(|t| !empty(Some(t)));
    if outer || own {
        return Err(shape("modes outer"));
    }
    let options = modes.get("options").and_then(Value::arr).unwrap_or(&[]);
    if options.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    let (mut targets, mut list) = (Vec::new(), Vec::new());
    for o in options {
        if !null(o.get("requires")) || o.get("weight").and_then(Value::int) != Some(1) {
            return Err(shape("mode requires"));
        }
        let own = announcement(o.get("announcement"))?;
        let first = u8::try_from(targets.len()).map_err(|_| "engine:mode targets".to_owned())?;
        if targets.len() + own.len() > MAX_TARGETS {
            return Err("engine:mode targets".into());
        }
        let shifted = o.get("body").map(|b| shift(b, i64::from(first)));
        let effects = body(shifted.as_ref(), Vec::new())?.effects;
        targets.extend(own);
        list.push((first, effects));
    }
    if list.len() < 2 {
        return Err(shape("modes count"));
    }
    Ok(Body {
        targets,
        effects: vec![gx_ir::effect::Effect::Modal(Box::new(Modal {
            modes: list,
        }))],
    })
}

/// `v` with every target slot it names moved up by `by`: a mode's body is
/// written for its own targets from 0, and the body's list holds the modes'
/// in order (`Target { slot, index }` and `Targets(slot)`).
fn shift(v: &Value, by: i64) -> Value {
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| shift(x, by)).collect()),
        Value::Obj(m) => {
            let k = kind(v);
            Value::Obj(
                m.iter()
                    .map(|(n, x)| {
                        let moved = match (n.as_str(), k) {
                            ("args", Some("Target")) => slot(x, by),
                            ("args", Some("Targets")) => match x.int() {
                                Some(s) => Value::Int(s + by),
                                None => x.clone(),
                            },
                            _ => shift(x, by),
                        };
                        (n.clone(), moved)
                    })
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// A `Target`'s arguments with `slot` moved up by `by`.
fn slot(a: &Value, by: i64) -> Value {
    match a {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(n, x)| match (n.as_str(), x.int()) {
                    ("slot", Some(s)) => (n.clone(), Value::Int(s + by)),
                    _ => (n.clone(), x.clone()),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}
