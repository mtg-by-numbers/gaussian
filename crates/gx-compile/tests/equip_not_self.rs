//! The equip and fortify abilities (CR 702.6a, 702.67a): equip targets a
//! creature its controller controls, the Equipment itself when it is one
//! (CR 115.4; CR 301.5c stops the attaching at resolution, not the targeting),
//! so its target spec has no source exclusion. A Fortification can't be
//! attached to itself (CR 701.3b), so fortify's spec excludes the source.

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
        lights: 0,
        stickers: None,
        types: vec![gx_ir::filter::CardType::Artifact],
        supertypes: vec![],
        subtypes: vec![subtype.to_owned()],
        cost: None,
        pt: None,
        abilities: vec![],
        paragraphs: Vec::new(),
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
fn equip_target_includes_the_source() {
    assert_eq!(
        target_atoms(Keyword::Equip(ManaCost::default()), "Equipment"),
        vec![]
    );
}

#[test]
fn fortify_target_is_another_object() {
    assert_eq!(
        target_atoms(Keyword::Fortify(ManaCost::default()), "Fortification"),
        vec![(atom::SOURCE, cmp::NE, 1)]
    );
}
