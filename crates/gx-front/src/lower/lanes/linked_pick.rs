//! `gx-front::lower::lanes::linked_pick`: one pick among the cards exiled with
//! the source (CR 607.2a, 406.6, 608.2d), then their move.
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you, objects: Zone { Card, Shared(Exile), filter: L or AllOf[L, f..] }, count: AsManyAsCan\|Exactly n }` then `Move { Selected(r) -> OwnersHand \| Battlefield (you control, plain) }`, `L` being `ExiledWith(Source)` or `InSet` of that set | `Effect::ChooseCards { player: You, set: Zone { Exile, filter: ExiledWith { link: 0 } or AllOf[f.., ExiledWith { link: 0 }] }, n, to: Some(Hand) \| None }` |
//!
//! The set is the source's linked-exile rows (`core_link`'s set, link 0): a
//! card another source exiled is not offered. The pick is one pick list over
//! the set, never a yes or no first; a "you may" around it is the pick with a
//! done (`gx-compile` `flow::up_to_one`). Any other chooser, set, count or
//! destination keeps today's refusal. `m1_t15::pair` asks [`pair`] first.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_t15::{effect_op, plain_arrival};
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::{ChooseCards, Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Zone};

/// The parser kinds this lane lowers: none, the pair is matched in [`pair`].
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; `m1_t15::pair` asks [`pair`].
pub const HOOKS: Hooks = Hooks::NONE;

/// Whether `v` is the shared exile's cards: `Zone { Card, Shared(Exile) }`.
fn exile_cards(v: &Value) -> Option<&Value> {
    let a = args(v);
    (kind(v) == Some("Zone")
        && a.get("kind").and_then(Value::str) == Some("Card")
        && a.get("scope").and_then(|s| s.get("Shared")).and_then(Value::str) == Some("Exile"))
    .then(|| a.get("filter"))
    .flatten()
}

/// Whether filter `f` is the link to the source: `ExiledWith(Source)`, or
/// `InSet` of the cards in exile that pass it (CR 607.2a).
fn link(f: &Value) -> bool {
    match kind(f) {
        Some("ExiledWith") => kind(args(f)) == Some("Source"),
        Some("InSet") => exile_cards(args(f)).is_some_and(|g| kind(g) == Some("ExiledWith") && link(g)),
        _ => false,
    }
}

/// The lowered set of `objects`: the linked set, narrowed by the other
/// members of an `AllOf` beside the one link (CR 607.2a, 608.2d).
pub(super) fn linked_set(objects: &Value) -> Option<Result<ObjSet, Refusal>> {
    let f = exile_cards(objects)?;
    let linked = Filter::ExiledWith { link: 0 };
    let filter = if link(f) {
        Ok(linked)
    } else {
        let xs = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten()?;
        if xs.iter().filter(|x| link(x)).count() != 1 {
            return None;
        }
        let rest: Result<Vec<Filter>, Refusal> =
            xs.iter().filter(|x| !link(x)).map(crate::lower::filter::filter).collect();
        rest.map(|mut v| {
            v.push(linked);
            Filter::AllOf(v)
        })
    };
    Some(filter.map(|filter| ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter,
    }))
}

/// The pick count: as many as it can or exactly `n`, a constant from 1.
fn count(c: &Value) -> Option<u8> {
    let [(k, n)] = c.obj()? else {
        return None;
    };
    if !(k == "AsManyAsCan" || k == "Exactly") || kind(n) != Some("Constant") {
        return None;
    }
    u8::try_from(args(n).int()?).ok().filter(|n| *n > 0)
}

/// The effect the pair at `ins[at]` lowers to and the two instructions it
/// uses, or `None` for any other shape.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let empty = |v: Option<&Value>| v.is_none_or(|x| x.arr().is_some_and(<[Value]>::is_empty));
    if kind(ca.get("player")?) != Some("AbilityController") || !empty(ca.get("constraints")) {
        return None;
    }
    let n = count(ca.get("count")?)?;
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = ma.get("objects")?;
    if kind(sel) != Some("Selected") || args(sel).int() != Some(res) || !empty(ma.get("qualifiers")) {
        return None;
    }
    let dest = ma.get("destination")?;
    // CR 400.6: to its owner's hand, or onto the battlefield under the
    // controller's control (CR 110.2a); any other arrival keeps its refusal.
    let to = match dest.get("OwnersHand") {
        Some(h) if empty(h.get("counters")) && empty(h.get("states")) => Some(Destination::Hand),
        Some(_) => return None,
        None if plain_arrival(dest) == Some(false) => None,
        None => return None,
    };
    let set = linked_set(ca.get("objects")?)?;
    Some((
        2,
        set.map(|set| {
            Effect::ChooseCards(Box::new(ChooseCards {
                player: PlayerRef::You,
                set,
                n,
                upto: false,
                to,
                tapped: false,
            }))
        }),
    ))
}
