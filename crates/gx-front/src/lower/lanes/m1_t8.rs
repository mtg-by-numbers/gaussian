//! `gx-front::lower::lanes::m1_t8`: the M1T-8 lane's lowering (CR 615.1,
//! 615.3, 508.1b).
//!
//! Two shapes of the release's spell "create a token for each creature
//! attacking you, then prevent all combat damage this turn by non-Spider
//! creatures":
//!
//! - `ObjectFilter::AttackingDefender { Players: One(You) }` is "attacking
//!   you" (CR 508.1b): the creature is attacking the ability's controller,
//!   not merely attacking, and not a planeswalker that seat controls. The key
//!   `PlayersAndPlaneswalkers` adds those planeswalkers (CR 506.4c). Any
//!   other defender set keeps today's refusal, by shape.
//! - `Operation::CreateReplacement` whose event is a damage event to
//!   `recipients` `Any` — either `source_kind` `Permanent` with any lowered
//!   `sources` filter, or `source_kind` `Any` with `sources` `Any` or `Color`
//!   ("prevent all [combat] damage that [sources of the chosen color] would
//!   deal this turn") — whose body is one
//!   `ModifyEvent` `PreventDamage`, and whose `duration`/`limit` are
//!   `EndOfTurn`/`UntilExpired` is a *created* shield (CR 615.1, 615.3): it
//!   prevents the damage its `sources` filter passes, for the rest of the
//!   turn, and applies to damage dealt after it resolves. It lowers to
//!   [`Effect::CreateShield`](gx_ir::effect::Effect::CreateShield), whose
//!   `combat_only` is the event's `Combat` kind. Every other shape of the
//!   operation keeps today's refusal, by its own kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::{Refusal, args, filter, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::CreatedShield;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateReplacement",
    "ReplacementLimit::UntilExpired",
    "Operation::ModifyEvent",
    "EventChange::PreventDamage",
    "ObjectFilter::AttackingDefender",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    filter: Some(defender),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// One `Operation` by its kind: a `CreateReplacement` of the shield shape,
/// else `None` for today's refusal by the operation's own kind.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateReplacement" {
        return None;
    }
    created(a).map(|r| r.map(|x| Effect::CreateShield(Box::new(x))))
}

/// "Prevent all [combat] damage that would be dealt this turn by sources
/// passing `sources`" (CR 615.1, 615.3), or `None` for any other
/// `CreateReplacement`.
pub(crate) fn created(a: &Value) -> Option<Result<CreatedShield, Refusal>> {
    created_by(a, field(field(a, "event").get("Damage")?, "sources"))
}

/// [`created`] with `sources` as the event's source filter.
fn created_by(a: &Value, sources: &Value) -> Option<Result<CreatedShield, Refusal>> {
    if field(a, "duration").str() != Some("EndOfTurn")
        || field(a, "limit").str() != Some("UntilExpired")
    {
        return None;
    }
    // The event is exactly one `Damage` (a shield covers that one event
    // kind), and the body is exactly one prevention of the whole event.
    let damage = field(a, "event").get("Damage")?;
    let source_ok = match field(damage, "source_kind").str() {
        Some("Permanent") => true,
        // CR 615.1, 615.3, 510.2, 105.2: "prevent all [combat] damage that
        // would be dealt this turn" arrives with `source_kind: Any` and
        // `sources: Any`, or `sources: Color` after `sb_colour` splits a
        // colour choice.
        Some("Any") => matches!(kind(sources), Some("Any" | "Color")),
        // "Damage target instant or sorcery spell would deal": the compile reads
        // the target's own filter (CR 400.7b).
        Some("Spell") => target_object(sources),
        _ => false,
    };
    if field(damage, "grouping").str() != Some("SourceRecipient")
        || field(damage, "subject").str() != Some("Recipient")
        || field(damage, "recipients").str() != Some("Any")
        || !source_ok
    {
        return None;
    }
    let combat_only = match field(damage, "kind").str() {
        // CR 510.2: combat damage only. Wrong lowering (scenario mutant
        // `CreatedShieldDropsCombatOnly`): drops the combat qualifier so
        // noncombat damage is prevented too.
        Some("Combat") => !crate::toggle::on("created-shield-drops-combat-only"),
        // Every damage, combat included.
        Some("Any") => false,
        _ => return None,
    };
    let gain_prevented = prevent_damage(a)?;
    let spell = field(damage, "source_kind").str() == Some("Spell");
    // Wrong lowering (scenario mutant `ShieldFromEverySource`): the damage of
    // every source is prevented, not that of the named ones (CR 615.1).
    if crate::toggle::on("shield-from-every-source") {
        return Some(Ok(CreatedShield {
            sources: Filter::Any,
            combat_only,
            gain_prevented,
        }));
    }
    Some(filter::filter(sources).map(|sources| CreatedShield {
        sources: if spell {
            Filter::AllOf(vec![sources, Filter::Zone(Zone::Stack)])
        } else {
            sources
        },
        combat_only,
        gain_prevented,
    }))
}

