//! `gx-front::lower::sacrifice`: the sacrifice lowering family: players
//! sacrificing battlefield permanents they control (CR 701.21a, 101.4).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Sacrifice { players, objects: battlefield Zone, choose: null }` | `Effect::Sacrifice { players, set, one: false }` |
//! | `Sacrifice { players, objects: battlefield Zone, choose: AsManyAsCan(1) }` | `Effect::Sacrifice { players, set, one: true }` |
//! | `Sacrifice { players, objects: battlefield Zone, choose: AsManyAsCan(Constant n) }`, `2 <= n <= 127` | `Effect::SacrificeN { players, set, count: n }` |
//! | `Sacrifice { players: One/All/Opponents(You), objects: battlefield Zone, choose: AsManyAsCan(expr) }` | `Effect::If { cond: All([]), then: [Pick { n: Some(expr), keep: KEPT+63, .. }, Sacrifice { One(by), Moved(KEPT+63), one: false }], otherwise: [] }` (wrapped in `ForEachPlayer` for `All`/`Opponents(You)`, CR 701.21a, 101.4, 608.2d, 609.3) |
//! | `Sacrifice { players: One(AbilityController), objects: battlefield Zone, choose: AnyNumber }` | `Effect::SacrificeAny { players, set }` (CR 701.21a, 608.2d) |
//! | `Sacrifice { players: One(AbilityController), objects: One(Source), choose: null }` | `Effect::Sacrifice { players, set: One(Source), one: false }` ("sacrifice this", CR 701.21a) |
//! | `Sacrifice { players: All, objects: a kept set, choose: null }` | `Effect::Sacrifice { All, Moved(k), one: false }` (each by its controller, CR 701.21a, 608.2c) |
//!
//! Refused by name: any other object set that is not a shared battlefield
//! zone set (`shape:sacrifice set`), any `choose` count other than `null` or
//! `AsManyAsCan` (constant in `1..=127` or a lowered dynamic expression for
//! `One`, `All`, or `Opponents(You)`; `shape:sacrifice count`), an "any
//! number" of anyone but the ability's controller (`shape:sacrifice any players`), and
//! any `players` or filter the shared lowering refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KEPT, Pick};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value as Num;

/// Kept-set id for a dynamically counted sacrifice's picks (above `pick_set`'s `0..64`).
const SAC_PICK_ID: u8 = KEPT + 63;

/// Binding id for a synthetic `All`/`Opponents` counted-sacrifice loop.
const SAC_BINDING: u8 = 7;

