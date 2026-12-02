//! Ward codes carry the whole cost: a compact form, else an index into the
//! program's ward table (CR 702.21a).

gx_alloc::install!();

use gx_core::trigger::keyword::{encode_ward, is_ward, ward_pips};
use gx_prog::spell::{GENERIC, Pips};
use gx_view::ce::part::{Face, Program};

const W: usize = 0;
const U: usize = 1;

struct Table;

fn cost(lanes: &[(usize, u8)]) -> Pips {
    let mut p = [0u8; 8];
    for &(i, n) in lanes {
        p[i] = n;
    }
    p
}

fn uu() -> Pips {
    cost(&[(U, 2)])
}

fn wu() -> Pips {
    cost(&[(W, 1), (U, 1)])
}

impl Program for Table {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn ward_costs(&self) -> &[Pips] {
        const T: [Pips; 2] = [[0, 2, 0, 0, 0, 0, 0, 0], [1, 1, 0, 0, 0, 0, 0, 0]];
        &T
    }
}

#[test]
fn every_representable_cost_round_trips() {
    let prog = Table;
    for c in [
        cost(&[(GENERIC, 2)]),
        cost(&[(U, 1)]),
        cost(&[(GENERIC, 2), (U, 1)]),
        cost(&[(GENERIC, 15)]),
        uu(),
        wu(),
    ] {
        let code = encode_ward(&prog, c).expect("representable");
        assert!(is_ward(code));
        assert_eq!(ward_pips(&prog, code), c);
    }
}

#[test]
fn a_cost_in_neither_form_is_refused() {
    let prog = Table;
    assert_eq!(encode_ward(&prog, cost(&[(GENERIC, 16)])), None);
    assert_eq!(encode_ward(&prog, cost(&[(U, 3)])), None);
    assert_eq!(
        encode_ward(&prog, cost(&[(W, 1), (U, 1), (GENERIC, 1)])),
        None
    );
}