/// Whether filter `f` names one target and nothing else.
fn target_object(f: &Value) -> bool {
    kind(f) == Some("SameObject") && kind(args(f)) == Some("Target")
}

/// "Prevent all damage that sources of one colour and sources of another would
/// deal this turn" (CR 105.2, 615.1): one [`Effect::CreateShield`] for each
/// colour. A source of both colours meets two shields, and the first one
/// prevents all of its damage. `None` for any other operation.
pub(crate) fn either_colour(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let sources = field(field(a, "event").get("Damage")?, "sources");
    if kind(sources) != Some("AnyOf") || prevent_damage(a) != Some(false) {
        return None;
    }
    let of = |c: &Value| {
        (kind(c) == Some("Color"))
            .then(|| created_by(a, c))
            .flatten()
    };
    let arms: Option<Vec<_>> = args(sources).arr()?.iter().map(of).collect();
    Some(
        arms?
            .into_iter()
            .map(|r| r.map(|x| Effect::CreateShield(Box::new(x))))
            .collect(),
    )
}

/// The operation of one body instruction, when it is an `Effect`.
fn operation(i: &Value) -> Option<&Value> {
    (kind(i) == Some("Effect")).then(|| field(args(i), "operation"))
}

/// Whether the replacement's body is one `ModifyEvent` `PreventDamage`
/// (CR 615.1: the whole event is prevented), alone (`Some(false)`) or
/// followed by its rider "you gain life equal to the damage prevented this
/// way" (`Some(true)`, CR 615.5); any other body is `None`.
fn prevent_damage(a: &Value) -> Option<bool> {
    let ins = field(a, "body").get("instructions").and_then(Value::arr)?;
    let (first, rider) = match ins {
        [one] => (one, None),
        [one, rider] => (one, Some(rider)),
        _ => return None,
    };
    let op = operation(first)?;
    if kind(op) != Some("ModifyEvent")
        || !crate::lower::replace::prevents_all(field(args(op), "change"))
    {
        return None;
    }
    let Some(rider) = rider else { return Some(false) };
    gain_prevented(operation(rider)?).then_some(true)
}

/// Whether `op` is `GainLife` of the amount just prevented (`Performed(0)`,
/// the first instruction's result) for the ability's controller (CR 615.5).
fn gain_prevented(op: &Value) -> bool {
    let x = args(op);
    let amount = field(x, "amount");
    kind(op) == Some("GainLife")
        && kind(amount) == Some("Performed")
        && args(amount).int() == Some(0)
        && kind(field(x, "players")) == Some("One")
        && kind(args(field(x, "players"))) == Some("AbilityController")
}

/// One `ObjectFilter`: "attacking you" (CR 508.1b), else `None` for today's
/// `ObjectFilter::` refusal.
fn defender(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("AttackingDefender") {
        return None;
    }
    let a = args(v);
    // CR 508.1b, 506.4c: the wider key adds the planeswalkers the set controls.
    Some(match (a.get("Players"), a.get("PlayersAndPlaneswalkers")) {
        (Some(p), None) => attacking(p, false),
        (None, Some(p)) => attacking(p, true),
        _ => attacking(&Value::Null, false),
    })
}

/// The player set of an `AttackingDefender`. CR 508.1b: a creature attacks
/// one player, planeswalker or battle, so "attacking you" is that seat and
/// not a planeswalker the seat controls (`walkers` false); with `walkers` it
/// is that seat or a planeswalker its controller has (CR 506.4c). Every other
/// defender set refuses.
fn attacking(players: &Value, walkers: bool) -> Result<Filter, Refusal> {
    match filter::player_set(players)? {
        PlayerSet::One(PlayerRef::You) if walkers => {
            Ok(Filter::AttackingPlayerOrWalker(Relation::You))
        }
        PlayerSet::One(PlayerRef::You) => Ok(Filter::AttackingPlayer(Relation::You)),
        // "One of your opponents": a seat other than the controller's, and
        // with the wider key a planeswalker such a seat controls (CR 506.4c).
        PlayerSet::Opponents(PlayerRef::You) if walkers => {
            Ok(Filter::AttackingPlayerOrWalker(Relation::Opponent))
        }
        PlayerSet::Opponents(PlayerRef::You) => Ok(Filter::AttackingPlayer(Relation::Opponent)),
        _ => Err(shape("attacking defender")),
    }
}
