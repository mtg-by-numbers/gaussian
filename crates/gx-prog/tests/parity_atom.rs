//! `filter::cmp::ODD` and `EVEN`: a number that is odd or even (CR 107.1), zero even and a power
//! below 0 by its size; the atom's value is not read.

gx_alloc::install!();

use gx_prog::filter::{Atom, Candidate, Filter, FilterCx, atom, cmp, test};

fn is(kind: u8, code: u8, value: i16, c: &Candidate) -> bool {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: code,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    test(&f.with_reads(), c, &FilterCx::default())
}

#[test]
fn a_mana_value_and_a_power_are_odd_or_even() {
    let armed = gx_alloc::check::arm();
    for value in [-1, 0, 1, 7] {
        for mana_value in 0..=17 {
            let c = Candidate {
                mana_value,
                ..Candidate::default()
            };
            let odd = mana_value % 2 == 1;
            assert_eq!(is(atom::MANA_VALUE, cmp::ODD, value, &c), odd);
            assert_eq!(is(atom::MANA_VALUE, cmp::EVEN, value, &c), !odd);
        }
        for power in -5..=5 {
            let c = Candidate {
                power,
                ..Candidate::default()
            };
            let odd = [-5, -3, -1, 1, 3, 5].contains(&power);
            assert_eq!(is(atom::POWER, cmp::ODD, value, &c), odd, "{power}");
            assert_eq!(is(atom::POWER, cmp::EVEN, value, &c), !odd, "{power}");
        }
    }
    drop(armed);
}
