//! A player's counted declaration of attackers compiles (M1Z-14; CR 508.1,
//! 508.3a, 508.3d): `TriggerEvent::AttacksWith` is the plain attack row with
//! the attacking player's relation and a trigger-time count of the attacking
//! creatures equal to its `min`, so the row fires once per declaration. An
//! intervening "if", a batch, a turn limit, "this" among the attackers and an
//! event-group read refuse by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::spell::{On, cond, seat};

fn with(players: PlayerSet, attackers: Filter, min: u8) -> TriggerEvent {
    TriggerEvent::AttacksWith {
        players,
        attackers,
        min,
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn draw(to: PlayerRef) -> Effect {
    Effect::Draw(PlayerSet::One(to), Value::Fixed(1))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
    }
}

/// CR 508.1a, 508.3a: an attack row whose seat is the attacking player and
/// whose condition counts the attacking creatures, equal to the minimum.
#[test]
fn the_row_counts_the_declaration() {
    let st = Subtypes::default();
    let creature = Filter::Type(CardType::Creature);
    for (players, want) in [
        (you(), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let row = layout::trigger_row(
            &with(players, creature.clone(), 2),
            &body(vec![draw(PlayerRef::EventSubject)]),
            &st,
        )
        .expect("the row compiles");
        assert_eq!(row.on, On::Attacks);
        assert_eq!(row.seat, want);
        assert!(!row.batch);
        assert_ne!(row.this & gx_prog::spell::this::BATCH, 0);
        assert_eq!(row.cond.kind, cond::COUNT);
        assert_eq!(row.cond.cmp, cmp::GE);
        assert_eq!(row.cond.value, 2);
    }
    // The minimum is the condition's value, and the attackers' filter is in
    // both the row's and the count's filter.
    let three = layout::trigger_row(
        &with(you(), creature.clone(), 3),
        &body(vec![draw(PlayerRef::You)]),
        &st,
    )
    .expect("the row compiles");
    assert_eq!(three.cond.value, 3);
    let any = layout::trigger_row(
        &with(you(), Filter::Any, 3),
        &body(vec![draw(PlayerRef::You)]),
        &st,
    )
    .expect("the row compiles");
    assert_ne!(three.cond.filter, any.cond.filter);
    assert_ne!(three.filter, any.filter);
}

/// The row has one condition, carries one attacker and is about any of them.
#[test]
fn every_other_shape_refuses_by_name() {
    let st = Subtypes::default();
    let creature = Filter::Type(CardType::Creature);
    let refused = |ev: TriggerEvent, b: Body| layout::trigger_row(&ev, &b, &st).err();
    let intervening = body(vec![
        Effect::Intervening(Cond::Compare(
            Value::Count(Box::new(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: creature.clone(),
            })),
            Cmp::Ge,
            Value::Fixed(1),
        )),
        draw(PlayerRef::You),
    ]);
    assert_eq!(
        refused(with(you(), creature.clone(), 2), intervening).as_deref(),
        Some("engine:attacks with an intervening if")
    );
    assert_eq!(
        refused(
            TriggerEvent::OnceEachTurn(Box::new(with(you(), creature.clone(), 2))),
            body(vec![draw(PlayerRef::You)])
        )
        .as_deref(),
        Some("engine:attacks with an intervening if")
    );
    assert_eq!(
        refused(
            TriggerEvent::Batch(Box::new(with(you(), creature.clone(), 2))),
            body(vec![draw(PlayerRef::You)])
        )
        .as_deref(),
        Some("engine:nested batch trigger")
    );
    assert_eq!(
        refused(
            with(you(), Filter::SameObject(ObjRef::Source), 1),
            body(vec![draw(PlayerRef::You)])
        )
        .as_deref(),
        Some("engine:attacks with this")
    );
    assert_eq!(
        refused(
            with(you(), creature, 2),
            body(vec![Effect::GainLife(
                you(),
                Value::Count(Box::new(ObjSet::EventGroup)),
            )])
        )
        .as_deref(),
        Some("engine:event group on attacks with")
    );
}
