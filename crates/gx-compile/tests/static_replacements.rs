//! Compilation of battlefield replacement and prevention definitions
//! (`gx_compile::replace`, CR 614.1, 614.1a, 615.1): the two `gx_ir` variants
//! become the `ReplDef` row codes `gx-view::repl_index` reads, in printed
//! order, and a card with none carries an empty list.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::replace::{ReplDef, class, filter, flags, kind, qual, routine};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::filter::CardType;

fn row(abilities: Vec<Ability>) -> Vec<ReplDef> {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    };
    compile(&card, &Subtypes::default())
        .expect("the card compiles")
        .repl
}

/// CR 615.1, 510.2: "prevent all combat damage that would be dealt to this
/// permanent" is one prevention row, combat damage only, affected the source.
#[test]
fn prevent_combat_damage_to_self_compiles() {
    assert_eq!(
        row(vec![Ability::Replacement(Repl::PreventCombatDamageToSelf)]),
        vec![ReplDef {
            kind: kind::DAMAGE_DEALT,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        }]
    );
}

/// CR 614.1a: "if you would gain life, you gain that much plus N instead" is
/// one modified-amount row, affected the source's controller.
#[test]
fn gain_life_plus_compiles() {
    assert_eq!(
        row(vec![Ability::Replacement(Repl::GainLifePlus(1))]),
        vec![ReplDef {
            kind: kind::GAIN_LIFE,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 1),
            affected: filter::YOU,
            source: filter::ANY,
        }]
    );
    assert_eq!(
        row(vec![Ability::Replacement(Repl::GainLifePlus(3))])[0].routine,
        routine::code(routine::ADD, 3)
    );
}

/// A face keeps its definitions in printed order and a face with none keeps
/// an empty list.
#[test]
fn definitions_keep_print_order() {
    let defs = row(vec![
        Ability::Replacement(Repl::GainLifePlus(2)),
        Ability::Keyword(gx_ir::keyword::Keyword::Flying),
        Ability::Replacement(Repl::PreventCombatDamageToSelf),
    ]);
    assert_eq!(defs.len(), 2);
    assert_eq!(defs[0].kind, kind::GAIN_LIFE);
    assert_eq!(defs[1].kind, kind::DAMAGE_DEALT);
    assert!(row(Vec::new()).is_empty());
    assert_eq!(routine::code(routine::ADD, 0xFFF), 0x4FFF);
}
