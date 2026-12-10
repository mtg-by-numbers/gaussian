//! A changeling is every creature type (CR 702.73a, 205.3m): a subtype-set
//! atom sees one id of its run that is a creature type.

gx_alloc::install!();

use gx_prog::filter::{
    self as pf, ALL_CREATURE_SUBTYPE, Atom, Candidate, Filter, FilterCx, atom, cmp,
};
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
    let none = filter_subtypes(&NoProgram, [0; 8], false, &f);
    assert_eq!(none, [0; 8]);
    let got = filter_subtypes(&NoProgram, [0; 8], true, &f);
    assert!(got.contains(&4), "{got:?}");
    assert_eq!(got.iter().filter(|&&i| i != 0).count(), 1);
}

#[test]
fn changeling_matches_chosen_type_atom() {
    let make = |cmp_code: u8| {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::CHOSEN_TYPE,
            cmp: cmp_code,
            value: 1,
            clauses: 0xff,
        };
        f.atoms_n = 1;
        f.with_reads()
    };
    let eq = make(cmp::EQ);
    let ne = make(cmp::NE);

    let got = filter_subtypes(&NoProgram, [0; 8], true, &eq);
    assert!(got.contains(&ALL_CREATURE_SUBTYPE), "{got:?}");

    let cand = Candidate {
        subtypes: got,
        ..Candidate::default()
    };
    let chosen = FilterCx {
        chosen_type: 42,
        ..FilterCx::EMPTY
    };
    assert!(pf::test(&eq, &cand, &chosen));
    assert!(!pf::test(&ne, &cand, &chosen));

    // No chosen type: EQ is false, NE is true even for a changeling (CR 607.2).
    assert!(!pf::test(&eq, &cand, &FilterCx::EMPTY));
    assert!(pf::test(&ne, &cand, &FilterCx::EMPTY));
}
