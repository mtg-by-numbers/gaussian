//! The stand-in stock is loaded only for lists that need a stand-in, and the
//! tables are the same either way.

use std::path::{Path, PathBuf};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::standins::{Stock, stock_cache};
use gx_prog::format::FormatId;

use super::game::{Tables, facts_of, link_in};

/// Lists of `gx-bench`'s own tests: the first four link as written, the
/// last four hold cards that do not compile.
const CLEAN: [&str; 4] = ["001", "002", "004", "005"];
const BLOCKED: [&str; 4] = ["093", "094", "095", "096"];

fn found(stems: &[&str]) -> Vec<(String, PathBuf)> {
    // Cargo runs a test in its crate's directory, Bazel at the workspace root.
    let cargo = Path::new("../gx-bench/tests/m1");
    let dir = if cargo.is_dir() {
        cargo
    } else {
        Path::new("crates/gx-bench/tests/m1")
    };
    stems
        .iter()
        .map(|s| ((*s).to_owned(), dir.join(format!("{s}.ids.tsv"))))
        .collect()
}

/// A pool, or `None` (said) with no card-data release.
fn pool() -> Option<Pool> {
    match Pool::load() {
        Ok(p) => Some(p),
        Err(m) => {
            assert!(
                std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
                "card data: {m:?}"
            );
            eprintln!("skip: no card-data release ({m:?})");
            None
        }
    }
}

fn same(a: &Tables, b: &Tables) {
    assert_eq!(a.decks, b.decks);
    assert_eq!(a.commanders, b.commanders);
    assert_eq!(a.seats, b.seats);
    assert_eq!(a.standins.json(), b.standins.json());
    assert_eq!(a.book.len(), b.book.len());
}

#[test]
fn lists_that_link_as_written_lower_only_their_own_cards() {
    let Some(pool) = pool() else { return };
    let with = link_in(&pool, found(&CLEAN), true, FormatId::Commander).expect("links");
    // The whole release is tens of thousands of cards; four lists name
    // a few hundred at most.
    assert!(
        pool.lowered_count() < 1000,
        "{} lowered",
        pool.lowered_count()
    );
    assert_eq!(with.standins.digest, 0);
    let fresh = Pool::load().expect("pool");
    let without = link_in(&fresh, found(&CLEAN), false, FormatId::Commander).expect("links");
    same(&with, &without);
}

#[test]
fn lists_with_a_blocked_card_are_stood_in_for() {
    let Some(pool) = pool() else { return };
    let with =
        link_in(&pool, found(&BLOCKED), true, FormatId::Commander).expect("links with stand-ins");
    assert_ne!(with.standins.digest, 0);
    assert!(link_in(&pool, found(&BLOCKED), false, FormatId::Commander).is_err());
    // The stock is on disk now: the same tables, and only the lists' cards
    // lowered.
    let fresh = Pool::load().expect("pool");
    let again = link_in(&fresh, found(&BLOCKED), true, FormatId::Commander).expect("links again");
    same(&with, &again);
    assert!(fresh.lowered_count() < 1000, "{}", fresh.lowered_count());
    // And the stock read is the stock built.
    let dir = gx_front::ogram::default_dir().expect("release");
    let built = Stock::build(&fresh, &dir).expect("builds");
    let read = Stock::load(&fresh).expect("reads");
    assert!(stock_cache::render(&built) == stock_cache::render(&read));
}

/// A card whose ability takes the initiative (CR 726.2), by Oracle id: linking
/// it appends outside-the-game dungeon cards to the program, so `oracle_ids`
/// must include them 1:1 with `book` for `facts_of` / `CardFacts::with_keys`.
const INITIATIVE_ID: &str = "269a02ca-1425-4b32-81f3-440e1caadb17";

#[test]
fn linked_initiative_card_builds_facts_with_dungeon_keys() {
    let Some(pool) = pool() else { return };
    let list = List {
        main: vec![(INITIATIVE_ID.to_owned(), 1)],
        commanders: Vec::new(),
    };
    let linked = link::link(&pool, core::slice::from_ref(&list)).expect("links initiative card");
    assert!(
        linked.book.len() > 1,
        "expected outside-the-game dungeon cards appended to book, got {}",
        linked.book.len()
    );
    assert_eq!(linked.oracle_ids.len(), linked.book.len());
    let facts = facts_of(&linked.book, &linked.oracle_ids)
        .expect("facts_of succeeds with appended dungeon oracle_ids");
    assert!(facts.has_keys());
}
