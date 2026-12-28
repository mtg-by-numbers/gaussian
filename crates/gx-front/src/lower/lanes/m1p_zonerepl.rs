//! `gx-front::lower::lanes::m1p_zonerepl`: the M1P-8b lane's lowering (CR 614.1a,
//! 614.1c, 614.12, 113.6, 401.3). Three static `Replacement` abilities:
//!
//! - active `Battlefield`, event `ZoneChange` from nowhere in particular to
//!   `Graveyard` of an instant or sorcery card (`AllOf[AnyOf[Instant, Sorcery],
//!   OwnedBy(All), IsCard]` or `Not(Token)`), body one `ModifyEvent`
//!   `SetDestination Exile`: an instant or sorcery card going to a graveyard
//!   from anywhere being exiled instead is [`Repl::ToGraveyardInstead`];
//! - active `Everywhere`, event `ZoneChange` from nowhere in particular to
//!   `Graveyard` of `SameObject(Source)`, body `Reveal One(Source)` then
//!   `ModifyEvent` `SetDestination OwnersLibraryShuffled`: this going to a
//!   graveyard from anywhere, revealed and shuffled into its owner's library
//!   instead, is [`Repl::SelfToLibraryShuffled`];
//! - active `Battlefield`, event `Object` `Destroyed` of `SameObject(Source)`,
//!   body one `CreateRegenerationShields` of `One(Source)`: regenerating this
//!   instead of destroying it is [`Repl::RegenerateSelf`] (CR 701.19b, 614.8).
//!
//! - (sb-run16) active `Battlefield`, event `ZoneChange` to `Graveyard`, body
//!   one `ModifyEvent` `SetDestination Exile`: from nowhere in particular of
//!   any card or token is [`Repl::ToGraveyardInstead`] of `Any`; from the
//!   battlefield of the source, any permanent, or a creature an opponent
//!   controls is [`Repl::DiesInstead`] (CR 614.1a, 700.4), and so is
//!   `SetDestination OwnersHand`.
//!
//! Every other shape (another object filter, a `from`, a destination, a body
//! of another length, a field this reading does not carry) answers `None` and
//! keeps today's refusal by the ability's kinds.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, filter, kind};
use gx_ir::ability::{Ability, Repl};
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, ObjRef, Relation, Zone};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The arguments of a `Replacement` ability (through any presentation
/// wrapper), if `a` is one.
fn replacement(mut a: &Value) -> Option<&Value> {
    while kind(a) == Some("WithPresentation") {
        a = a.get("args")?.get("ability")?;
    }
    (kind(a) == Some("Replacement")).then(|| args(a))
}

/// The `EventChange` of one `Effect` `ModifyEvent` instruction.
fn change(i: &Value) -> Option<&Value> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = field(args(i), "operation");
    (kind(op) == Some("ModifyEvent")).then(|| field(args(op), "change"))
}

