//! Mobilize (`gx_front::lower::mech::kw3::mobilize`; CR 702.181a): the printed
//! keyword lowers to one attack trigger of the creature itself that makes N
//! 1/1 red Warrior tokens tapped and attacking, then a delayed trigger at the
//! next end step that holds those tokens and sacrifices them. N is a constant
//! or a count read as the ability resolves; a cost or a filter refuses by name.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_front::ir::tokens::EnterState;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn node(amount: &str, cost: &str) -> Value {
    parse(
        format!(
            r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":{amount},"cost":{cost},"filter":null,
            "mechanic":"Mobilize"}}}}}}}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn lowered(amount: &str) -> Ability {
    mech::ability(&node(amount, "null"))
        .expect("taken")
        .expect("lowers")
}

/// CR 702.181a, 508.4, 603.7c, 701.21a: the attack trigger makes the tokens
/// attacking and holds them for the end step's sacrifice.
#[test]
fn mobilize_makes_attacking_warriors_and_sacrifices_them() {
    let Ability::Triggered { event, body } = lowered(r#"{"kind":"Constant","args":2}"#) else {
        panic!("a triggered ability");
    };
    assert_eq!(event, TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)));
    assert!(body.targets.is_empty());
    let [Effect::TokensEnter(x), Effect::DelayedTrigger(d)] = body.effects.as_slice() else {
        panic!("tokens attacking, then a delayed trigger");
    };
    assert_eq!(x.state, EnterState::Attacking(None), "each token's controller chooses");
    let Effect::CreateTokens(made) = &x.make else {
        panic!("tokens");
    };
    assert!(made.face.tapped);
    assert_eq!(made.count, Num::Fixed(2));
    assert_eq!(made.who, PlayerRef::You);
    assert_eq!(made.face.types, vec![CardType::Creature]);
    assert_eq!(made.face.subtypes, vec!["Warrior".to_owned()]);
    assert_eq!(made.face.colours, vec![Colour::R]);
    assert_eq!(made.face.pt, Some((1, 1)));
    assert_eq!(
        d.event,
        TriggerEvent::Step { step: Step::End, players: PlayerSet::All }
    );
    assert!(d.once && d.next);
    assert_eq!(d.hold, Some(ObjSet::Created(0)));
    assert!(matches!(
        d.body.effects.as_slice(),
        [Effect::Sacrifice { set: ObjSet::Held, players: PlayerSet::One(PlayerRef::You), one: false }]
    ));
}

/// CR 702.181a, 608.2h: a count (here the creature's graveyard) is the
/// tokens' number as the ability resolves.
#[test]
fn mobilize_with_a_count_reads_it_on_resolution() {
    let count = r#"{"args":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"kind":"CountObjects"}"#;
    let Ability::Triggered { body, .. } = lowered(count) else {
        panic!("a triggered ability");
    };
    assert!(matches!(
        body.effects.first(),
        Some(Effect::TokensEnter(x))
            if matches!(&x.make, Effect::CreateTokens(m) if m.face.tapped && !matches!(m.count, Num::Fixed(_)))
    ));
}

/// A mobilize node with a cost refuses by its mechanic name.
#[test]
fn mobilize_with_a_cost_refuses() {
    let n = node(r#"{"kind":"Constant","args":1}"#, r#"{"kind":"Free"}"#);
    assert_eq!(
        mech::ability(&n).expect("taken"),
        Err("engine:mechanic Mobilize".to_owned())
    );
}
