//! Tests of what a question reads from a graveyard cost (CR 108.2, 601.2a, 702.138a).

use super::*;

const CARD: u128 = 1 << (sig::STATUS + is::CARD);

/// A filter of one clause that looks at `mask` and wants `want`.
fn of(mask: u128, want: u128) -> Filter {
    let mut f = Filter {
        n: 1,
        ..Filter::ANY
    };
    f.clauses[0] = Clause {
        mask,
        want,
        patch: patch::NONE,
    };
    f
}

/// `f`, for objects other than the source.
fn other(mut f: Filter) -> Filter {
    f.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::NE,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f
}

#[test]
fn a_card_is_any_card_and_not_a_card_is_none() {
    for cast in [false, true] {
        assert!(any_card(&Filter::ANY, cast));
        assert!(any_card(&of(CARD, CARD), cast));
        // "Not a card", a kind of card, and a card of no such kind.
        assert!(!any_card(&of(CARD, 0), cast));
        assert!(!any_card(&of(CARD | 1, CARD | 1), cast));
        assert!(!any_card(&of(CARD | 1, CARD), cast));
    }
}

#[test]
fn another_card_is_any_card_for_a_spell_only() {
    let f = other(of(CARD, CARD));
    assert!(any_card(&f, true) && !any_card(&f, false));
    let mut me = f;
    me.atoms[0].cmp = cmp::EQ;
    assert!(!any_card(&me, true));
}
