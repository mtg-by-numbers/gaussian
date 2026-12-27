//! `gx_ir::enter::Entry::copy` compiles to the entry row's copy test (CR 614.1c, 614.12, 707.2):
//! a count test whose filter names the permanents it may copy, and whether it enters tapped as a
//! copy (CR 614.1d). A second copy entry on one face refuses.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_ir::enter::{CopyEntry, Entry};
use gx_ir::filter::{CardType, Filter};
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
