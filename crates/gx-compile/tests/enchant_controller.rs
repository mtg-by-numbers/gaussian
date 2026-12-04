//! "Enchant creature you control", "enchant artifact an opponent controls"
//! (`Keyword::Enchant` with a controller, CR 702.5a, 303.4a): the Aura
//! compiles, its spell target carries the controller test, and the row
//! carries who must control its host (`Mech::enchant_controller`), which
//! the attachment check reads (CR 704.5m). A relation to a target player has
//! no host test and keeps `engine:enchant filter`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::{CardType, Relation};
use gx_ir::keyword::{Hosts, Keyword};
use gx_prog::filter::patch;
use gx_prog::spell::enchant;

const CREATURE: u16 = 1 << gx_compile::filter::type_bit(CardType::Creature);

fn aura(controller: Option<Relation>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".into()],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Keyword(Keyword::Enchant(Hosts {
            types: CREATURE,
            controller,
        }))],
        ..Card::default()
    }
}

#[test]
fn enchant_creature_you_control_compiles_with_its_host_test() {
    let row = layout::compile(&aura(Some(Relation::You)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant, CREATURE);
    assert_eq!(row.mech.enchant_controller, enchant::YOU);
    let t = &row.targets[0];
    assert_eq!(t.types, CREATURE);
    assert_eq!(t.filter.clauses[0].patch, patch::CTRL_EQ);
}

#[test]
fn enchant_a_creature_an_opponent_controls_compiles() {
    let row =
        layout::compile(&aura(Some(Relation::Opponent)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::OPPONENT);
    assert_eq!(row.targets[0].filter.clauses[0].patch, patch::CTRL_NE);
}

#[test]
fn enchant_creature_has_no_host_controller() {
    let row = layout::compile(&aura(None), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::ANY);
}

#[test]
fn enchant_a_target_players_creature_still_refuses() {
    assert_eq!(
        layout::compile(&aura(Some(Relation::TargetPlayer(0))), &Subtypes::default()).err(),
        Some("engine:enchant filter".to_owned())
    );
}
