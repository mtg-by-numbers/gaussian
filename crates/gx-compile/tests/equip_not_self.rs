//! The equip and fortify abilities (CR 702.6a, 702.67a): an Equipment or
//! Fortification can't be attached to itself (CR 301.5c, 701.3b), so the
//! ability's target spec excludes the source ("another"), also when the
//! source is itself a creature or a land.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_compile::mech::keyword;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;
use gx_prog::filter::{atom, cmp};

fn card(subtype: &str) -> Card {
    Card {
        types: vec![gx_ir::filter::CardType::Artifact],
        supertypes: vec![],
        subtypes: vec![subtype.to_owned()],
        cost: None,
        pt: None,
        abilities: vec![],
    }
}

fn target_atoms(k: Keyword, subtype: &str) -> Vec<(u8, u8, i16)> {
    let mut row = Row::default();
    keyword(k, &card(subtype), &mut row, &Subtypes::default()).expect("lowers");
    let t = row.abilities[0].targets[0].filter;
    t.atoms[..usize::from(t.atoms_n)]
        .iter()
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

#[test]
fn equip_target_is_another_object() {
    let want = vec![(atom::SOURCE, cmp::NE, 1)];
    assert_eq!(
        target_atoms(Keyword::Equip(ManaCost::default()), "Equipment"),
        want
    );
    assert_eq!(
        target_atoms(Keyword::Fortify(ManaCost::default()), "Fortification"),
        want
    );
}
