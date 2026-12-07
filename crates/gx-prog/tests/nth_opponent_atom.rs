//! The `NTH_OPPONENT` atom (CR 115.1c): the candidate's controller is the
//! `value`th other seat in seat order, the ability's controller skipped.

gx_alloc::install!();

use gx_prog::filter::{Atom, Candidate, Filter, FilterCx, atom, cmp, sig, test};

fn passes(n: i16, you: u8, seat: Option<u8>) -> bool {
    let mut f = Filter::ANY;
    let kind = atom::NTH_OPPONENT;
    f.atoms[0] = Atom {
        kind,
        cmp: cmp::EQ,
        value: n,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    let sig = seat.map_or(0, |s| 1u128 << (sig::CTL + u32::from(s)));
    let cx = FilterCx {
        controller: you,
        ..FilterCx::EMPTY
    };
    test(
        &f.with_reads(),
        &Candidate {
            sig,
            ..Candidate::default()
        },
        &cx,
    )
}

#[test]
fn the_nth_opponent_skips_the_controller() {
    for you in 0..4u8 {
        let others: Vec<u8> = (0..4).filter(|&s| s != you).collect();
        for n in 0..4i16 {
            for seat in 0..4u8 {
                let want = others.get(n as usize) == Some(&seat);
                assert_eq!(
                    passes(n, you, Some(seat)),
                    want,
                    "you {you} n {n} seat {seat}"
                );
            }
            assert!(!passes(n, you, None), "no controller is no opponent's");
        }
    }
}
