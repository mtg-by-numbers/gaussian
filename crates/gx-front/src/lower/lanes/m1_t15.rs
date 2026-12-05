//! `gx-front::lower::lanes::m1_t15`: choosing objects during resolution (CR
//! 608.2d, 700.2): the sole-kind seat's `Operation::ChooseObjects` shapes.
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you, objects: battlefield Permanent set (you control), count: AsManyAsCan 1 }` then `Move { Selected(r) -> OwnersHand }` | `Effect::ChooseMove { player: You, set, to: Hand }` |
//! | `ChooseObjects { player: you, objects: your-hand Card set, count: AsManyAsCan 1 }` then `Move { Selected(r) -> Battlefield[tapped] (you control) }` | `Effect::PutFromHand { filter, upto: 1, tapped }` |
//!
//! Two more shapes ride the same hooks, each accepted by [`exempt`] only where
//! every use of its kind in the ability is the shape:
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Sacrifice { players: One(AbilityController), objects: battlefield Zone, choose: AnyNumber }` (`Count::AnyNumber`; lowered by `lower::sacrifice`) | `Effect::SacrificeAny` (CR 701.21a, 608.2d) |
//! | `SetTapped { objects: One(AttachedToCurrentOrLastKnown(Source)), tapped: true }` | `Effect::Tap(One(AttachedToSourceLki))` (CR 608.2h, 303.4) |
//!
//! The pair is matched in [`pair`] (asked from `ability::instructions`, before
//! the single-instruction arms) and [`exempt`] lets `lower::judge` accept the
//! kind inside an ability whose every `ChooseObjects` is such a pair. Any other
//! `ChooseObjects` keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, the
/// pair is accepted through [`exempt`] so a lone `ChooseObjects` still refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is absent, `null`, or the empty array.
fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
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

/// The pieces of a `ChooseObjects` + `Move` pair this lane takes, before the
/// object set is lowered.
struct Pair<'a> {
    objects: &'a Value,
    /// Where the move sends the pick: to its owner's hand, or onto the
    /// battlefield (tapped or not).
    to: To,
}

/// What the pair's `Move` names.
enum To {
    /// `OwnersHand`.
    Hand,
    /// `Battlefield`, entering tapped when `true`.
    Battlefield { tapped: bool },
}

/// Whether `objects` is a `Zone` set with the `Shared` scope `zone`.
fn shared_zone(objects: &Value, zone: &str) -> bool {
    kind(objects) == Some("Zone")
        && field(args(objects), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some(zone)
}

/// Whether `objects` is a `Zone` set over some players' `Hand`.
fn players_hand(objects: &Value) -> bool {
    kind(objects) == Some("Zone")
        && field(field(args(objects), "scope"), "Players")
            .get("zone")
            .and_then(Value::str)
            == Some("Hand")
}

/// A `Move` destination that is a plain arrival under the ability
/// controller's control: `(tapped)`, or `None` for any other shape.
fn plain_arrival(dest: &Value) -> Option<bool> {
    let b = dest.get("Battlefield")?;
    // CR 110.2a: under whose control it enters; only "the ability's
    // controller" is a put from that player's own hand.
    let ctl = field(b, "controller");
    if kind(field(ctl, "Player")) != Some("AbilityController") {
        return None;
    }
    let arrival = field(b, "arrival");
    // A per-arrival controller overrides the destination's.
    if !matches!(arrival.get("controller"), None | Some(Value::Null))
        || !empty(arrival.get("counters"))
        || !empty(arrival.get("states"))
    {
        return None;
    }
    match arrival.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => Some(false),
        Some(Value::Bool(true)) => Some(true),
        Some(_) => None,
    }
}

/// Matches the pair at `ins[at]` and `ins[at + 1]`: a choice of exactly the
/// one object the ability's controller picks from a set, then a move of that
/// choice to its owner's hand or onto the battlefield.
fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    if kind(field(ca, "player")) != Some("AbilityController")
        || !field(ca, "constraints")
            .arr()
            .is_some_and(<[Value]>::is_empty)
    {
        return None;
    }
    // "A": as many as it can, up to one.
    let count = field(ca, "count").get("AsManyAsCan")?;
    if kind(count) != Some("Constant") || args(count).int() != Some(1) {
        return None;
    }
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = field(ma, "objects");
    if kind(sel) != Some("Selected")
        || args(sel).int() != Some(res)
        || !field(ma, "qualifiers")
            .arr()
            .is_some_and(<[Value]>::is_empty)
    {
        return None;
    }
    let dest = field(ma, "destination");
    let objects = field(ca, "objects");
    // The set each destination is a pair with: a permanent the ability's
    // controller controls, or a card of their own hand. Any other set keeps
    // today's refusal by the instruction's kind.
    let to = match dest.get("OwnersHand") {
        Some(h) => {
            if !empty(h.get("counters"))
                || !empty(h.get("states"))
                || !shared_zone(objects, "Battlefield")
            {
                return None;
            }
            To::Hand
        }
        None => {
            let tapped = plain_arrival(dest)?;
            if !players_hand(objects) {
                return None;
            }
            To::Battlefield { tapped }
        }
    };
    Some(Pair { objects, to })
}