/// Whether `i` is an `Effect` `Reveal` of exactly the source and nothing else.
fn reveals_source(i: &Value) -> bool {
    if kind(i) != Some("Effect") {
        return false;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    let objects = field(a, "objects");
    kind(op) == Some("Reveal")
        && a.obj().is_some_and(|f| f.len() == 1)
        && kind(objects) == Some("One")
        && kind(args(objects)) == Some("Source")
}

/// One `Replacement` ability of the three shapes above.
fn lower(x: &Value) -> Option<Repl> {
    let ins = field(field(x, "body"), "instructions").arr()?;
    let event = field(x, "event");
    if x.obj()?.len() != 3 {
        return None;
    }
    if let Some(e) = event.get("Object") {
        return regenerate_self(x, e, ins);
    }
    if let Some(e) = event.get("Discard") {
        return discard_instead(x, e, ins);
    }
    let z = event.get("ZoneChange")?;
    zone_change(x, z, ins).or_else(|| and_then(x, z, ins))
}

/// "Exile it instead" and what is done with it (CR 614.6): the move alone is one of the shapes above.
fn and_then(x: &Value, z: &Value, ins: &[Value]) -> Option<Repl> {
    let (one, rest) = ins.split_first().filter(|(_, rest)| !rest.is_empty())?;
    let result = field(args(one), "result").int();
    let then = (rest.iter())
        .map(|i| crate::lower::replace_body::step_behind(i, result))
        .collect::<Option<Vec<_>>>()?;
    let moved = Box::new(zone_change(x, z, core::slice::from_ref(one))?);
    Some(Repl::MovedThen { moved, then })
}

/// "If this would be destroyed, regenerate it" (CR 701.19b, 614.8): the
/// source's own destruction, body one regeneration of the source alone.
fn regenerate_self(x: &Value, e: &Value, ins: &[Value]) -> Option<Repl> {
    let objects = field(e, "objects");
    let [one] = ins else { return None };
    if field(x, "active").str() != Some("Battlefield")
        || e.obj()?.len() != 2
        || field(e, "event").str() != Some("Destroyed")
        || kind(objects) != Some("SameObject")
        || kind(args(objects)) != Some("Source")
        || kind(one) != Some("Effect")
    {
        return None;
    }
    let op = field(args(one), "operation");
    let a = args(op);
    let target = field(a, "objects");
    (kind(op) == Some("CreateRegenerationShields")
        && a.obj().is_some_and(|f| f.len() == 1)
        && kind(target) == Some("One")
        && kind(args(target)) == Some("Source"))
    .then_some(Repl::RegenerateSelf)
}

/// The discard-instead replacement (CR 614.1a, 701.9a, 113.6), active in every
/// zone: the source goes onto its owner's battlefield in place of the
/// graveyard on its own discard by its owner, caused by a spell or ability of
/// their opponents (not the cleanup discard or a cost), body one
/// `SetDestination OwnersBattlefield`. Any other event field or body is `None`.
fn discard_instead(x: &Value, e: &Value, ins: &[Value]) -> Option<Repl> {
    let [one] = ins else { return None };
    let players = field(e, "players");
    let causes = field(e, "causes");
    let opponents = field(args(causes), "args");
    let ok = field(x, "active").str() == Some("Everywhere")
        && e.obj()?.len() == 4
        && kind(field(e, "card")) == Some("SameObject")
        && kind(args(field(e, "card"))) == Some("Source")
        && kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
        && kind(causes) == Some("ControlledBy")
        && kind(args(causes)) == Some("OpponentsOf")
        && kind(opponents) == Some("AbilityController")
        && matches!(field(e, "effect_only"), Value::Bool(false))
        && change(one)?.get("SetDestination")?.str() == Some("OwnersBattlefield");
    ok.then_some(Repl::SelfDiscardedInstead {
        by: Relation::Opponent,
        to: Destination::BattlefieldYours,
    })
}

/// The moves to a graveyard from anywhere (CR 614.1a, 113.6, 401.3), and
/// (sb-run16) from the battlefield ([`dies_instead`]).
fn zone_change(x: &Value, z: &Value, ins: &[Value]) -> Option<Repl> {
    if field(z, "to").str() != Some("Graveyard") || z.obj()?.len() != 3 {
        return None;
    }
    let objects = filter::filter(field(z, "objects")).ok()?;
    if !field(z, "from").is_null() {
        return dies_instead(x, field(z, "from"), objects, ins);
    }
    let any_card_or_token = Filter::AllOf(vec![
        Filter::AnyOf(vec![Filter::Card, Filter::Token]),
        Filter::Any,
    ]);
    match (field(x, "active").str()?, ins) {
        // sb-run16: a card or token going to a graveyard from anywhere is
        // exiled instead (CR 614.1a). Schema 240 spells this
        // `AllOf[AnyOf[IsCard, Token], OwnedBy(All)]`.
        ("Battlefield", [one]) if objects == Filter::Any || objects == any_card_or_token => {
            (change(one)?.get("SetDestination")?.str() == Some("Exile")).then_some(
                Repl::ToGraveyardInstead {
                    objects: Filter::Any,
                    to: Destination::Exile,
                },
            )
        }
        ("Battlefield", [one]) => {
            let spell_cards = Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Instant),
                    Filter::Type(CardType::Sorcery),
                ]),
                Filter::Any,
                Filter::Not(Box::new(Filter::Token)),
            ]);
            let spell_cards_s240 = Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Instant),
                    Filter::Type(CardType::Sorcery),
                ]),
                Filter::Any,
                Filter::Card,
            ]);
            let opp_off_bf_creature = Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                Filter::Owner(Relation::Opponent),
            ]);
            let opp_off_bf_creature_s240 = Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                Filter::Owner(Relation::Opponent),
                Filter::Card,
            ]);
            let norm = if objects == spell_cards || objects == spell_cards_s240 {
                spell_cards
            } else if objects == opp_off_bf_creature || objects == opp_off_bf_creature_s240 {
                opp_off_bf_creature
            } else {
                simplify_filter(objects)
            };
            (change(one)?.get("SetDestination")?.str() == Some("Exile")).then_some(
                Repl::ToGraveyardInstead {
                    objects: norm,
                    to: Destination::Exile,
                },
            )
        }
        // CR 614.1a, 113.6: the source itself, wherever it is.
        ("Everywhere", [one]) => (objects == Filter::SameObject(ObjRef::Source)
            && change(one)?.get("SetDestination")?.str() == Some("Exile"))
        .then_some(Repl::ToGraveyardInstead {
            objects,
            to: Destination::Exile,
        }),
        ("Everywhere", [reveal, shuffle]) => (objects == Filter::SameObject(ObjRef::Source)
            && reveals_source(reveal)
            && change(shuffle)?.get("SetDestination")?.str() == Some("OwnersLibraryShuffled"))
        .then_some(Repl::SelfToLibraryShuffled { reveal: true }),
        _ => None,
    }
}

