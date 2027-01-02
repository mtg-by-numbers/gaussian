//! Mana abilities hold no set tail (`Activate` resolves in place, CR 605.3a,
//! 605.3b; D6): an activated mana ability whose routine uses a set register is
//! refused as `engine:set in a mana ability`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana, Recipient};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_ir::library::Library;

fn creatures_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn pump_team() -> Effect {
    Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        on: Recipient::Objects(creatures_you_control()),
    })
}

fn add_green() -> Effect {
    Effect::AddMana(vec![(Mana::G, 1)])
}

fn artifact_with(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

#[test]
fn a_mana_ability_with_a_set_effect_is_refused_by_name() {
    let card = artifact_with(vec![add_green(), pump_team()]);
    assert_eq!(
        compile(&card, &Subtypes::default()).unwrap_err(),
        "engine:set in a mana ability"
    );
}

#[test]
fn a_plain_mana_ability_still_compiles() {
    let card = artifact_with(vec![add_green()]);
    let row = compile(&card, &Subtypes::default()).expect("plain mana ability compiles");
    assert_eq!(row.abilities.len(), 1);
    assert!(row.abilities[0].mana);
    assert_eq!(row.abilities[0].regs >> 4, 0);
}

#[test]
fn a_non_mana_ability_with_a_set_effect_still_compiles() {
    let card = artifact_with(vec![pump_team()]);
    let row = compile(&card, &Subtypes::default()).expect("non-mana set ability compiles");
    assert_eq!(row.abilities.len(), 1);
    assert!(!row.abilities[0].mana);
    assert_ne!(row.abilities[0].regs >> 4, 0);
}

#[test]
fn an_ability_that_adds_mana_and_searches_is_no_mana_ability() {
    let search = Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: Filter::Any,
        max: 1,
        exact: false,
        into: 0,
    }));
    let card = artifact_with(vec![add_green(), search]);
    // CR 605.1a: an ability whose effect reads a library is not a mana ability.
    let row = compile(&card, &Subtypes::default()).unwrap();
    assert!(!row.abilities[0].mana);
}
