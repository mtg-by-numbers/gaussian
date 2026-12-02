//! A spell's own reduction counted by total power compiles to one `PER_POWER`
//! reduction record whose `per_types` bit agrees with `gx_compile::layout::types`
//! (CR 601.2f, 118.7a).

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::layout::types;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

#[test]
fn reduce_by_power_compiles_to_a_per_power_reduction_record() {
    let mut rows = Rows::default();
    casting::row(
        &Casting::ReduceByPower(CardType::Creature),
        &Subtypes::default(),
        &mut rows,
    )
    .expect("reduce-by-power compiles");
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::REDUCE | flag::PER_POWER);
    assert!(r.reduces());
    assert!(r.per_power());
    assert!(r.counted());
    assert!(!r.per_type());
    let mut want_pips = [0u8; 8];
    want_pips[GENERIC] = 1;
    assert_eq!(r.pips, want_pips);
    assert_eq!(1u16 << type_bit(CardType::Creature), types::CREATURE);
    assert_eq!(r.per_types, types::CREATURE);
}