/// Drops trivial `Filter::Any` conjuncts and duplicate `AnyOf` arms so general
/// graveyard-replacement filters stay within the compiled clause budget.
fn simplify_filter(f: Filter) -> Filter {
    match f {
        Filter::AllOf(ps) => {
            let mut out = Vec::new();
            for p in ps {
                let p = simplify_filter(p);
                if p != Filter::Any && !out.contains(&p) {
                    out.push(p);
                }
            }
            match out.len() {
                0 => Filter::Any,
                1 => out.pop().unwrap(),
                _ => Filter::AllOf(out),
            }
        }
        Filter::AnyOf(ps) => {
            let mut out = Vec::new();
            for p in ps {
                let p = simplify_filter(p);
                if !out.contains(&p) {
                    out.push(p);
                }
            }
            match out.len() {
                1 => out.pop().unwrap(),
                _ => Filter::AnyOf(out),
            }
        }
        other => other,
    }
}

/// A permanent passing any lowered filter that would die is exiled, or returned to its
/// owner's hand, instead (CR 614.1a, 700.4): a battlefield replacement of a move from the
/// battlefield to a graveyard whose body is one `SetDestination`. Any other `from` or
/// body is `None`; `gx-compile` decides which filters it can name.
fn dies_instead(x: &Value, from: &Value, objects: Filter, ins: &[Value]) -> Option<Repl> {
    let [one] = ins else { return None };
    let to = match change(one)?.get("SetDestination")?.str()? {
        "Exile" => Destination::Exile,
        "OwnersHand" => Destination::Hand,
        // Two that die at one time go into the library in the order their owner chooses (CR 401.4),
        // which no replacement asks for.
        _ => return None,
    };
    (field(x, "active").str() == Some("Battlefield") && from.str() == Some("Battlefield"))
        .then_some(Repl::DiesInstead { objects, to })
}

/// One ability, before `WithPresentation` is unwrapped: the three shapes,
/// else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    lower(replacement(a)?).map(|r| Ok(Ability::Replacement(r)))
}
