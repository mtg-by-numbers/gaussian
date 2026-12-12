//! `Filter::only_zone`: whether the compiled clauses, not the card, let only
//! one zone's objects pass (CR 109.2, 400.1).

use gx_prog::filter::{Candidate, Clause, Filter, FilterCx, sig, test};

const BATTLEFIELD: u8 = 4;
const GRAVEYARD: u8 = 8;

fn of(clauses: &[(u8, u8)]) -> Filter {
    let mut f = Filter::ANY;
    for (c, &(mask, want)) in f.clauses.iter_mut().zip(clauses) {
        *c = Clause {
            mask: u128::from(mask) << sig::ZONE,
            want: u128::from(want) << sig::ZONE,
            ..Clause::default()
        };
    }
    f.n = clauses.len() as u8;
    f
}

/// Every filter of up to two clauses over two zones' bits: `only_zone` is
/// true only when no object of another zone passes, and never for a filter
/// with no clause.
#[test]
fn only_the_named_zone_can_pass() {
    let pairs: Vec<(u8, u8)> = [0, BATTLEFIELD, GRAVEYARD, BATTLEFIELD | GRAVEYARD]
        .iter()
        .flat_map(|&m| (0..16).filter(move |w| w & !m == 0).map(move |w| (m, w)))
        .collect();
    let passes = |f: &Filter, zone: u8| {
        let c = Candidate {
            sig: u128::from(zone) << sig::ZONE,
            ..Candidate::default()
        };
        test(f, &c, &FilterCx::EMPTY)
    };
    let mut named = 0;
    for &a in &pairs {
        for &b in &pairs {
            for f in [of(&[a]), of(&[a, b])] {
                if f.only_zone(BATTLEFIELD) {
                    named += 1;
                    for bit in (0..7).map(|k| 1u8 << k).filter(|&b| b != BATTLEFIELD) {
                        assert!(!passes(&f, bit), "{a:?} {b:?} passes zone bit {bit}");
                    }
                }
            }
        }
    }
    assert!(named > 0);
    assert!(of(&[(BATTLEFIELD, BATTLEFIELD)]).only_zone(BATTLEFIELD));
    assert!(!of(&[(GRAVEYARD, GRAVEYARD)]).only_zone(BATTLEFIELD));
    assert!(!of(&[(BATTLEFIELD, 0)]).only_zone(BATTLEFIELD), "not on it");
    assert!(
        !of(&[(BATTLEFIELD, BATTLEFIELD), (GRAVEYARD, GRAVEYARD)]).only_zone(BATTLEFIELD),
        "on it, or in a graveyard"
    );
    assert!(!Filter::ANY.only_zone(BATTLEFIELD));
}
