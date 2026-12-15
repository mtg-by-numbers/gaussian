//! `gx-front::lower::lanes::turn_player_rules`: a player rule that lasts for
//! the turn (CR 611.2a, 305.2, 514.2).
//!
//! A resolving ability that gives its controller a rule until end of turn —
//! "you may play an additional land this turn" — is one
//! `CreateContinuousEffect` over the controller (`Players`) with one
//! `PlayerRule` change, `duration` `EndOfTurn` and source the ability's
//! itself. A rule of a player applies to whatever concerns it when it is
//! checked (CR 611.2c locks only the set of an effect that changes
//! characteristics), so both evaluations name one answer. It lowers to
//! [`Effect::TurnRule`], which the readers of the rule see after the
//! battlefield walk (`gx-core` `marks::link::TURN_RULE`).
//!
//! The shared lowering refuses this shape twice (`EffectEvaluation::LiveObjects`
//! and `EffectSubjects::Players`), so this lane answers before either. It
//! answers only for a rule it lowers: additional land plays, hexproof for the
//! controller (CR 702.11c), spells cast as though they had flash this turn
//! (CR 601.3e, `Rule::FlashSpells`, the spell filter kept), and, lasting the
//! rest of the game (`Indefinite`), no maximum hand size (CR 402.2,
//! [`Effect::GameRule`]). Every other rule or duration keeps today's refusals,
//! and so does any player but the controller.
//!
//! Hexproof also lowers with `UntilNextTurn` of the controller (CR 611.2a,
//! 500.1) to [`Effect::TurnRuleUntilYourNextTurn`]; a land-play rule with that
//! duration keeps the refusal, and so does another player's turn.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::rule::Rule;

/// The parser kinds this lane lowers: none, it adds a shape of `Operation`.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: `CreateContinuousEffect` over one turn rule.
pub const HOOKS: Hooks = Hooks {
    effect: Some(turn_rule),
    ..Hooks::NONE
};

/// Whether `affected` is the ability's controller alone (CR 109.5).
fn controller(affected: &Value) -> bool {
    let Some([(k, players)]) = affected.obj() else {
        return false;
    };
    k == "Players"
        && kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
}

/// The one rule the change names: `AdditionalLandPlays` (its count),
/// `GrantKeyword` of hexproof, `SpellTiming` flash (its spell filter) or
/// `HandSize` unlimited (the last two of a name the second item carries).
fn named(c: &Value) -> Option<(&str, &Value)> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, v)] if k == "AdditionalLandPlays" || (k == "GrantKeyword" && v.str() == Some("Hexproof")) => {
            Some((k.as_str(), v))
        }
        [(k, v)] if k == "SpellTiming" && v.get("timing").and_then(Value::str) == Some("Flash") => {
            v.get("spells").map(|f| (k.as_str(), f))
        }
        [(k, v)] if k == "HandSize" && v.str() == Some("Unlimited") => Some((k.as_str(), v)),
        _ => None,
    }
}

/// One `Operation` by kind: `CreateContinuousEffect` over the controller with
/// one land-play rule for the turn is this lane's, else today's lowering.
fn turn_rule(k: &str, a: &Value) -> Answer<Effect> {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let until = super::super::effects::your_next_turn(d);
    if k != "CreateContinuousEffect"
        || !(d.str() == Some("EndOfTurn") || d.str() == Some("Indefinite") || until)
        || kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source")
        || !matches!(
            a.get("evaluation").and_then(Value::str),
            Some("Snapshot" | "LiveObjects")
        )
        || !controller(a.get("affected").unwrap_or(&Value::Null))
    {
        return None;
    }
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let (name, n) = named(change)?;
    // The hand size lasts the rest of the game; every other rule, the turn.
    if (name == "HandSize") != (d.str() == Some("Indefinite")) {
        return None;
    }
    // A key this lane does not read would lower a broader rule: refuse by shape.
    if let Err(e) = super::super::statics::check_keys(a, &[
        "kind", "affected", "changes", "duration", "evaluation", "source",
    ]) {
        return Some(Err(e));
    }
    if name == "HandSize" {
        return Some(Ok(Effect::GameRule(Rule::NoMaxHandSize)));
    }
    if name == "SpellTiming" {
        // CR 601.3e: the rule is for the turn alone.
        return (!until).then(|| {
            super::super::filter::filter(n).map(|f| Effect::TurnRule(Rule::FlashSpells(f)))
        });
    }
    if name == "GrantKeyword" {
        let rule = Rule::Hexproof;
        return Some(Ok(if until {
            Effect::TurnRuleUntilYourNextTurn(rule)
        } else {
            Effect::TurnRule(rule)
        }));
    }
    // CR 305.2: land plays are counted for one turn only.
    if until {
        return None;
    }
    Some(super::super::player_rule::land_plays(n).map(|n| Effect::TurnRule(Rule::ExtraLands(n))))
}
