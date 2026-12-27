//! Compilation of "one or more" batch triggers (`TriggerEvent::Batch`) and
//! event-group reads (`ObjSet::EventGroup`, `Filter::EVENT_GROUP`, CR 603.2c).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::Cost;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{On, this};

fn card_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities,
        ..Card::default()
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn dies_creature() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::Type(CardType::Creature),
    }
}

fn enters_creature() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Type(CardType::Creature),
    }
}

#[test]
fn batch_trigger_compiles_with_batch_flag_and_event_group_filter() {
    let c = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(dies_creature())),
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::GainLife(you(), Value::Count(Box::new(ObjSet::EventGroup))),
                Effect::GainLife(
                    you(),
                    Value::Expr(Box::new(Expr::Sum(Prop::Power, ObjSet::EventGroup))),
                ),
            ],
            ..Default::default()
        },
    }]);
    let row = layout::compile(&c, &Subtypes::default()).expect("batch trigger compiles");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Die);
    assert!(tr.batch);
    assert_ne!(tr.this & this::BATCH, 0);
    assert_ne!(tr.this & this::GROUP, 0);
    assert!(ProgFilter::EVENT_GROUP.is_event_group());
    assert!(!ProgFilter::ANY.is_event_group());
    let decoded = ProgFilter::decode(&tr.words).expect("event-group filter in words");
    assert!(decoded.is_event_group());

    // A batch trigger whose routine never reads EventGroup sets BATCH only, not GROUP.
    let plain = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(dies_creature())),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(you(), Value::Fixed(1))],
            ..Default::default()
        },
    }]);
    let plain_row = layout::compile(&plain, &Subtypes::default()).expect("plain batch compiles");
    assert!(plain_row.triggers[0].batch);
    assert_ne!(plain_row.triggers[0].this & this::BATCH, 0);
    assert_eq!(plain_row.triggers[0].this & this::GROUP, 0);
}

#[test]
fn batch_trigger_compiles_counters_and_continuous_over_event_group() {
    let c = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(enters_creature())),
        body: Body {
            targets: Vec::new(),
            effects: vec![
                Effect::AddCounters {
                    on: ObjSet::EventGroup,
                    counter: Counter::PlusOne,
                    count: Value::Fixed(1),
                },
                Effect::Continuous(Continuous {
                    duration: gx_ir::continuous::Duration::EndOfTurn,
                    on: Recipient::Objects(ObjSet::EventGroup),
                    changes: vec![Change::Pump {
                        power: Amount::Fixed(1),
                        toughness: Amount::Fixed(1),
                    }],
                }),
            ],
            ..Default::default()
        },
    }]);
    let row = layout::compile(&c, &Subtypes::default()).expect("enters batch compiles");
    assert_eq!(row.triggers.len(), 1);
    assert!(row.triggers[0].batch);
    assert!(!row.effects.triggers.is_empty());
    let decoded = ProgFilter::decode(&row.triggers[0].words).expect("event-group filter");
    assert!(decoded.is_event_group());
}

/// Limitation `engine:event group without a batch of objects`: reading
/// `ObjSet::EventGroup` outside a triggered ability is refused. A
/// single-event trigger reads a group of one member (CR 603.2,
/// `tests/event_subject.rs`).
#[test]
fn refuses_event_group_outside_a_trigger() {
    let st = Subtypes::default();

    // Spell
    let spell = card_with(vec![Ability::Spell(Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            you(),
            Value::Count(Box::new(ObjSet::EventGroup)),
        )],
        ..Default::default()
    })]);
    assert!(layout::compile(&spell, &st).is_err());

    // Activated ability
    let activated = card_with(vec![Ability::Activated {
        cost: Cost::default(),
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                you(),
                Value::Count(Box::new(ObjSet::EventGroup)),
            )],
            ..Default::default()
        },
    }]);
    assert!(layout::compile(&activated, &st).is_err());

    // Static scope
    let stat = StaticAbility {
        scope: Scope::Objects(ObjSet::EventGroup),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    };
    assert!(statics::row(&stat, &st, &mut Vec::new()).is_err());
}

/// Limitation `engine:event group without a batch of objects`: a batch trigger
/// whose event row carries no object subject in
/// `gx-core::trigger::subject_of` (damage, draw, life, step) cannot read
/// `ObjSet::EventGroup`; a damage batch that does not read the group still
/// compiles, as does an object-subject batch (dies).
#[test]
fn refuses_event_group_on_batch_damage_and_draw() {
    let st = Subtypes::default();
    let count_group = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            you(),
            Value::Count(Box::new(ObjSet::EventGroup)),
        )],
        ..Default::default()
    };
    let damage_ev = TriggerEvent::Damage(Box::new(DamageEvent {
        sources: Filter::Type(CardType::Creature),
        recipients: Recipients::Players(PlayerSet::Opponents(PlayerRef::You)),
        kind: gx_ir::dmgtrig::DamageKind::Combat,
        subject: Subject::Source,
        per: Per::SourceRecipient,
    }));

    // Batch damage reading EventGroup must be refused.
    let batch_damage = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(damage_ev.clone())),
        body: count_group.clone(),
    }]);
    assert!(
        layout::compile(&batch_damage, &st).is_err(),
        "batch damage trigger reading EventGroup must be refused"
    );

    // Batch draw reading EventGroup must be refused.
    let batch_draw = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(TriggerEvent::Draws(you()))),
        body: count_group.clone(),
    }]);
    assert!(
        layout::compile(&batch_draw, &st).is_err(),
        "batch draw trigger reading EventGroup must be refused"
    );

    // Control: the same damage batch without an EventGroup read still compiles.
    let plain_damage = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(damage_ev)),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(you(), Value::Fixed(1))],
            ..Default::default()
        },
    }]);
    let row =
        layout::compile(&plain_damage, &st).expect("damage batch without EventGroup compiles");
    assert_eq!(row.triggers[0].on, On::Damage);
    assert!(row.triggers[0].batch);
    assert_eq!(row.triggers[0].this & this::GROUP, 0);

    // Control: an object-subject batch (dies) reading EventGroup still compiles.
    let batch_dies = card_with(vec![Ability::Triggered {
        event: TriggerEvent::Batch(Box::new(dies_creature())),
        body: count_group,
    }]);
    let dies_row =
        layout::compile(&batch_dies, &st).expect("dies batch reading EventGroup compiles");
    assert_eq!(dies_row.triggers[0].on, On::Die);
    assert_ne!(dies_row.triggers[0].this & this::GROUP, 0);
}
