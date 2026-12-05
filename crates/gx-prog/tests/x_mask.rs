//! `pf::x_mask`: the X values 0 to 63 that leave a candidate passing a filter
//! (CR 107.3a, 601.2b; castability judges a target before X is announced).
//! Every comparison is checked against [`test`] run once per X, so the mask
//! and the per-X test cannot disagree. Invented filters only.

gx_alloc::install!();

use gx_prog::filter::{
    Atom, Candidate, Clause, Filter, FilterCx, atom, cmp, sig, test, x_mask, x_mask_from,
};

const LAND: u128 = 1 << 8;
const CREATURE: u128 = 1 << 1;

fn atom_with(kind: u8, code: u8, value: i16, clauses: u8) -> Atom {
    Atom {
        kind,
        cmp: code | cmp::X,
        value,
        clauses,
    }
}

/// `mana value code X + k` over every clause.
fn mv(code: u8, k: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = atom_with(atom::MANA_VALUE, code, k, 0xff);
    f.atoms_n = 1;
    f.with_reads()
}

fn cand(mana_value: u8) -> Candidate {
    Candidate {
        mana_value,
        ..Candidate::default()
    }
}

fn at(f: &Filter, c: &Candidate, x: i16) -> bool {
    test(
        f,
        c,
        &FilterCx {
            x,
            ..FilterCx::default()
        },
    )
}

const CODES: [u8; 6] = [cmp::EQ, cmp::NE, cmp::LT, cmp::LE, cmp::GT, cmp::GE];

/// CR 107.3a: each comparison, with constants either side of zero and past
/// the window, agrees with the filter run at every X of the window.
#[test]
fn every_comparison_agrees_with_the_test_at_each_x() {
    let armed = gx_alloc::check::arm();
    for code in CODES {
        for k in [-70, -5, -1, 0, 1, 5, 63, 64, 70] {
            for v in [0u8, 1, 2, 5, 31, 62, 63, 64, 65, 100] {
                let f = mv(code, k);
                let c = cand(v);
                let want = (0..64).fold(0u64, |m, x| m | u64::from(at(&f, &c, x)) << x);
                assert_eq!(x_mask(&f, &c, &FilterCx::default()), want, "{code} {k} {v}");
                // The next window, from X = 64.
                let want = (0..64).fold(0u64, |m, j| m | u64::from(at(&f, &c, 64 + j)) << j);
                assert_eq!(
                    x_mask_from(&f, &c, &FilterCx::default(), 64),
                    want,
                    "{code} {k} {v} from 64"
                );
            }
        }
    }
    drop(armed);
}

/// CR 107.3a: `Eq` sets one bit, `Le`/`Lt` the bits from a bound up, `Ge`/`Gt`
/// the bits up to it, `Ne` all but one (mana value 5 against X).
#[test]
fn the_shapes_of_each_comparison() {
    let c = cand(5);
    let m = |code| x_mask(&mv(code, 0), &c, &FilterCx::default());
    assert_eq!(m(cmp::EQ), 1 << 5);
    assert_eq!(m(cmp::NE), !(1u64 << 5));
    // 5 <= X, 5 < X.
    assert_eq!(m(cmp::LE), !0u64 << 5);
    assert_eq!(m(cmp::LT), !0u64 << 6);
    // 5 >= X, 5 > X.
    assert_eq!(m(cmp::GE), (1 << 6) - 1);
    assert_eq!(m(cmp::GT), (1 << 5) - 1);
}

/// A constant that puts the bound below zero or past 63 saturates, never wraps.
#[test]
fn bounds_outside_the_window_saturate() {
    let f = mv(cmp::EQ, 0);
    assert_eq!(x_mask(&f, &cand(64), &FilterCx::default()), 0);
    assert_eq!(x_mask_from(&f, &cand(64), &FilterCx::default(), 64), 1);
    assert_eq!(x_mask(&mv(cmp::EQ, 3), &cand(1), &FilterCx::default()), 0);
    assert_eq!(
        x_mask(&mv(cmp::LE, 100), &cand(1), &FilterCx::default()),
        !0
    );
    assert_eq!(
        x_mask(&mv(cmp::GE, -100), &cand(1), &FilterCx::default()),
        !0
    );
    assert_eq!(x_mask(&mv(cmp::GE, 100), &cand(1), &FilterCx::default()), 0);
}

/// A non-X atom that fails empties the mask; one that holds leaves it.
#[test]
fn a_failing_plain_atom_empties_the_mask() {
    let mut f = mv(cmp::LE, 0);
    f.atoms[1] = Atom {
        kind: atom::POWER,
        cmp: cmp::GE,
        value: 3,
        clauses: 0xff,
    };
    f.atoms_n = 2;
    let f = f.with_reads();
    let strong = Candidate {
        mana_value: 2,
        power: 3,
        ..Candidate::default()
    };
    let weak = Candidate { power: 2, ..strong };
    assert_eq!(x_mask(&f, &strong, &FilterCx::default()), !0u64 << 2);
    assert_eq!(x_mask(&f, &weak, &FilterCx::default()), 0);
}

/// Clauses OR: a candidate that fits one clause gets that clause's mask, one
/// that fits two gets their union, one that fits none gets nothing.
#[test]
fn clauses_or_their_masks() {
    let mut f = Filter::ANY;
    let types = |t| Clause {
        mask: 0xffff,
        want: t,
        patch: 0,
    };
    f.clauses[0] = types(LAND);
    f.clauses[1] = types(CREATURE);
    f.clauses[2] = types(LAND | CREATURE);
    f.n = 3;
    f.atoms[0] = atom_with(atom::MANA_VALUE, cmp::EQ, 0, 0b001);
    f.atoms[1] = atom_with(atom::MANA_VALUE, cmp::LE, 0, 0b010);
    f.atoms[2] = atom_with(atom::MANA_VALUE, cmp::GE, 0, 0b100);
    f.atoms_n = 3;
    let f = f.with_reads();
    let c = |sig, mana_value| Candidate {
        sig,
        mana_value,
        ..Candidate::default()
    };
    let cx = FilterCx::default();
    assert_eq!(x_mask(&f, &c(LAND, 4), &cx), 1 << 4);
    assert_eq!(x_mask(&f, &c(CREATURE, 4), &cx), !0u64 << 4);
    assert_eq!(x_mask(&f, &c(LAND | CREATURE, 4), &cx), (1 << 5) - 1);
    assert_eq!(x_mask(&f, &c(1 << sig::ZONE, 4), &cx), 0);
    for x in 0..64 {
        let bit = |c: &Candidate| u64::from(at(&f, c, x)) << x;
        for cc in [c(LAND, 4), c(CREATURE, 4), c(LAND | CREATURE, 4)] {
            assert_eq!(x_mask(&f, &cc, &cx) >> x & 1, bit(&cc) >> x);
        }
    }
}

/// A filter with no X atom passes every X or none, by the plain test.
#[test]
fn a_filter_without_x_is_all_or_nothing() {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::MANA_VALUE,
        cmp: cmp::LE,
        value: 3,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    let f = f.with_reads();
    assert_eq!(x_mask(&f, &cand(3), &FilterCx::default()), !0);
    assert_eq!(x_mask(&f, &cand(4), &FilterCx::default()), 0);
}
