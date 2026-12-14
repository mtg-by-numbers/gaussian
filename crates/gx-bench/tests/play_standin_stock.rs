//! The stand-in stock (the whole release, lowered) is loaded for a run's lists
//! only when a line of one needs a stand-in (`examples/play/decks.rs`), and the
//! decks and the stamp are the same either way.
//!
//! The lists are the committed `tests/m1/*.ids.tsv`, embedded so the test reads
//! no path at run time. No other test of this file lowers the release.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::Path;

use gx_bench::real_cmdr::link::List;
use gx_bench::real_cmdr::stamp::Stamp;
use play::RunFile;

const IDS: [(&str, &str); 8] = [
    ("001", include_str!("m1/001.ids.tsv")),
    ("002", include_str!("m1/002.ids.tsv")),
    ("004", include_str!("m1/004.ids.tsv")),
    ("005", include_str!("m1/005.ids.tsv")),
    ("093", include_str!("m1/093.ids.tsv")),
    ("094", include_str!("m1/094.ids.tsv")),
    ("095", include_str!("m1/095.ids.tsv")),
    ("096", include_str!("m1/096.ids.tsv")),
];

fn ids(stem: &str) -> Result<String, String> {
    IDS.iter()
        .find(|(s, _)| *s == stem)
        .map(|(_, t)| (*t).to_owned())
        .ok_or_else(|| format!("no list {stem}"))
}

fn run(decks: [&str; 4], standins: bool) -> RunFile {
    let text = format!(
        "[run]\nname = \"t\"\ndecks = {decks:?}\nlists = \"ids\"\nstandins = {standins}\nseeds = [1, 1]\nout = \"o.jsonl\"\n\n[[seat]]\npolicy = \"uniform\"\n"
    );
    RunFile::parse(Path::new("runs/test.toml"), &text, play::policies()).expect("a run file")
}

/// The decks and stamp of a run, or `None` (said) with no card-data release.
fn prep(decks: [&str; 4], standins: bool) -> Option<(usize, Vec<List>, Stamp)> {
    match play::prepare(&run(decks, standins).run, &ids) {
        Ok(p) => Some((p.pool.lowered_count(), p.lists, p.stamp)),
        Err(play::PrepError::Absent) => {
            assert!(std::env::var_os("GX_ORACLE_REQUIRE").is_none(), "card data");
            eprintln!("skip: no card-data release");
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn lists_that_need_no_stand_in_lower_only_their_own_cards() {
    let d = ["001", "002", "004", "005"];
    let Some((lowered, lists, stamp)) = prep(d, true) else { return };
    // The release is tens of thousands of cards; four lists name a few hundred.
    assert!(lowered < 1000, "{lowered} lowered");
    assert_eq!(stamp.digest, 0);
    let (_, plain, plain_stamp) = prep(d, false).expect("loads");
    assert_eq!(lists, plain);
    assert_eq!(stamp.json(), plain_stamp.json());
}

#[test]
fn lists_with_a_blocked_card_are_stood_in_for() {
    let d = ["093", "094", "095", "096"];
    let Some((_, lists, stamp)) = prep(d, true) else { return };
    assert_ne!(stamp.digest, 0);
    // The stock is on disk now: the same lists, and only their cards lowered.
    let (lowered, again, _) = prep(d, true).expect("loads");
    assert_eq!(lists, again);
    assert!(lowered < 1000, "{lowered} lowered");
}
