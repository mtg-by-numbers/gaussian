//! A player's counted declaration of attackers compiles (M1Z-14; CR 508.1,
//! 508.3a, 508.3d): `TriggerEvent::AttacksWith` is the plain attack row with
//! the attacking player's relation and a trigger-time count of the attacking
//! creatures equal to its `min`, so the row fires once per declaration. An
//! intervening "if" of several parts, a batch, a turn limit and "this" among the attackers refuse
//! by name; a routine reading the event group compiles with `this::GROUP`.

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
        ..Default::default()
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
    // CR 603.4: a body's own "if" of several parts has no place beside the count.
    let mut two = intervening.clone();
    two.effects.insert(0, two.effects[0].clone());
    assert!(refused(with(you(), creature.clone(), 2), two).is_some());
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
}

/// CR 508.3a, 603.2c: a routine that reads the declaration's attackers ("that
/// many", "each of those creatures") compiles; the row is one batch with a
/// group, counted at `min`.
#[test]
fn a_routine_reading_the_group_compiles_with_a_group_row() {
    use gx_prog::spell::this;
    let st = Subtypes::default();
    let row = layout::trigger_row(
        &with(you(), Filter::Type(CardType::Creature), 2),
        &body(vec![Effect::GainLife(
            you(),
            Value::Count(Box::new(ObjSet::EventGroup)),
        )]),
        &st,
    )
    .expect("the group read compiles");
    assert_eq!(row.on, On::Attacks);
    assert_ne!(row.this & this::GROUP, 0);
    assert_ne!(row.this & this::BATCH, 0);
    assert_eq!(row.cond.kind, cond::COUNT);
    assert_eq!(row.cond.value, 2);
}

/// CR 508.1a, 603.4: "whenever an opponent attacks with creatures, if two or
/// more of them attack one of your opponents or a planeswalker they control": the intervening
/// "if" stands in the row's count when the attackers are any creature (only
/// creatures attack), so the row compiles with that one condition, once for the
/// declaration (`this::BATCH`).
#[test]
fn an_intervening_if_stands_in_for_the_count_of_creature_attackers() {
    let st = Subtypes::default();
    let creature = Filter::Type(CardType::Creature);
    let row = layout::trigger_row(
        &with(PlayerSet::Opponents(PlayerRef::You), creature.clone(), 1),
        &body(vec![
            Effect::Intervening(Cond::Compare(
                Value::Count(Box::new(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Attacking,
                        Filter::AttackingPlayerOrWalker(gx_ir::filter::Relation::Opponent),
                    ]),
                })),
                Cmp::Ge,
                Value::Fixed(2),
            )),
            draw(PlayerRef::You),
        ]),
        &st,
    )
    .expect("the row compiles");
    assert_eq!((row.cond.kind, row.cond.cmp, row.cond.value), (cond::COUNT, cmp::GE, 2));
    assert_ne!(row.this & gx_prog::spell::this::BATCH, 0);
    assert_eq!(row.seat, seat::OPPONENT);
}

/// CR 603.2c, 603.2h: "whenever one or more [attackers] attack ... only once
/// each turn" is the counted row with the once-each-turn mark beside the batch
/// bit (it was refused as an intervening "if"), also for a filter that reads
/// counters ("modified", CR 700.9).
#[test]
fn a_once_each_turn_limit_rides_beside_the_count() {
    use gx_prog::spell::this;
    let st = Subtypes::default();
    let modified = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Modified]);
    let row = layout::trigger_row(
        &TriggerEvent::OnceEachTurn(Box::new(with(you(), modified, 1))),
        &body(vec![draw(PlayerRef::You)]),
        &st,
    )
    .expect("the row compiles");
    assert_eq!(row.on, On::Attacks);
    assert_eq!(row.cond.kind, cond::COUNT);
    assert_eq!(row.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
    assert_eq!(row.this & this::BATCH, this::BATCH);
}

/// CR 603.4, 508.3d: a count of attackers and an "if" of the body's own are asked together.
#[test]
fn a_count_and_an_intervening_if_are_both_members() {
    let count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(you()),
        filter: Filter::Any,
    }));
    let own = Effect::Intervening(Cond::Compare(count, Cmp::Ge, Value::Fixed(7)));
    let row = layout::trigger_row(
        &with(you(), Filter::Type(CardType::Artifact), 1),
        &body(vec![own, draw(PlayerRef::You)]),
        &Subtypes::default(),
    )
    .expect("the row compiles");
    assert_eq!(row.cond.kind, cond::ALL_OF);
    assert_eq!(row.members[0].kind, cond::COUNT);
    assert_eq!(row.members[0].value, 1);
    assert_eq!(row.members[1].value, 7);
}
