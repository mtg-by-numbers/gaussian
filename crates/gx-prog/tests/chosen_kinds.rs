//! The table of kept choices (`gx_prog::chosen`): a kind and its link name each
//! other, and a stored value is a choice only inside its question's range.

gx_alloc::install!();

use gx_prog::chosen::{FILTER, MARK_NONE, Marks, ON_STACK, ROWS, kind, link, of_link, one, row};

#[test]
fn a_kind_and_its_link_name_each_other() {
    for k in 1..=ROWS.len() as u8 {
        assert_eq!(of_link(link(k)), Some(k));
    }
    assert_eq!((row(kind::NONE), row(ROWS.len() as u8 + 1)), (None, None));
    let kinds = (0..=u16::MAX).filter(|&l| of_link(l).is_some());
    assert_eq!(kinds.count(), ROWS.len(), "a link id of no kind has one");
}

/// CR 800.4a, 105.1, 205.3m: no choice made, 0 as white and as no type.
#[test]
fn a_stored_value_is_read_by_its_question() {
    let m = Marks::EMPTY.with(kind::TYPE, 0).with(kind::COLOUR, 0);
    assert_eq!((m.ty(), m.col(), m.on_stack()), (0, Some(0), true));
    for k in 1..=ROWS.len() as u8 {
        assert_eq!(Marks::EMPTY.with(k, MARK_NONE), Marks::EMPTY);
    }
    assert_eq!(Marks::EMPTY.with(kind::COLOUR, 5), Marks::EMPTY);
    let word = Marks::EMPTY.with(kind::WORD, 1);
    assert_eq!((word.get(kind::WORD), word.on_stack()), (Some(1), false));
}

/// What a reader asks for, so its walk over the link rows can stop.
#[test]
fn a_reader_asks_for_the_kinds_it_compares() {
    let named = one(kind::TYPE) | one(kind::COLOUR) | one(kind::PLAYER) | one(kind::NAME);
    assert_eq!(FILTER, named | one(kind::CARD_TYPE) | one(kind::PARITY) | one(kind::OBJECT));
    for k in 1..=ROWS.len() as u8 {
        assert_eq!(row(k).unwrap().on_stack, ON_STACK & one(k) != 0);
    }
}

/// CR 607.2d, 109.4: the atom names the player the source chose and nobody when it chose none.
#[test]
fn an_object_of_the_chosen_player_is_matched_by_its_controller() {
    use gx_prog::filter::{self as f, Atom, Candidate, FilterCx, NO_CHOSEN_PLAYER, atom, cmp, sig};
    let mut of = f::Filter::ANY;
    of.atoms[0] = Atom { kind: atom::CHOSEN_PLAYER, cmp: cmp::EQ, value: 1, clauses: 0xff };
    of.atoms_n = 1;
    let of = of.with_reads();
    let theirs = Candidate { sig: 1 << (sig::CTL + 2), ..Candidate::default() };
    let hit = |seat| f::test(&of, &theirs, &FilterCx { chosen_player: seat, ..FilterCx::default() });
    assert!(hit(2));
    assert!(!hit(0) && !hit(NO_CHOSEN_PLAYER));
}