/// Whether `f` holds only of permanents the ability's controller controls:
/// it is, or conjoins, `Controller(You)`.
fn you_control(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(you_control),
        _ => false,
    }
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses,
/// or `None` for any other instruction (CR 608.2d).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let p = matched(ins, at)?;
    let lowered = set(p.objects).and_then(|s| match (&s, p.to) {
        (
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            To::Hand,
        ) if you_control(filter) => Ok(Effect::ChooseMove {
            player: PlayerRef::You,
            set: s.clone(),
            to: Destination::Hand,
        }),
        // CR 608.2d: the chooser picks one card of their own hand; CR 614.1d:
        // it enters tapped when the move says so.
        (
            ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter,
            },
            To::Battlefield { tapped },
        ) => Ok(Effect::PutFromHand {
            filter: filter.clone(),
            upto: 1,
            tapped,
        }),
        _ => Err(shape("choose objects set")),
    });
    Some((2, lowered))
}

/// Whether `a` (a `SetTapped`'s arguments) taps the one object the source is
/// attached to or was last attached to.
fn taps_last_known_host(a: &Value) -> bool {
    let o = field(a, "objects");
    let r = args(o);
    kind(o) == Some("One")
        && kind(r) == Some("AttachedToCurrentOrLastKnown")
        && kind(args(r)) == Some("Source")
        && matches!(a.get("tapped"), Some(Value::Bool(true)))
}

/// A `SetTapped` of the source's current-or-last-known host (CR 608.2h,
/// 303.4); any other operation keeps today's lowering.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "SetTapped" && taps_last_known_host(a))
        .then_some(Ok(Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki))))
}

/// Whether `a` is a `Sacrifice` of any number of the controller's permanents
/// of a battlefield set (the arguments of the operation).
fn sacrifices_any(a: &Value) -> bool {
    kind(field(a, "players")) == Some("One")
        && kind(args(field(a, "players"))) == Some("AbilityController")
        && kind(field(a, "objects")) == Some("Zone")
        && field(args(field(a, "objects")), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some("Battlefield")
}

/// Whether every `"AnyNumber"` count in `v` sits in a `Sacrifice` that
/// `lower::sacrifice` lowers to `Effect::SacrificeAny`.
fn any_number_only_in_sacrifice(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(any_number_only_in_sacrifice);
    }
    if kind(v) == Some("Sacrifice") && sacrifices_any(args(v)) {
        return args(v).obj().is_some_and(|kv| {
            kv.iter()
                .all(|(k, x)| k == "choose" || any_number_only_in_sacrifice(x))
        });
    }
    match v {
        Value::Str(s) => s != "AnyNumber",
        _ => v
            .obj()
            .is_none_or(|kv| kv.iter().all(|(_, x)| any_number_only_in_sacrifice(x))),
    }
}

/// Whether every `AttachedToCurrentOrLastKnown` reference in `v` sits in a
/// `SetTapped` that [`effect`] lowers.
fn host_only_in_tap(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(host_only_in_tap);
    }
    match kind(v) {
        Some("SetTapped") if taps_last_known_host(args(v)) => true,
        Some("AttachedToCurrentOrLastKnown") => false,
        _ => v
            .obj()
            .is_none_or(|kv| kv.iter().all(|(_, x)| host_only_in_tap(x))),
    }
}

/// Whether the kind `k` is lowered here inside ability `a`: every
/// `ChooseObjects` instruction is a pair [`pair`] takes, every `AnyNumber`
/// count a controller's sacrifice, every last-known host the tap [`effect`] takes.
fn exempt(a: &Value, k: &str) -> bool {
    match k {
        "Operation::ChooseObjects" => all_paired(a),
        // CR 701.21a, 608.2d: a count of "any number" lowers only as the
        // controller's sacrifice of battlefield permanents.
        "Count::AnyNumber" => any_number_only_in_sacrifice(a),
        // CR 608.2h, 303.4: the reference lowers only as the one tap of it.
        "ObjectRef::AttachedToCurrentOrLastKnown" => host_only_in_tap(a),
        _ => false,
    }
}

fn all_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _))) {
                if matched(xs, i).is_none() {
                    return false;
                }
                i += 1;
            }
            if !all_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    match v.obj() {
        Some(kv) => kv.iter().all(|(_, x)| all_paired(x)),
        None => true,
    }
}
