// card-data: none (hand-built rows only; uses gx_bench::real::statics::Statics)
//! The real-card program's counted-size characteristic-defining statics
//! (D-M2, CR 604.3, 604.3a, 613.4a): a compiled `Op::SetPtCount` part is a
//! layer-7a `ce::part::Op::SetPtCount` with `cda` set and its `(p, t)` pair
//! one and one, and a static that holds one works in every zone
//! (`zone_bit::ALL`), unlike every other static, which is the battlefield's
//! (CR 604.2). Hand-built rows only: no card release needed.

gx_alloc::install!();

use gx_bench::real::statics::Statics;
use gx_compile::layout::Row;
use gx_compile::statics::{Op as COp, PartRow, Scope, StaticRow};
use gx_view::ce::part::{Op, Rel, layer, zone_bit};

/// One card whose one static is `parts`.
fn row(parts: Vec<PartRow>) -> Row {
    Row {
        statics: vec![StaticRow {
            parts,
            ..StaticRow::default()
        }],
        ..Row::default()
    }
}

/// A part over its own source.
fn own(op: COp) -> PartRow {
    PartRow {
        ext: 0,
        op,
        scope: Scope {
            self_only: true,
            ..Scope::default()
        },
    }
}

#[test]
fn a_counted_size_part_is_a_layer_seven_a_cda() {
    let arg = 1 | (1 << 16) | (7 << 32);
    let rows = [row(vec![own(COp::SetPtCount(arg))])];
    let statics = Statics::of(&rows).expect("the rows fit the routine ids");
    let part = statics
        .part(statics.of_card(1)[0].routine, 0)
        .expect("part 0 of card 1's static");
    assert_eq!(part.layer, layer::L7A);
    assert_eq!(part.op, Op::SetPtCount);
    assert_eq!(part.arg, arg);
    assert_eq!((part.p, part.t), (1, 1));
    assert!(
        part.cda,
        "CR 604.3: a counted base size is characteristic-defining"
    );
    assert!(part.filter.self_only);
    assert_eq!(part.filter.ctl, Rel::Any);
}

#[test]
fn a_counted_size_static_works_in_every_zone() {
    let counted = [row(vec![own(COp::SetPtCount(1 << 18))])];
    let statics = Statics::of(&counted).expect("the rows fit the routine ids");
    let s = statics.of_card(1)[0];
    assert_eq!(
        s.zones,
        zone_bit::ALL,
        "CR 604.3: a CDA works in every zone"
    );
    // CR 604.2: every other static is the battlefield's.
    let other = [row(vec![own(COp::RemoveAll)])];
    let statics = Statics::of(&other).expect("the rows fit the routine ids");
    assert_eq!(statics.of_card(1)[0].zones, 0);
}
