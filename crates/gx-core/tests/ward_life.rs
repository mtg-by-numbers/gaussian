//! "Ward - pay N life" codes (CR 702.21a, 119.4): the code carries N in its low
//! byte, it holds no mana, and its payment is one `leg::LIFE` leg of N life.

gx_alloc::install!();

use gx_core::trigger::keyword::{
    WARD_BASE, WARD_LIFE_BASE, is_ward, ward_cost_ability, ward_life_n, ward_pips,
};
use gx_prog::filter::Filter;
use gx_prog::spell::{GENERIC, leg};
use gx_view::ce::part::{Face, Program};

/// A program with no ward table: a life ward needs none.
struct NoTable;

impl Program for NoTable {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

/// CR 702.21a: a life ward code carries N (1 to 15) in its low byte, is a ward
/// code to [`is_ward`], and answers no mana pips.
#[test]
fn a_life_ward_code_round_trips() {
    let prog = NoTable;
    for n in 1..=15u8 {
        let code = WARD_LIFE_BASE | u16::from(n);
        assert!(is_ward(code), "{code:#x} is a ward code");
        assert_eq!(ward_life_n(code), n, "{code:#x} carries {n}");
        assert_eq!(ward_pips(&prog, code), [0; 8], "a life ward holds no mana");
    }
    assert!(
        is_ward(WARD_BASE | u16::from(2u8)),
        "the mana base stays ward"
    );
    assert_eq!(
        ward_life_n(WARD_BASE | u16::from(2u8)),
        0,
        "no N in a mana code"
    );
    assert!(!is_ward(0), "0 is no ward code");
}

/// CR 119.4: paying a life ward is one `leg::LIFE` leg of N life, and a mana
/// ward keeps its pips and no legs.
#[test]
fn a_life_ward_pays_one_life_leg() {
    let prog = NoTable;
    let ab = ward_cost_ability(&prog, WARD_LIFE_BASE | 2).expect("a ward code");
    assert_eq!(ab.cost, [0; 8]);
    assert_eq!(ab.costs.len(), 1, "one leg");
    assert_eq!(ab.costs[0].kind, leg::LIFE);
    assert_eq!(ab.costs[0].n, 2, "two life");
    assert_eq!(ab.costs[0].filter, Filter::ANY);

    let mana = ward_cost_ability(&prog, WARD_BASE | u16::from(2u8)).expect("a ward code");
    assert!(mana.costs.is_empty(), "a mana ward pays pips, not a leg");
    assert_eq!(mana.cost[GENERIC], 2);

    assert!(
        ward_cost_ability(&prog, 0x0100).is_none(),
        "not a ward code"
    );
}
