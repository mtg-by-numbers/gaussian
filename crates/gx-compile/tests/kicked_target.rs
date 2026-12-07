//! CR 702.33g kicked-only targets compile as their plain base with
//! `kicked_only` set, and every placement the engine does not build refuses
//! by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;

fn creature(kind: TargetKind) -> Target {
    Target {
        kind,
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn plain() -> Target {
    creature(TargetKind::Object(Zone::Battlefield))
}

fn only(base: TargetBase, filter: Filter) -> Target {
    Target {
        kind: TargetKind::KickedOnly(base),
        filter,
        players: Players::All,
    }
}

fn card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities,
        ..Card::default()
    }
}

fn spell(targets: Vec<Target>, effects: Vec<Effect>) -> Card {
    card(vec![Ability::Spell(Body {
        targets,
        effects,
        ..Default::default()
    })])
}

fn damage(i: u8) -> Effect {
    Effect::Damage {
        to: Recipient::Target(i),
        amount: Value::Fixed(2),
    }
}

fn kicked(then: Vec<Effect>, otherwise: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::Kicked,
        then,
        otherwise,
    }
}

fn err(c: &Card) -> String {
    layout::compile(c, &Subtypes::default()).unwrap_err()
}

fn ok_row(c: &Card) -> layout::Row {
    layout::compile(c, &Subtypes::default()).expect("compiles")
}

#[test]
fn object_base_compiles_marked() {
    let c = spell(
        vec![
            plain(),
            only(
                TargetBase::Object(Zone::Battlefield),
                Filter::Type(CardType::Creature),
            ),
        ],
        vec![kicked(vec![damage(0), damage(1)], vec![damage(0)])],
    );
    let row = ok_row(&c);
    assert_eq!(row.targets.len(), 2);
    assert!(!row.targets[0].kicked_only && !row.targets[0].gift_only);
    assert!(row.targets[1].kicked_only && !row.targets[1].gift_only);
    assert_eq!(row.targets[1].zones, row.targets[0].zones);
    assert_eq!(row.targets[1].types, row.targets[0].types);
    assert!(!row.targets[1].players);
}

#[test]
fn graveyard_object_base_keeps_its_zone() {
    let c = spell(
        vec![
            plain(),
            only(
                TargetBase::Object(Zone::Graveyard),
                Filter::Type(CardType::Creature),
            ),
        ],
        vec![kicked(
            vec![damage(0), Effect::Destroy(ObjSet::One(ObjRef::Target(1)))],
            vec![damage(0)],
        )],
    );
    let row = ok_row(&c);
    assert!(row.targets[1].kicked_only);
    assert_ne!(row.targets[1].zones, row.targets[0].zones);
    assert!(!row.targets[1].players);
}

#[test]
fn player_base_compiles_marked() {
    let c = spell(
        vec![plain(), only(TargetBase::Player, Filter::Any)],
        vec![kicked(
            vec![
                damage(0),
                Effect::Draw(PlayerSet::One(PlayerRef::Target(1)), Value::Fixed(1)),
            ],
            vec![damage(0)],
        )],
    );
    let row = ok_row(&c);
    assert!(row.targets[1].kicked_only);
    assert_eq!(row.targets[1].zones, 0);
    assert_eq!(row.targets[1].types, 0);
    assert!(row.targets[1].players);
}

#[test]
fn any_base_compiles_marked() {
    let c = spell(
        vec![plain(), only(TargetBase::Any, Filter::Any)],
        vec![kicked(vec![damage(0), damage(1)], vec![damage(0)])],
    );
    let row = ok_row(&c);
    assert!(row.targets[1].kicked_only);
    assert!(row.targets[1].players);
    assert_ne!(row.targets[1].zones, 0);
}

#[test]
fn kicked_only_before_always_target_refuses_order() {
    let c = spell(
        vec![only(TargetBase::Any, Filter::Any), plain()],
        vec![kicked(vec![damage(0), damage(1)], vec![damage(1)])],
    );
    assert_eq!(err(&c), "compile:kicked target order");
}

