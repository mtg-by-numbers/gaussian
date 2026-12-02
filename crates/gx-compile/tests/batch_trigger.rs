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
                    on: Recipient::Objects(ObjSet::EventGroup),
                    changes: vec![Change::Pump {
                        power: Amount::Fixed(1),
                        toughness: Amount::Fixed(1),
                    }],
                }),
            ],
        },
    }]);
    let row = layout::compile(&c, &Subtypes::default()).expect("enters batch compiles");
    assert_eq!(row.triggers.len(), 1);
    assert!(row.triggers[0].batch);
    assert!(!row.effects.triggers.is_empty());
    let decoded = ProgFilter::decode(&row.triggers[0].words).expect("event-group filter");
    assert!(decoded.is_event_group());
}

#[test]
fn refuses_event_group_outside_batch_trigger() {
    let st = Subtypes::default();

    // Non-batch trigger
    let non_batch = card_with(vec![Ability::Triggered {
        event: dies_creature(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                you(),
                Value::Count(Box::new(ObjSet::EventGroup)),
            )],
        },
    }]);
    assert!(layout::compile(&non_batch, &st).is_err());

    // Spell
    let spell = card_with(vec![Ability::Spell(Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            you(),
            Value::Count(Box::new(ObjSet::EventGroup)),
        )],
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
    assert!(statics::row(&stat, &st).is_err());
}
