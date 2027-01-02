//! `gx_ir::enter::Entry::copy` compiles to the entry row's copy test (CR 614.1c, 614.12, 707.2):
//! a count test whose filter names the permanents it may copy, and whether it enters tapped as a
//! copy (CR 614.1d). A second copy entry on one face refuses.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_ir::effect::Counter;
use gx_ir::enter::{CopyCounters, CopyEntry, CopyTest, Entry};
use gx_ir::filter::{Arrival, CardType, Filter, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;
use gx_prog::spell::cond;

fn entry(tapped: bool) -> Entry {
    Entry {
        copy: Some(CopyEntry {
            tapped,
            ..CopyEntry::of(Filter::Type(CardType::Creature))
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
    let died = Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield));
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

/// CR 614.12: counters that go with the copy stand in the entry's counter cells, each with its test; the entry
/// without its copy has none of them.
#[test]
fn counters_of_the_copy_are_the_entrys_only_as_a_copy() {
    let mut e = entry(false);
    let with = |kind, n, test| CopyCounters { kind, n, test };
    let creature = CopyTest::Result(Filter::Type(CardType::Creature));
    let yours = CopyTest::Copied(Filter::Controller(Relation::You));
    if let Some(c) = &mut e.copy {
        c.with = vec![
            with(Counter::PlusOne, Value::Fixed(2), creature),
            with(Counter::PlusOne, Value::X, yours),
        ];
    }
    let mut rows = Rows::default();
    row(&e, &Subtypes::default(), &mut rows).expect("compiles");
    let e = rows.entry();
    assert!(e.counter(0, 5).is_none() && e.counter(1, 5).is_none());
    let got: Vec<_> = (0..2)
        .filter_map(|k| e.copy_counter(k, 5))
        .map(|(id, n, t)| (id, n, t.value))
        .collect();
    assert_eq!(got, [(1, 2, 0), (1, 5, 1)]);
    let plain = e.uncopied();
    assert!(plain.copies().is_none() && !plain.any());
}

/// The cells hold the copy's counters or the entry's own, in either order of the two abilities.
#[test]
fn counters_of_the_copy_beside_the_cards_own_refuse() {
    let mut copy = entry(false);
    if let Some(c) = &mut copy.copy {
        c.with = vec![CopyCounters {
            kind: Counter::PlusOne,
            n: Value::Fixed(1),
            test: CopyTest::Always,
        }];
    }
    let own = Entry {
        counters: vec![(Counter::PlusOne, Value::Fixed(1))],
        ..Entry::default()
    };
    for [a, b] in [[&copy, &own], [&own, &copy]] {
        let mut rows = Rows::default();
        let got = row(a, &Subtypes::default(), &mut rows)
            .and_then(|()| row(b, &Subtypes::default(), &mut rows));
        assert_eq!(got.err().as_deref(), Some("engine:enter copy counters"));
    }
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

/// CR 614.1c, 613.2a, 708.11: a variable-size creature's copiable entry form choices compile
/// into copy-exception templates on the entry row (and `turned` when also on turn face up).
#[test]
fn entry_becomes_choice_compiles_templates_and_turn_up() {
    use gx_ir::enter::BecomesChoice;
    use gx_ir::tokens::CopyExcept;
    let st = Subtypes::default();
    let form = |p, t, kw: Option<Keyword>| CopyExcept {
        set_pt: Some((p, t)),
        add_keywords: kw.into_iter().collect(),
        ..CopyExcept::default()
    };
    let e = Entry {
        when: gx_ir::enter::When::EntersOrTurnedUp,
        becomes_choice: Some(BecomesChoice {
            options: vec![
                form(3, 3, None),
                form(2, 2, Some(Keyword::Flying)),
                form(1, 6, Some(Keyword::Defender)),
            ],
            coin: false,
        }),
        ..Entry::default()
    };
    let mut rows = Rows::default();
    row(&e, &st, &mut rows).expect("compiles");
    assert_eq!(rows.becomes.len(), 3);
    assert_eq!(rows.turned.as_ref().map(|r| r.becomes.len()), Some(3));
    assert!(rows.turned().up);
    rows.becomes_ids = [10, 11, 12];
    let ent = rows.entry();
    assert!(ent.chooses_becomes());
    assert!(!ent.chooses_size());
    assert_eq!(ent.except, 4);
    assert_eq!(ent.becomes, [10, 11, 12]);
}