#[test]
fn gift_and_kicked_targets_together_refuse() {
    let gift = Target {
        kind: TargetKind::GiftOnly(TargetBase::Any),
        filter: Filter::Any,
        players: Players::All,
    };
    let c = spell(
        vec![plain(), gift, only(TargetBase::Any, Filter::Any)],
        vec![kicked(vec![damage(0), damage(2)], vec![damage(0)])],
    );
    assert_eq!(err(&c), "compile:kicked target with gift");
}

fn one_extra(effects: Vec<Effect>) -> Card {
    spell(vec![plain(), only(TargetBase::Any, Filter::Any)], effects)
}

#[test]
fn read_unconditionally_refuses_outside_kick() {
    let c = one_extra(vec![damage(0), damage(1)]);
    assert_eq!(err(&c), "compile:kicked target outside kick");
}

#[test]
fn read_in_otherwise_refuses_outside_kick() {
    let c = one_extra(vec![kicked(vec![damage(0)], vec![damage(0), damage(1)])]);
    assert_eq!(err(&c), "compile:kicked target outside kick");
}

#[test]
fn read_under_not_kicked_refuses_outside_kick() {
    let c = one_extra(vec![Effect::If {
        cond: Cond::Not(Box::new(Cond::Kicked)),
        then: vec![damage(0), damage(1)],
        otherwise: vec![damage(0)],
    }]);
    assert_eq!(err(&c), "compile:kicked target outside kick");
}

#[test]
fn read_deep_below_kicked_compiles() {
    let c = one_extra(vec![
        damage(0),
        kicked(
            vec![Effect::May(vec![Effect::If {
                cond: Cond::Not(Box::new(Cond::Kicked)),
                then: Vec::new(),
                otherwise: vec![damage(1)],
            }])],
            Vec::new(),
        ),
    ]);
    assert!(ok_row(&c).targets[1].kicked_only);
}

#[test]
fn read_only_under_kicked_with_refuses() {
    let c = one_extra(vec![
        damage(0),
        Effect::If {
            cond: Cond::KickedWith(0),
            then: vec![damage(1)],
            otherwise: Vec::new(),
        },
    ]);
    assert_eq!(err(&c), "engine:kicked target with");
}

#[test]
fn modal_spell_refuses() {
    let modal = Effect::Modal(Box::new(gx_ir::modal::Modal {
        modes: vec![(0, vec![damage(0)]), (1, vec![damage(1)])],
    }));
    let c = one_extra(vec![damage(0), kicked(vec![modal], Vec::new())]);
    assert_eq!(err(&c), "compile:kicked target in modes");
}

#[test]
fn divided_spell_refuses() {
    let c = one_extra(vec![
        damage(0),
        kicked(
            vec![Effect::Damage {
                to: Recipient::Target(1),
                amount: Value::Share(1),
            }],
            Vec::new(),
        ),
    ]);
    assert_eq!(err(&c), "compile:kicked target divided");
}

fn body(targets: Vec<Target>, effects: Vec<Effect>) -> Body {
    Body {
        targets,
        effects,
        ..Default::default()
    }
}

#[test]
fn activated_ability_refuses() {
    let b = body(
        vec![only(TargetBase::Any, Filter::Any)],
        vec![kicked(vec![damage(0)], Vec::new())],
    );
    let a = Ability::Activated {
        cost: gx_ir::cost::Cost::default(),
        limits: gx_ir::ability::Limits::default(),
        body: b,
    };
    assert_eq!(err(&card(vec![a])), "compile:kicked target outside a spell");
}

#[test]
fn triggered_ability_refuses() {
    let b = body(
        vec![only(TargetBase::Any, Filter::Any)],
        vec![kicked(vec![damage(0)], Vec::new())],
    );
    let a = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: b,
    };
    assert_eq!(err(&card(vec![a])), "compile:kicked target outside a spell");
}
