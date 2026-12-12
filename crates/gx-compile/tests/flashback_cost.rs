//! A flashback cost with a life payment beside the mana (#2913 slice C, CR
//! 702.34a, 118.3): one FLASHBACK record, the mana in `pips` and the life as
//! its one leg, and the colour of the mana part.

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::value::Value;
use gx_prog::casting::flag;
use gx_prog::spell::leg;

fn row(parts: Vec<CostPart>) -> Result<Rows, String> {
    let mut rows = Rows::default();
    let x = Casting::Flashback(FlashCost::Cost(Box::new(Cost { parts })));
    casting::row(&x, &Subtypes::default(), &mut rows).map(|()| rows)
}

fn mana() -> CostPart {
    CostPart::Mana(ManaCost {
        pips: [0, 0, 0, 1, 0, 0],
        generic: 2,
        ..Default::default()
    })
}

#[test]
fn a_flashback_with_life_is_one_record_with_a_life_leg() {
    let rows = row(vec![mana(), CostPart::PayLife(Value::Fixed(3))]).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert_eq!(r.flags, flag::FLASHBACK);
    assert!(r.flashback() && !r.alternative());
    assert_eq!(r.pips, [0, 0, 0, 1, 0, 0, 0, 2]);
    assert_eq!((r.alt.kind, r.alt.n), (leg::LIFE, 3));
}

#[test]
fn a_flashback_cost_without_a_life_leg_is_refused() {
    let sac = CostPart::PayLife(Value::Fixed(0));
    assert!(row(vec![mana(), sac]).is_err());
}
