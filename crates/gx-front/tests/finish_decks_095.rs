//! Cards that finish a deck list, by Oracle id from the release (#5152). Each
//! lowers as a whole: no refusal.

gx_alloc::install!();

use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::dmgtrig::Recipients;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerSet;
use gx_ir::flow::Cond;

fn lowered(id: &str) -> gx_ir::card::Card {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    match cards.iter().find(|l| l.oracle_id == id) {
        Some(l) => l.card.clone(),
        None => panic!("{id} lowers: {:?}", verdicts.get(id)),
    }
}

/// CR 603.2: "deals combat damage to a player who controls more lands than
/// you" is damage to any player, the test of that player made at the event only.
#[test]
fn damage_to_a_player_who_controls_more_is_a_test_at_the_event() {
    let c = lowered("ac8cf699-f67b-44da-bb79-eb95cfc0026d");
    let (event, body) = c
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body)),
            _ => None,
        })
        .expect("the trigger");
    assert!(matches!(event, TriggerEvent::Damage(d) if d.recipients == Recipients::Players(PlayerSet::All)));
    assert!(matches!(
        body.effects.first(),
        Some(Effect::Intervening(Cond::OnEvent(c))) if matches!(**c, Cond::Compare(..))
    ));
}

/// CR 508.3d, 508.1b, 603.4: "whenever an opponent attacks, if they attacked
/// you and/or a planeswalker you control" is one declaration by an opponent,
/// tested as the attackers are declared for an attacker at the controller or
/// their planeswalker.
#[test]
fn an_opponents_attack_at_you_or_your_walker_is_one_declaration() {
    use gx_ir::filter::{PlayerRef, ObjSet};
    let c = lowered("c6639b52-b51d-46e7-a83c-c4621b1cecaa");
    let (event, body) = c
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body)),
            _ => None,
        })
        .expect("the trigger");
    assert!(matches!(
        event,
        TriggerEvent::AttacksWith { players, min: 1, .. } if *players == PlayerSet::Opponents(PlayerRef::You)
    ));
    assert!(matches!(
        body.effects.first(),
        Some(Effect::Intervening(Cond::OnEvent(k))) if matches!(&**k, Cond::Compare(gx_ir::value::Value::Count(s), ..) if matches!(**s, ObjSet::Zone { .. }))
    ));
}

/// CR 508.1d, 611.2a, 500.1: "during target opponent's next turn, creatures that
/// player controls attack this permanent if able" is one effect over the target
/// player and the source, not a rule of the controller.
#[test]
fn a_must_attack_during_the_targets_next_turn_is_one_effect() {
    use gx_ir::effect::KeywordAct;
    use gx_ir::filter::{ObjRef, PlayerRef};
    let c = lowered("7340dbcb-4b26-4038-be8c-a89e76294221");
    let found = c.abilities.iter().any(|a| match a {
        Ability::Activated { body, .. } => body.effects.iter().any(|e| {
            matches!(e, Effect::KeywordAct(a) if **a == KeywordAct::AttackNextTurn {
                player: PlayerRef::Target(0),
                object: ObjRef::Source,
            })
        }),
        _ => false,
    });
    assert!(found, "{:?}", c.abilities);
}
