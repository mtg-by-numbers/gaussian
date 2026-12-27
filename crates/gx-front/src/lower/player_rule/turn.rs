//! `gx-front::lower::player_rule::turn`: a player rule that lasts for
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
//! and `EffectSubjects::Players`), so this module answers before either. It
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

use super::{ban, subject};
use crate::json::Value;
use crate::lower::filter::player_set;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::Ability;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, SeatAbility};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::rule::Rule;

/// Whether `affected` is the ability's controller alone (CR 109.5).
fn controller(affected: &Value) -> bool {
    matches!(affected.obj(), Some([(k, p)])
        if k == "Players" && subject(p) == Some(PlayerSet::One(PlayerRef::You)))
}

/// The one rule the change names: `AdditionalLandPlays` (its count),
/// `GrantKeyword` of hexproof, `SpellTiming` flash (its spell filter) or
/// `HandSize` unlimited (the last two of a name the second item carries).
fn named(c: &Value) -> Option<(&str, &Value)> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, v)]
            if k == "AdditionalLandPlays"
                || (k == "GrantKeyword" && v.str() == Some("Hexproof")) =>
        {
            Some((k.as_str(), v))
        }
        [(k, v)] if k == "SpellTiming" && v.get("timing").and_then(Value::str) == Some("Flash") => {
            v.get("spells").map(|f| (k.as_str(), f))
        }
        [(k, v)] if k == "HandSize" && v.str() == Some("Unlimited") => Some((k.as_str(), v)),
        _ => None,
    }
}

/// The ability an effect over players gives one of them (CR 611.2a, 611.2c), by the reader of the
/// printed one: a ban on casting, a rule about the player (maximum hand size, land plays) or a
/// change of what spells cost, a permission to play cards. `None` for any other duration or player, which keeps its refusal.
fn seat_ability(a: &Value) -> Option<Result<Effect, Refusal>> {
    use crate::lower::effects::{while_you_control_source, your_next_turn};
    let d = a.get("duration")?;
    let until = match d.str() {
        Some("EndOfTurn") => Duration::EndOfTurn,
        Some("Indefinite") => Duration::Indefinite,
        None if your_next_turn(d) => Duration::UntilYourNextTurn,
        None if while_you_control_source(d) => Duration::WhileYouControlSource,
        _ => return None,
    };
    let affected = a.get("affected")?;
    let changes = a.get("changes")?;
    let list = changes.arr()?;
    // A turn's permission to cast from the controller's graveyard is a rule of the turn, which that
    // reader makes; the cards that it reads keep their program.
    if until == Duration::EndOfTurn
        && let [one] = list
        && let Some(("PlayPermission", p)) = super::only(args(one))
        && affected.get("Players").and_then(subject) == Some(PlayerSet::One(PlayerRef::You))
        && let Some(rule @ Ok(_)) = crate::lower::lanes::m1_t7::graveyard_set(a, p)
    {
        return Some(rule);
    }
    let players = affected.get("Players")?;
    // An effect about one player gives that player the ability; one about the opponents or about
    // everyone gives it to the controller (CR 109.5).
    let (seat, who, affected) = match (subject(players), player_set(players)) {
        (Some(who), _) => (PlayerRef::You, who, affected.clone()),
        (None, Ok(PlayerSet::One(p))) => (p, PlayerSet::One(PlayerRef::You), you()),
        _ => return None,
    };
    let ban = match list {
        [one] => ban::change(who, one),
        _ => None,
    };
    let ability = match ban {
        Some(r) => Ability::Replacement(r),
        None => {
            let x = Value::Obj(vec![
                ("kind".into(), Value::Str("Ordinary".into())),
                ("affected".into(), affected),
                ("changes".into(), changes.clone()),
            ]);
            let read = super::ability(&x).or_else(|| crate::lower::costred::ability(&x))?;
            match read {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            }
        }
    };
    let keys = [
        "kind",
        "affected",
        "changes",
        "duration",
        "evaluation",
        "source",
    ];
    if let Err(e) = crate::lower::statics::check_keys(a, &keys) {
        return Some(Err(e));
    }
    // "Your" in the text of another player's ability would be read as theirs.
    if seat != PlayerRef::You && names(changes, "AbilityController") {
        return Some(Err(crate::lower::shape("seat ability controller")));
    }
    Some(Ok(Effect::SeatAbility(Box::new(SeatAbility {
        seat,
        ability,
        until,
    }))))
}

/// `Players(One(AbilityController))`.
fn you() -> Value {
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("args".into(), a),
            ("kind".into(), Value::Str(k.into())),
        ])
    };
    let one = node(
        "One",
        Value::Obj(vec![(
            "kind".into(),
            Value::Str("AbilityController".into()),
        )]),
    );
    Value::Obj(vec![("Players".into(), one)])
}

/// Whether some node of `v` is of kind `k`.
fn names(v: &Value, k: &str) -> bool {
    match v {
        Value::Str(s) => s == k,
        Value::Arr(xs) => xs.iter().any(|x| names(x, k)),
        Value::Obj(m) => m.iter().any(|(_, x)| names(x, k)),
        _ => false,
    }
}

/// One `Operation` by kind: `CreateContinuousEffect` over the controller with
/// one land-play rule for the turn is this module's, else today's lowering.
pub fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let own = k == "CreateContinuousEffect"
        && kind(a.get("source").unwrap_or(&Value::Null)) == Some("Source")
        && matches!(
            a.get("evaluation").and_then(Value::str),
            Some("Snapshot" | "LiveObjects")
        );
    own.then(|| super::named::effect(a))
        .flatten()
        .or_else(|| controllers(k, a))
        .or_else(|| own.then(|| seat_ability(a)).flatten())
}

/// A rule of the controller that a row of its own holds ([`Effect::TurnRule`]).
fn controllers(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let until = crate::lower::effects::your_next_turn(d);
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
    // A key this module does not read would lower a broader rule: refuse by shape.
    if let Err(e) = crate::lower::statics::check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    ) {
        return Some(Err(e));
    }
    if name == "HandSize" {
        return Some(Ok(Effect::GameRule(Rule::NoMaxHandSize)));
    }
    if name == "SpellTiming" {
        // CR 601.3e: the rule is for the turn alone.
        return (!until).then(|| {
            crate::lower::filter::filter(n).map(|f| Effect::TurnRule(Rule::FlashSpells(f)))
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
    Some(crate::lower::player_rule::land_plays(n).map(|n| Effect::TurnRule(Rule::ExtraLands(n))))
}
