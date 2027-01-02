//! "When this Class becomes level N" compiles to an `On::ClassLevel` row whose
//! minimum level is the level it sits in (CR 717.2a, 603.2).

gx_alloc::install!();

use gx_compile::class::{ClassBar, ClassRows, compile_class};
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::On;

fn level_trigger(level: u8) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ClassLevel {
            level,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
    }
}

fn class_card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Class".into()],
        abilities,
        ..Card::default()
    }
}

fn bars() -> Vec<ClassBar> {
    let cost = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    vec![ClassBar { cost, first: 1 }, ClassBar { cost, first: 2 }]
}

/// Level 1's own ability, so the level triggers sit at indexes 1 and 2.
fn upkeep() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
    }
}

#[test]
fn level_trigger_row_carries_the_level_it_sits_in() {
    let st = Subtypes::default();
    let c = class_card(vec![upkeep(), level_trigger(2), level_trigger(3)]);
    let row = compile_class(&c, &bars(), &st).expect("level triggers compile");
    assert_eq!(row.triggers.len(), 3);
    assert_eq!(row.triggers[1].on, On::ClassLevel);
    assert_eq!(row.triggers[2].on, On::ClassLevel);
    assert_eq!(
        row.class,
        Some(ClassRows {
            static_min: Vec::new(),
            trigger_min: vec![1, 2, 3],
            ability_req: vec![(0, 2), (0, 3)],
            rule_min: Vec::new(),
            repl_min: Vec::new(),
            cost_min: Vec::new(),
        })
    );
}

#[test]
fn level_trigger_in_the_wrong_level_refuses() {
    let st = Subtypes::default();
    // A "becomes level 3" trigger sitting in level 2's list.
    let c = class_card(vec![upkeep(), level_trigger(3), level_trigger(3)]);
    let r = compile_class(&c, &bars(), &st);
    assert_eq!(r.unwrap_err(), "engine:class level trigger");
}

#[test]
fn level_trigger_outside_a_class_refuses() {
    let st = Subtypes::default();
    let c = class_card(vec![level_trigger(2)]);
    assert_eq!(compile(&c, &st).unwrap_err(), "engine:class level trigger");
}
