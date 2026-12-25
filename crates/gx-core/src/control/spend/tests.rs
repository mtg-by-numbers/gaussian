//! How far the walk over the ways to pay goes (CR 118.3a, 601.2h).

use super::*;

/// A payment of `typed` units of each of the first types and of `generic` more, from a pool of
/// `kinds` kinds of mana with `each` units: the six types, then the same from a snow source.
fn payment(typed: &[u8], generic: u16, (kinds, each): (usize, u8)) -> Due {
    let mut cells = [0u32; unit::CELLS];
    for (i, c) in cells.iter_mut().enumerate().take(kinds) {
        let ty = (i % unit::TYPES) as u8;
        let snow = if i < unit::TYPES { 0 } else { unit::SNOW };
        *c = unit::word(unit::key(0, ty, unit::GENERIC | snow), each);
    }
    let mut total = WidePips {
        typed: [0; 7],
        generic,
    };
    for (t, &n) in total.typed.iter_mut().zip(typed) {
        *t = n;
    }
    Due {
        cells,
        total,
        admit: 0,
    }
}

/// Every taking there is, and how many of them pay, without a bound.
fn all(d: &Due) -> (usize, usize) {
    let (mut tried, mut ways) = (0, 0);
    d.takings(&mut |w| {
        tried += 1;
        ways += usize::from(d.pays(w));
        true
    });
    (tried, ways)
}

/// `{W}{W}{U}{U}{B}{B}{R}{R}` from 2 units each of 12 kinds: tens of thousands of takings and 81 ways. The
/// walk ends after [`TRIES`], and nothing is asked.
#[test]
fn a_coloured_total_against_many_kinds_is_given_up_after_the_bound() {
    let d = payment(&[2, 2, 2, 2], 0, (12, 2));
    let (tried, ways) = all(&d);
    assert!(tried > 6 * TRIES, "{tried}");
    assert_eq!(ways, 81);
    assert_eq!(d.look().0, TRIES + 1);
    assert!(!d.open());
}

/// `{8}` from the same pool has more ways than a list holds: the walk ends one past it.
#[test]
fn more_ways_than_a_list_holds_are_not_counted_to_the_end() {
    let d = payment(&[], 8, (12, 2));
    assert_eq!(d.look(), (LIST + 1, LIST + 1));
    assert!(!d.open());
}

/// `{2}{W}{U}` from 2 units each of 10 kinds is walked to its end, and asked.
#[test]
fn a_common_cost_against_many_kinds_is_asked() {
    let d = payment(&[1, 1], 2, (10, 2));
    let (tried, ways) = d.look();
    assert_eq!((tried, ways), all(&d));
    assert!(tried <= TRIES && ways > 1, "{tried} {ways}");
    assert!(d.open());
}
