//! What `mlp/2` adds to `mlp/1`'s graph: a card's row in a table, the row
//! added to a layer's sums, and the bytes of a table.

gx_alloc::install!();

use gx_infer::mlp::Table;
use gx_infer::mlp::dims::{Dims, card_row, option_row};

#[test]
fn rows_come_from_the_key() {
    assert_eq!([0, -3].map(|k| card_row(k, 64)), [None, None]);
    assert_eq!((card_row(70, 64), card_row(70, 0)), (Some(6), None));
    let verb = (0x40, 0, 0, 0);
    assert_eq!(option_row(0, verb, 64), None);
    assert_eq!(option_row(9, verb, 0), None);
    let rows: std::collections::BTreeSet<_> = (0..4u8)
        .flat_map(|a| [(0x40, a, 0, 0), (0x30, 0, a, 0), (0x31, 0, 0, a)])
        .map(|v| option_row(9, v, 1 << 20))
        .collect();
    assert_eq!(rows.len(), 12, "each ability, face and mode has its row");
}

#[test]
fn a_row_is_added_at_the_tables_multiplier() {
    let b = Table::bytes(&[1, -2, 3, 127, 0, -127], 5);
    let t = Table::read(&b, 3, 2).expect("a table");
    assert_eq!((t.rows(), t.mult()), (3, 5));
    let mut acc = [10, 10];
    t.add(Some(1), &mut acc);
    assert_eq!(acc, [25, 645]);
    for none in [None, Some(3)] {
        t.add(none, &mut acc);
    }
    assert_eq!(acc, [25, 645], "no row, and a row past the table");
    assert!(Table::read(&b, 2, 2).is_err(), "another shape");
    assert!(Table::read(&Table::bytes(&[0; 4], 0), 2, 2).is_err());
    assert_eq!(Table::default().rows(), 0);
    let d = Dims {
        cards: 64,
        opts: 16,
        ..Dims::V1
    };
    assert_eq!((d.keyed(), d.schema().name, d.front()), (true, "rows/4", 4));
    let v1 = Dims::V1;
    assert_eq!((v1.keyed(), v1.schema().name, v1.front()), (false, "rows/2", 1));
    assert_eq!((v1.params(), d.params()), (39_778, 39_778 + 64 * 32 + 16 * 64));
}
