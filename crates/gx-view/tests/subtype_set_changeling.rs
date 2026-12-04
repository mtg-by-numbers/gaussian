//! A changeling is every creature type (CR 702.73a, 205.3m): a subtype-set
//! atom sees one id of its run that is a creature type.

gx_alloc::install!();

use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_view::ce::part::NoProgram;
use gx_view::chars::filter_subtypes;

#[test]
fn changeling_gains_an_id_of_the_run() {
    let mut f = Filter::ANY;
    let v = f.push_subs(&[4, 8, 6]).expect("fits");
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE_IN,
        cmp: cmp::EQ,
        value: v,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    let f = f.with_reads();
    let none = filter_subtypes(&NoProgram, [0; 4], false, &f);
    assert_eq!(none, [0; 4]);
    let got = filter_subtypes(&NoProgram, [0; 4], true, &f);
    assert!(got.contains(&4), "{got:?}");
    assert_eq!(got.iter().filter(|&&i| i != 0).count(), 1);
}
