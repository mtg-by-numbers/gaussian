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
use gx_compile::layout::types::CREATURE;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::{CardType, Relation};
use gx_ir::keyword::{Hosts, Keyword};
use gx_prog::filter::patch;
use gx_prog::spell::enchant;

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

fn player_aura(r: Option<Relation>) -> Card {
    Card {
        abilities: vec![Ability::Keyword(Keyword::EnchantPlayer(r))],
        ..aura(None)
    }
}

/// CR 702.5d, 303.4a: "enchant player" is an Aura whose one spell target is any
/// player and which may be attached only to a player.
#[test]
fn enchant_player_targets_any_player_and_marks_the_row() {
    let row = layout::compile(&player_aura(None), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant, 0x8000, "ENCHANT_PLAYER");
    assert_eq!(row.mech.enchant_controller, enchant::ANY);
    let [t] = row.targets.as_slice() else {
        panic!("one target");
    };
    assert!(t.players);
    assert_eq!(t.zones, 0, "a player-only target names no zone");
    assert_eq!(t.types & gx_prog::spell::Target::OPPONENTS, 0);
}

/// CR 303.4a: "enchant opponent" may not target its own controller.
#[test]
fn enchant_opponent_targets_only_opponents() {
    let row = layout::compile(&player_aura(Some(Relation::Opponent)), &Subtypes::default())
        .expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::OPPONENT);
    assert_ne!(row.targets[0].types & gx_prog::spell::Target::OPPONENTS, 0);
    assert_eq!(row.targets[0].seats(0b1111, 1), 0b1101);
}

#[test]
fn enchant_player_on_a_non_aura_refuses() {
    let mut c = player_aura(None);
    c.subtypes.clear();
    assert_eq!(
        layout::compile(&c, &Subtypes::default()).err(),
        Some("engine:enchant filter".to_owned())
    );
}