/// Whether `n` is a count `Effect::SacrificeN` carries: the compile packs it
/// in the high byte of `CHOOSE_OBJ`'s seat operand, as an `i16` immediate.
fn count_ok(n: Option<i64>) -> bool {
    n.is_some_and(|n| (1..=127).contains(&n))
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effect an operation of kind `op_kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(op_kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (op_kind == "Sacrifice").then(|| sacrifice(a))
}

/// A dynamically counted sacrifice by one player `who` (CR 701.21a, 608.2d,
/// 609.3), wrapped in a single `Effect::If` with an empty conjunction so the
/// instruction keeps one effect index for `this_way` and `ForEachPlayer`.
fn single_counted(who: PlayerRef, from: ObjSet, count: Num) -> Effect {
    Effect::If {
        cond: Cond::All(vec![]),
        then: vec![
            Effect::Pick(Box::new(Pick {
                by: who,
                from,
                n: Some(count),
                up_to: false,
                also: Vec::new(),
                share: gx_ir::effect::Share::Apart,
                whole: None,
                at_random: false,
                rule: None,
                keep: SAC_PICK_ID,
                rest: None,
                each: None,
                pile: false,
                votes: false,
            })),
            Effect::Sacrifice {
                players: PlayerSet::One(who),
                set: ObjSet::Moved(SAC_PICK_ID),
                one: false,
            },
        ],
        otherwise: vec![],
    }
}

/// A dynamically counted sacrifice by `players` (CR 701.21a, 101.4, 609.3).
fn counted_sacrifice(players: PlayerSet, objects: ObjSet, count: Num) -> Result<Effect, Refusal> {
    match players {
        PlayerSet::One(who) => Ok(single_counted(who, objects, count)),
        PlayerSet::All | PlayerSet::Opponents(PlayerRef::You) => {
            let seats = if players == PlayerSet::All {
                Seats::All
            } else {
                Seats::Opponents
            };
            let body = vec![single_counted(
                PlayerRef::Bound(SAC_BINDING),
                objects,
                count,
            )];
            Ok(Effect::ForEachPlayer(Box::new(ForEach {
                binding: SAC_BINDING,
                seats,
                body,
            })))
        }
        _ => Err(shape("sacrifice count")),
    }
}

fn is_single_sac(players: PlayerSet, objects: &ObjSet) -> bool {
    // CR 701.21a: "sacrifice this", "its controller sacrifices it", or
    // "enchanted permanent's controller sacrifices it".
    let single_self = *objects == ObjSet::One(ObjRef::Source)
        && matches!(
            players,
            PlayerSet::One(PlayerRef::You | PlayerRef::ControllerOf(ObjRef::Source))
        );
    let single_host = matches!(
        (objects, players),
        (
            ObjSet::One(ObjRef::AttachedToSourceLki),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSourceLki)),
        ) | (
            ObjSet::One(ObjRef::AttachedToSource),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource)),
        ) | (
            // CR 113.10, 201.5a: the object that gave the ability.
            ObjSet::One(ObjRef::GrantingObject),
            PlayerSet::One(PlayerRef::You | PlayerRef::ControllerOf(ObjRef::GrantingObject)),
        )
    );
    // CR 603.7c: what a delayed trigger holds, by you or by its own controller.
    let held = *objects == ObjSet::Held
        && matches!(
            players,
            PlayerSet::One(PlayerRef::You | PlayerRef::ControllerOf(ObjRef::EventSubject))
        );
    // CR 701.21a: "then sacrifice it" naming a target the ability's controller or the event's
    // player controls, or "its controller sacrifices it".
    let single_target = match (objects, players) {
        (ObjSet::One(o @ ObjRef::Target(_)), PlayerSet::One(p)) => {
            matches!(p, PlayerRef::You | PlayerRef::EventSubject)
                || p == PlayerRef::ControllerOf(*o)
        }
        _ => false,
    };
    // CR 701.21a, 603.10c: "sacrifice that permanent", what the source came off, by you.
    let came_off = *objects == ObjSet::One(ObjRef::AttachedToSource)
        && players == PlayerSet::One(PlayerRef::You);
    single_self || single_host || held || single_target || came_off
}

/// Whether every object of the set is sacrificed, with nothing to choose (CR 701.21a): one object,
/// the one that the event is about ("that player sacrifices that creature"), or what everybody
/// picked, or left, each by the player who controls it (CR 608.2c).
fn is_whole_sac(a: &Value, players: PlayerSet, objects: &ObjSet) -> bool {
    let subject = *objects == ObjSet::EventGroup
        && kind(field(a, "objects")) == Some("One")
        && matches!(
            players,
            PlayerSet::One(PlayerRef::EventSubject | PlayerRef::ActivePlayer)
        );
    let kept = matches!(objects, ObjSet::Moved(KEPT..)) && players == PlayerSet::All;
    subject || kept || is_single_sac(players, objects)
}

/// Turns a union of single-target references into a battlefield `AnyOf` filter set.
fn target_union(objects: ObjSet) -> ObjSet {
    let ObjSet::Union(ref v) = objects else {
        return objects;
    };
    if v.is_empty()
        || !v
            .iter()
            .all(|s| matches!(s, ObjSet::One(ObjRef::Target(_))))
    {
        return objects;
    }
    let fs = v
        .iter()
        .filter_map(|s| match s {
            ObjSet::One(o) => Some(gx_ir::filter::Filter::SameObject(*o)),
            _ => None,
        })
        .collect();
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: gx_ir::filter::Filter::AnyOf(fs),
    }
}

/// A `Sacrifice` operation (CR 701.21a, 101.4): players sacrifice permanents
/// of a battlefield set they control.
fn sacrifice(a: &Value) -> Result<Effect, Refusal> {
    let players = player_set(field(a, "players"))?;
    // CR 701.21a: a player sacrifices only what they control.
    let read = || set(field(a, "objects"));
    let mut objects = match players {
        PlayerSet::One(PlayerRef::You) => super::evsubj::active_players(true, read),
        PlayerSet::One(PlayerRef::EventSubject) => super::evsubj::active_players(false, read),
        _ => read(),
    }?;
    // CR 603.2: on a self-only becomes-a-target trigger, `One(EventSubject)`
    // is the source itself (`filter::set` maps it to `EventGroup`).
    if objects == ObjSet::EventGroup && super::evsubj::subject_is_source() {
        objects = ObjSet::One(ObjRef::Source);
    }
    if field(a, "choose").is_null() && is_whole_sac(a, players, &objects) {
        return Ok(Effect::Sacrifice {
            players,
            set: objects,
            one: false,
        });
    }
    objects = target_union(objects);
    if !held_battlefield(&objects) {
        return Err(shape("sacrifice set"));
    }
    // CR 701.21a, 608.2d: "any number of" the permanents, chosen on resolution.
    if a.get("choose").and_then(Value::str) == Some("AnyNumber") {
        if players != PlayerSet::One(PlayerRef::You) {
            return Err(shape("sacrifice any players"));
        }
        return Ok(Effect::SacrificeAny {
            players,
            set: objects,
        });
    }
    let n = match a.get("choose") {
        None | Some(Value::Null) => 0,
        Some(c) => match c.obj() {
            Some([(k, e)]) if k == "AsManyAsCan" && kind(e) == Some("Constant") => {
                let n = args(e).int();
                if count_ok(n) {
                    n.unwrap_or(0)
                } else {
                    return Err(shape("sacrifice count"));
                }
            }
            Some([(k, e)]) if k == "AsManyAsCan" => {
                let count = number(e)?;
                return counted_sacrifice(players, objects, count);
            }
            _ => return Err(shape("sacrifice count")),
        },
    };
    if n >= 2 {
        return Ok(Effect::SacrificeN {
            players,
            set: objects,
            count: n as u8,
        });
    }
    let one = n == 1;
    // CR 701.21a: with nothing to choose, "each player sacrifices all" is of what that player
    // controls, which the set must say; a choice is offered among the player's own already.
    objects = bound_controlled_if(objects, players, n == 0);
    Ok(Effect::Sacrifice {
        players,
        set: objects,
        one,
    })
}

/// CR 608.2c: the battlefield set a sacrifice names, or the one a set is taken from.
fn held_battlefield(set: &ObjSet) -> bool {
    let battlefield = |s: &ObjSet| {
        matches!(
            s,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        )
    };
    match set {
        ObjSet::Without(all, _) => battlefield(all),
        other => battlefield(other),
    }
}

/// [`bound_controlled`] for the loop's player's sacrifice of the whole set, else `set`.
fn bound_controlled_if(set: ObjSet, players: PlayerSet, whole: bool) -> ObjSet {
    // Wrong lowering (scenario mutant, CR 701.21a): whoever controls them.
    if let PlayerSet::One(PlayerRef::Bound(_)) = players
        && whole
        && !crate::toggle::on("each-player-sacrifices-others-too")
    {
        return bound_controlled(set, players);
    }
    set
}

/// CR 701.21a: only what the loop's player controls can be sacrificed.
fn bound_controlled(set: ObjSet, players: PlayerSet) -> ObjSet {
    let rel = super::filter::relation_of(players).unwrap();
    fn controlled(set: ObjSet, rel: gx_ir::filter::Relation) -> ObjSet {
        match set {
            ObjSet::Zone {
                zone,
                players,
                filter,
            } => ObjSet::Zone {
                zone,
                players,
                filter: gx_ir::filter::Filter::AllOf(vec![
                    gx_ir::filter::Filter::Controller(rel),
                    filter,
                ]),
            },
            ObjSet::Without(all, those) => ObjSet::Without(Box::new(controlled(*all, rel)), those),
            other => other,
        }
    }
    controlled(set, rel)
}
