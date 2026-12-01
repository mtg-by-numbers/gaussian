//! The casting rows (`gx_compile::casting`): a flashback permission at the
//! card's own cost compiles to one record; every other way to cast is refused
//! by name until the engine takes it (CR 702.34a, 601.2f).

gx_alloc::install!();

use gx_compile::casting::{self, Rows, TOTAL_HOOK};
use gx_compile::filter::Subtypes;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::effect::Mana;
use gx_prog::casting::flag;

fn row(x: &Casting) -> Result<Rows, String> {
    let mut rows = Rows::default();
    casting::row(x, &Subtypes::default(), &mut rows).map(|()| rows)
}

#[test]
fn a_flashback_at_the_printed_cost_is_one_record() {
    let rows = row(&Casting::Flashback(FlashCost::Printed)).unwrap();
    assert_eq!(rows.records.len(), 1);
    assert_eq!(rows.records[0].flags, flag::FLASHBACK | flag::PRINTED);
    assert!(rows.records[0].flashback());
}

#[test]
fn a_flashback_at_a_written_cost_waits_for_the_total_hook() {
    let x = Casting::Flashback(FlashCost::Mana(vec![(None, 3), (Some(Mana::R), 1)]));
    let hook = std::hint::black_box(TOTAL_HOOK);
    match row(&x) {
        Err(e) => {
            assert!(!hook);
            assert_eq!(e, "engine:flashback cost");
        }
        Ok(rows) => {
            assert!(hook);
            let r = rows.records[0];
            assert_eq!(r.pips, [0, 0, 0, 1, 0, 0, 0, 3]);
            assert_eq!(r.flags, flag::FLASHBACK);
        }
    }
}

#[test]
fn a_reduction_and_an_additional_cost_are_records() {
    let r = row(&Casting::ReduceSelf(vec![(None, 2)])).unwrap();
    assert_eq!(r.records[0].flags, flag::REDUCE);
    assert_eq!(r.records[0].pips, [0, 0, 0, 0, 0, 0, 0, 2]);
    let a = row(&Casting::AdditionalMana(vec![(Some(Mana::R), 1)])).unwrap();
    assert_eq!(a.records[0].flags, flag::ADDITIONAL);
    assert_eq!(a.records[0].pips, [0, 0, 0, 1, 0, 0, 0, 0]);
}

#[test]
fn a_fourth_record_is_a_counted_refusal() {
    let mut rows = Rows::default();
    let x = Casting::Flashback(FlashCost::Printed);
    let st = Subtypes::default();
    for _ in 0..3 {
        casting::row(&x, &st, &mut rows).unwrap();
    }
    assert_eq!(
        casting::row(&x, &st, &mut rows).err().as_deref(),
        Some("engine:casting records")
    );
}
