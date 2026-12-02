//! Affinity for a card type compiles to one `PER_TYPE` reduction record whose
//! `per_types` bit agrees with `gx_compile::layout::types` (CR 702.41a, 702.41b).

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::layout::types;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

#[test]
fn affinity_compiles_to_a_per_type_reduction_record() {
    let mut rows = Rows::default();
    casting::row(
        &Casting::Affinity(CardType::Artifact),
        &Subtypes::default(),
        &mut rows,
    )
    .expect("affinity compiles");
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::REDUCE | flag::PER_TYPE);
    assert!(r.reduces());
    assert!(r.per_type());
    let mut want_pips = [0u8; 8];
    want_pips[GENERIC] = 1;
    assert_eq!(r.pips, want_pips);
    assert_eq!(1u16 << type_bit(CardType::Artifact), types::ARTIFACT);
    assert_eq!(r.per_types, types::ARTIFACT);
}

#[test]
fn two_affinity_abilities_compile_to_two_records() {
    let mut rows = Rows::default();
    let st = Subtypes::default();
    casting::row(&Casting::Affinity(CardType::Artifact), &st, &mut rows).unwrap();
    casting::row(&Casting::Affinity(CardType::Creature), &st, &mut rows).unwrap();
    assert_eq!(rows.records.len(), 2);
    assert_eq!(rows.records[0].per_types, types::ARTIFACT);
    assert_eq!(rows.records[1].per_types, types::CREATURE);
}
