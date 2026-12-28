//! `gx_ir::enter::Entry::copy` compiles to the entry row's copy test (CR 614.1c, 614.12, 707.2):
//! a count test whose filter names the permanents it may copy, and whether it enters tapped as a
//! copy (CR 614.1d). A second copy entry on one face refuses.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_ir::enter::{CopyEntry, Entry};
use gx_ir::filter::{CardType, Filter, Zone};
use gx_ir::keyword::Keyword;
use gx_prog::spell::cond;

fn entry(tapped: bool) -> Entry {
    Entry {
        copy: Some(CopyEntry {
            filter: Filter::Type(CardType::Creature),
            tapped,
            except: Default::default(),
            until_end_of_turn: false,
        }),
        ..Entry::default()
    }
}

#[test]
fn a_copy_entry_is_the_programs_copy_test() {
    let st = Subtypes::default();
    for tapped in [false, true] {
        let mut rows = Rows::default();
        row(&entry(tapped), &st, &mut rows).expect("compiles");
        let e = rows.entry();
        let (c, t) = e.copies().expect("it may enter as a copy");
        assert_eq!(c.kind, cond::COUNT);
        assert_eq!(t, tapped);
        assert!(e.any());
        assert_eq!(e.flags, 0, "no flag bit: the field is its own");
    }
    assert!(Rows::default().entry().copies().is_none());
}

/// CR 707.9a, 611.2a: the exceptions wait beside the row for the number the program gives them, and the
/// end-of-turn duration is a bit of its value that the tapped bit does not read.
#[test]
fn a_copy_entry_keeps_its_haste_and_its_duration() {
    let st = Subtypes::default();
    for (haste, eot) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut e = entry(true);
        if let Some(c) = &mut e.copy {
            c.until_end_of_turn = eot;
            if haste {
                c.except.add_keywords = vec![Keyword::Haste];
                c.except.name = Some("A".to_owned());
            }
        }
        let mut rows = Rows::default();
        row(&e, &st, &mut rows).expect("compiles");
        let want = (haste.then(|| gx_compile::layout::keyword_bit(Keyword::Haste)), haste.then_some("A"));
        let got = rows.copy_except.as_ref();
        assert_eq!((got.map(|x| x.0.add_keywords), got.map(|x| x.1.as_str())), want);
        let e = rows.entry();
        assert_eq!(e.copy_extras(), (0, eot));
        assert!(e.copies().is_some_and(|(_, tapped)| tapped));
    }
}

#[test]
fn a_second_copy_entry_refuses() {
    let st = Subtypes::default();
    let mut rows = Rows::default();
    row(&entry(false), &st, &mut rows).expect("compiles");
    assert_eq!(
        row(&entry(true), &st, &mut rows).expect_err("refused"),
        "engine:enter copy twice"
    );
}

/// CR 400.7, 700.4: a copy test that asks how a card came to its graveyard has the game record it.
#[test]
fn a_copy_test_of_cards_put_there_from_the_battlefield_records_arrivals() {
    let mut e = entry(false);
    let died = Filter::ArrivedThisTurn(Some(Zone::Battlefield));
    let mut rows = Rows::default();
    row(&e, &Subtypes::default(), &mut rows).expect("compiles");
    assert!(!rows.tests().any(|c| c.filter.reads_arrived()));
    if let Some(c) = &mut e.copy {
        c.filter = Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), died]);
    }
    let mut row_of = gx_compile::layout::Row::default();
    row(&e, &Subtypes::default(), &mut row_of.enter).expect("compiles");
    assert!(row_of.reads_arrivals());
}

/// CR 107.1, 614.12: the entry row keeps the lowest and the highest number of "choose a number between", and
/// a range with no code refuses.
#[test]
fn an_entry_row_keeps_the_ends_of_its_number_choice() {
    use gx_ir::enter::Choose;
    let st = Subtypes::default();
    let e = |lo, hi| Entry {
        choose: Some(Choose::Number(lo, hi)),
        ..Entry::default()
    };
    for (lo, hi) in [(0, 10), (1, 10), (6, 31)] {
        let mut rows = Rows::default();
        row(&e(lo, hi), &st, &mut rows).expect("compiles");
        let code = rows.entry().except.checked_sub(1).expect("a code");
        assert_eq!(gx_prog::chosen::numbers(code), (lo, hi));
    }
    for (lo, hi) in [(0, 32), (7, 31), (4, 4)] {
        let r = row(&e(lo, hi), &st, &mut Rows::default());
        assert_eq!(r.map(|_| ()), Err("engine:range of a chosen number".to_owned()));
    }
}
