//! A resolving effect "target creature gains '<triggered ability>' until end of
//! turn" compiles (CR 113.10, 611.2a): the effect table's part is a
//! `GrantTrigger` naming the granted row, appended after the card's printed
//! triggers (CR 113.7, 603.3a). An effect grant is numbered before a static
//! grant. A granted dies trigger compiles (CR 603.10a: it looks back).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::effects::Rows;
use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile};
use gx_compile::statics::Op;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::spell::On;

fn draw() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
    }
}

fn trigger(event: TriggerEvent) -> Ability {
    Ability::Triggered {
        event,
        body: draw(),
    }
}

fn deals_damage() -> Ability {
    trigger(TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)))
}

/// "Target creature gains '<a>' until end of turn."
fn gains(a: Ability) -> Ability {
    Ability::Spell(Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![Effect::Continuous(Continuous {
            on: Recipient::Target(0),
            changes: vec![Change::GrantAbility(Box::new(a))],
            duration: Duration::EndOfTurn,
        })],
    })
}

fn static_grant(a: Ability) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Controller(Relation::You),
        }),
        changes: vec![Change::GrantAbility(Box::new(a))],
        cond: None,
    })
}

fn card(types: CardType, abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![types],
        abilities,
        ..Card::default()
    }
}

fn row(abilities: Vec<Ability>) -> Row {
    compile(&card(CardType::Instant, abilities), &Subtypes::default()).expect("compiles")
}

#[test]
fn an_effect_grant_of_a_trigger_compiles_to_a_part_naming_the_row() {
    let r = row(vec![gains(deals_damage())]);
    assert_eq!(r.own_triggers, 0);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert_eq!(
        Rows::part(&r.effects.spell, 0).map(|p| p.op),
        Some(Op::GrantTrigger(0))
    );
    // Every per-trigger table lines up with the trigger list.
    assert_eq!(r.effects.triggers.len(), 1);
    assert_eq!(r.tokens.triggers.len(), 1);
}

#[test]
fn a_grant_after_a_printed_trigger_indexes_past_it() {
    let own = deals_damage();
    let r = row(vec![own, gains(deals_damage())]);
    assert_eq!(r.own_triggers, 1);
    assert_eq!(r.triggers.len(), 2);
    assert_eq!(
        Rows::part(&r.effects.spell, 0).map(|p| p.op),
        Some(Op::GrantTrigger(1))
    );
}

#[test]
fn an_effect_grant_is_numbered_before_a_static_grant() {
    let r = row(vec![static_grant(deals_damage()), gains(deals_damage())]);
    assert_eq!(r.own_triggers, 0);
    assert_eq!(r.triggers.len(), 2);
    assert_eq!(
        Rows::part(&r.effects.spell, 0).map(|p| p.op),
        Some(Op::GrantTrigger(0))
    );
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(1));
}

#[test]
fn a_granted_dies_trigger_compiles() {
    let dies = trigger(TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::SameObject(ObjRef::Source),
    });
    let r = row(vec![gains(dies)]);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Die);
}

#[test]
fn a_granted_activated_ability_still_refuses() {
    let a = Ability::Activated {
        cost: gx_ir::cost::Cost::default(),
        limits: gx_ir::ability::Limits::default(),
        body: Body::default(),
    };
    let e = compile(
        &card(CardType::Instant, vec![gains(a)]),
        &Subtypes::default(),
    )
    .expect_err("refused");
    assert_eq!(e, "engine:granted ability kind");
}
