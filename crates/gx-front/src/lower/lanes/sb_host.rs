//! `gx-front::lower::lanes::sb_host`: "choose a permanent, attach this to it"
//! (CR 608.2d, 701.3a), the top `Operation::ChooseObjects` shape of #3755.
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you \| ControllerOf(..), objects: battlefield set, count: AsManyAsCan 1 }`, then `Attach { attachments: One(Source \| Target(i)), host: Result(choice) }` | `Effect::AttachToChosen { what, player, set }` |
//!
//! "That land's controller attaches this Aura to a land of their choice."
//! The choice is made as the instruction resolves and is no target (CR 115.10);
//! it is one pick list over the set, never a yes or no first. Inside an
//! `Optional` ("you may attach it to a creature") the same pair lowers inside
//! the `May`. Any other pair, a second use of the choice and a set of
//! attachments keep the `ChooseObjects` refusal.
//!
//! The pair is matched by [`pair`] (asked from `lanes::m1_t15::pair`); [`exempt`]
//! accepts the kind only where every `ChooseObjects` of the ability is taken by
//! `m1_t15`, so this lane only answers its own shape.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::with;
use crate::json::Value;
use crate::lower::filter::{obj_ref, player_ref, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, Zone};

/// The parser kinds this lane lowers: a test of the chosen host that the pair reads ([`hosts`]); in
/// any other filter it still refuses. The pair itself is accepted through `m1_t15`'s exemption, so a
/// lone `ChooseObjects` refuses.
pub const KINDS: &[&str] = &["ObjectFilter::CouldBeEnchantedBy"];

/// No hooks: the pair is asked from `lanes::m1_t15::pair`.
pub const HOOKS: Hooks = Hooks::NONE;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// The pieces of the pair at `ins[at]`: the choice's arguments and what is
/// attached.
fn matched(ins: &[Value], at: usize) -> Option<(&Value, &Value)> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, "Attach", aa) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let host = field(aa, "host");
    let what = field(aa, "attachments");
    let objects = field(ca, "objects");
    let one = field(ca, "count").get("AsManyAsCan").map(|c| args(c).int());
    (field(ca, "constraints")
        .arr()
        .is_some_and(<[Value]>::is_empty)
        && one == Some(Some(1))
        && kind(objects) == Some("Zone")
        && field(args(objects), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some("Battlefield")
        && kind(what) == Some("One")
        && matches!(kind(args(what)), Some("Source" | "Target"))
        && kind(host) == Some("Result")
        && field(args(host), "result").int() == Some(res)
        && field(args(host), "index").int() == Some(0))
    .then_some((ca, what))
}

/// `objects` without the conjunct `CouldBeEnchantedBy(what)`: the choice of a host offers only what
/// the attached object can be attached to (CR 303.4j, 701.3a). `None` when it has no such conjunct.
fn hosts(objects: &Value, what: &Value) -> Option<Value> {
    let zone = args(objects);
    let filter = field(zone, "filter");
    let all = args(filter).arr().filter(|_| kind(filter) == Some("AllOf"))?;
    let said = |f: &Value| kind(f) == Some("CouldBeEnchantedBy") && args(f) == args(what);
    let rest: Vec<Value> = all.iter().filter(|f| !said(f)).cloned().collect();
    (rest.len() < all.len()).then(|| {
        with(objects, "args", with(zone, "filter", with(filter, "args", Value::Arr(rest))))
    })
}

/// The effect the pair at `ins[at]` lowers to, or `None` for any other
/// instruction (CR 608.2d, 701.3a).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (ca, what) = matched(ins, at)?;
    let lowered = || {
        let player = player_ref(field(ca, "player"))?;
        let objects = field(ca, "objects");
        let since = crate::fields::mark();
        let set = match hosts(objects, what) {
            Some(rest) => {
                let s = set(&rest)?;
                crate::fields::read_rewritten(since, objects, &rest);
                s
            }
            None => set(objects)?,
        };
        if !matches!(
            set,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        ) {
            return Err(shape("choose host set"));
        }
        let what: ObjRef = obj_ref(args(what))?;
        Ok(Effect::AttachToChosen { what, player, set })
    };
    Some((2, lowered()))
}
