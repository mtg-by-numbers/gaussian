//! The emblem lane (`gx_front::lower::lanes::emblem`): an effect that gives its
//! controller an emblem with one static, triggered or activated ability lowers
//! to `Effect::CreateEmblem` (CR 114.1, 114.2); two or more abilities lower to
//! `Effect::CreateEmblemOf`, for other players to `Effect::EmblemFor`; none, or another kind of ability
//! refuse `shape:emblem`. The shapes are those of real
//! planeswalker ultimates, with invented content.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, evsubj};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

const TRIGGERED: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"choose":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"players":{"args":{"kind":"EventSubject"},"kind":"One"}},"kind":"Sacrifice"},"result":4294967295},"kind":"Effect"}]},"event":{"Turn":{"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"point":"UpkeepBegins"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}"#;
const STATIC: &str = r#"{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"power":{"args":1,"kind":"Constant"},"toughness":{"args":1,"kind":"Constant"}},"kind":"Pump"}],"kind":"Ordinary"},"kind":"Static"}"#;
const ACTIVATED: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Generic":1},{"Color":"Black"}]}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn emblem(abilities: &[&str], actor: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CreateEmblem","args":{{"abilities":[{}],"actor":{actor}}}}}"#,
        abilities.join(",")
    ))
}

fn lowered(op: &Value) -> Ability {
    match ability::effect(op) {
        Ok(Effect::CreateEmblem(a)) => *a,
        other => panic!("expected CreateEmblem, got {other:?}"),
    }
}

#[test]
fn each_of_the_three_kinds_lowers_to_its_ability() {
    assert!(matches!(
        lowered(&emblem(&[STATIC], YOU)),
        Ability::Static(_)
    ));
    assert!(matches!(
        lowered(&emblem(&[TRIGGERED], YOU)),
        Ability::Triggered { .. }
    ));
    assert!(matches!(
        lowered(&emblem(&[ACTIVATED], YOU)),
        Ability::Activated { .. }
    ));
}

#[test]
fn two_abilities_are_one_emblem_and_none_refuses() {
    assert!(matches!(
        ability::effect(&emblem(&[STATIC, TRIGGERED], YOU)),
        Ok(Effect::CreateEmblemOf(v)) if v.len() == 2
    ));
    assert_eq!(
        ability::effect(&emblem(&[], YOU)),
        Err("shape:emblem".to_owned())
    );
}

#[test]
fn other_players_who_get_the_emblem_are_named() {
    let target = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let of = |actor| ability::effect(&emblem(&[TRIGGERED], actor));
    assert!(matches!(
        of(target),
        Ok(Effect::EmblemFor(PlayerSet::One(PlayerRef::Target(0)), v)) if v.len() == 1
    ));
    assert!(matches!(
        of(r#"{"kind":"All"}"#),
        Ok(Effect::EmblemFor(PlayerSet::All, _))
    ));
}

#[test]
fn a_conditional_or_keyword_ability_refuses() {
    for k in ["Conditional", "Keyword"] {
        let one = format!(r#"{{"kind":"{k}","args":{{}}}}"#);
        assert_eq!(
            ability::effect(&emblem(&[&one], YOU)),
            Err("shape:emblem".to_owned())
        );
    }
    // A replacement is an ability an emblem may have; one that does not lower keeps its own refusal.
    let one = r#"{"kind":"Replacement","args":{}}"#;
    assert_eq!(
        ability::effect(&emblem(&[one], YOU)),
        Err("Ability::Replacement".to_owned())
    );
}

/// The emblem is a new object: the body of the trigger that makes it
/// changes nothing in how its ability lowers (CR 114.3).
#[test]
fn the_makers_trigger_context_does_not_leak_into_the_emblem() {
    let op = emblem(&[TRIGGERED], YOU);
    let alone = ability::effect(&op);
    assert!(alone.is_ok(), "{alone:?}");
    let leaves = TriggerEvent::Leaves(Filter::Any);
    let inside = evsubj::body(&leaves, || ability::effect(&op));
    assert_eq!(inside, alone);
}
