//! Seam M1Z-14: the appended `TriggerEvent::AttacksWith` ("whenever you attack
//! with two or more creatures", "whenever another player attacks"; CR 508.1,
//! 508.3a) is refused by name, alone and under a batch, until M1Z-14's
//! behaviour lane builds its row and deletes these cases.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;

/// The refusal compiling a creature with one trigger on `event` that draws a
/// card produces, `None` when it compiles.
fn refusal(event: TriggerEvent) -> Option<String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// "You attack with two or more creatures" and "another player attacks"
/// refuse as the attack-declaration trigger, nothing else.
#[test]
fn attacks_with_is_refused_by_name() {
    for players in [
        PlayerSet::One(PlayerRef::You),
        PlayerSet::Opponents(PlayerRef::You),
    ] {
        let ev = TriggerEvent::AttacksWith {
            players,
            attackers: Filter::Type(CardType::Creature),
            min: 2,
        };
        assert_eq!(
            refusal(ev.clone()).as_deref(),
            Some("engine:attacks with trigger")
        );
        assert_eq!(
            refusal(TriggerEvent::OnceEachTurn(Box::new(ev))).as_deref(),
            Some("engine:attacks with trigger")
        );
    }
}
