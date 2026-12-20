//! The spread-word census (#4344; CR 601.2c, 115.1d). CR 601.2c sets no limit on a target
//! word's number, but a word spread over places has at most the places the other targets leave
//! of eight. A word whose number can pass eight ("X target", "up to X target", "any number of
//! target", "one or more target", "up to N target" with N read from the game or above eight) is
//! held to that cap unless it compiles to one place and a run word, whose picks fill the stack
//! object's targets run (up to 32 entries; past them a counted capacity stall, D6).
//!
//! Over every pool card of the pinned release that compiles, this counts such words in the card's
//! parsed target specs (the selected reading of each face, modes and granted abilities included)
//! and the compiled rows with a run word (spell, activated and triggered rows, one per distinct
//! routine). A card with more words than run words still spreads one: it is held to eight places.
//! `census_spread_words.ids` lists those cards by Oracle id, by hand, as a union: a card the
//! census finds that the list lacks fails, so a change that compiles a new spread word fails its
//! own pull request. Lower the word to a run word (`gx-front::lower::xrun`), or add its id in a
//! reviewed diff that says why it stays capped. A listed card that no longer spreads (it moved
//! to a run word, or stopped compiling) is printed as stale and passes; delete its line in any
//! pull request. Nothing here is a count the pins bot writes. Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::json::Value;
use gx_front::{lower, ogram};
use std::collections::{BTreeMap, BTreeSet};

/// The listed cards whose variable target word is still spread (one Oracle id per line; `#`
/// starts a comment).
const LISTED: &str = include_str!("census_spread_words.ids");

/// The most places a word may take (`gx-compile::layout::MAX_TARGETS`).
const PLACES: i64 = 8;

/// A card the census must find on a run word: an "any number of target" spell (#6462), so a
/// census that stops seeing run words fails instead of listing every card.
const RUN_WORD_CARD: &str = "df032801-fccf-4bff-aa88-d01650b6c81e";

/// The Oracle ids of a list text: one per line, blank lines and `#` comments ignored.
fn listed(text: &str) -> BTreeSet<&str> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Member `k` of object `v`, read without the front's field tally.
fn member<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, x)| x),
        _ => None,
    }
}

/// Whether `v` is a number written on the card of at most eight.
fn small_constant(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("Constant")
        && member(v, "args")
            .and_then(Value::int)
            .is_some_and(|n| n <= PLACES)
}

/// Whether a number is at most the players of a game: a count of players (an eight-seat game).
fn players(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("CountPlayers")
}

/// Whether a target spec's count can pass eight (CR 601.2c, 115.1d). A per-player word is one
/// target for each opponent (CR 115.1c), so at most seven, and a count of players is at most the
/// eight seats.
fn can_pass_eight(c: &Value) -> bool {
    if c.str() == Some("AnyNumber") {
        return true;
    }
    if let Some(v) = member(c, "Exactly").or_else(|| member(c, "UpTo")) {
        return !small_constant(v) && !players(v);
    }
    if member(c, "AtLeast").is_some() {
        return true;
    }
    member(c, "Between")
        .is_some_and(|b| member(b, "maximum").is_none_or(|m| !small_constant(m)))
}

/// Whether `v` is a target spec of the parsed card.
fn is_spec(v: &Value) -> bool {
    ["count", "slot", "filter", "kind"]
        .iter()
        .all(|k| member(v, k).is_some())
}

/// Whether a target spec names players only: no more than the eight players of a game.
fn names_players(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("Player")
}

/// The target words in `v` whose number can pass eight.
fn words(v: &Value) -> usize {
    match v {
        Value::Obj(m) => {
            let own = usize::from(
                is_spec(v)
                    && !names_players(v)
                    && member(v, "count").is_some_and(can_pass_eight),
            );
            own + m.iter().map(|(_, x)| words(x)).sum::<usize>()
        }
        Value::Arr(a) => a.iter().map(words).sum(),
        _ => 0,
    }
}

/// The distinct compiled routines of `rows` that read a run word.
fn run_words(rows: &[Row]) -> usize {
    let mut seen = BTreeSet::new();
    for r in rows {
        if r.run_word != 0 {
            seen.insert(format!("spell {:?} {:?}", r.ops, r.targets));
        }
        for a in r.abilities.iter().filter(|a| a.run_word != 0) {
            seen.insert(format!("ability {:?} {:?}", a.ops, a.targets));
        }
        for t in r.triggers.iter().filter(|t| t.run_word != 0) {
            seen.insert(format!("trigger {:?} {:?}", t.ops, t.targets));
        }
    }
    seen.len()
}

#[test]
fn every_compiled_word_spread_to_eight_places_is_listed() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut want = BTreeMap::<String, usize>::new();
    rel.faces(|f, _| {
        let n = words(&f.card);
        if f.pool && n > 0 {
            *want.entry(f.oracle_id.clone()).or_default() += n;
        }
    })
    .expect("the faces decode");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    // CR 201.4: a name a granted ability names resolves against the program's cards, as in
    // the pipeline census, so the same cards compile.
    st.set_card_names(
        cards
            .iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    let (mut compiled, mut on_run, mut beside) = (0, BTreeSet::new(), 0);
    let mut spread = BTreeSet::new();
    for l in cards.iter() {
        let Some(&w) = want.get(&l.oracle_id) else {
            continue;
        };
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else {
            continue;
        };
        compiled += 1;
        let r = run_words(&rows);
        if r > 0 {
            on_run.insert(l.oracle_id.as_str());
        }
        if w > r {
            spread.insert(l.oracle_id.as_str());
            beside += usize::from(r > 0);
        }
    }
    let list = listed(LISTED);
    println!(
        "census: spread-words cards-with-a-word {} compiled {compiled} on-a-run-word {} spread {} \
         (beside a run word {beside}) listed {}",
        want.len(),
        on_run.len(),
        spread.len(),
        list.len()
    );
    for id in list.difference(&spread) {
        println!("census: spread-words stale, remove me: {id}");
    }
    assert!(
        on_run.contains(RUN_WORD_CARD) && !spread.contains(RUN_WORD_CARD),
        "the census no longer sees {RUN_WORD_CARD}'s run word"
    );
    let new: Vec<&&str> = spread.difference(&list).collect();
    assert!(
        new.is_empty(),
        "compiled cards whose target word can pass eight but is spread over the eight places \
         (CR 601.2c): lower it to a run word (gx-front::lower::xrun), or list the id in \
         census_spread_words.ids with why it stays capped: {new:?}"
    );
}

#[test]
fn the_list_holds_oracle_ids_once_each_in_order() {
    let ids: Vec<&str> = LISTED
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty())
        .collect();
    for id in &ids {
        let ok = id.len() == 36
            && id.chars().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == '-'
                } else {
                    c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
                }
            });
        assert!(ok, "not an Oracle id: {id:?}");
    }
    assert!(
        ids.windows(2).all(|w| w[0] < w[1]),
        "census_spread_words.ids is sorted with no repeats"
    );
}

#[test]
fn a_word_can_pass_eight_by_its_count() {
    let p = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let k = |n: i64| format!(r#"{{"kind":"Constant","args":{n}}}"#);
    let x = r#"{"kind":"AnnouncedX","args":null}"#;
    assert!(can_pass_eight(&p(r#""AnyNumber""#)));
    assert!(can_pass_eight(&p(&format!(r#"{{"Exactly":{x}}}"#))));
    assert!(can_pass_eight(&p(&format!(r#"{{"UpTo":{x}}}"#))));
    assert!(can_pass_eight(&p(&format!(r#"{{"UpTo":{}}}"#, k(9)))));
    assert!(can_pass_eight(&p(&format!(r#"{{"AtLeast":{}}}"#, k(1)))));
    assert!(!can_pass_eight(&p(&format!(r#"{{"UpTo":{}}}"#, k(8)))));
    assert!(!can_pass_eight(&p(&format!(r#"{{"Exactly":{}}}"#, k(3)))));
    assert!(!can_pass_eight(&p(&format!(
        r#"{{"Between":{{"minimum":{},"maximum":{}}}}}"#,
        k(1),
        k(3)
    ))));
    assert!(!can_pass_eight(&p(r#"{"PerPlayer":null}"#)));
    let players = r#"{"UpTo":{"kind":"CountPlayers","args":null}}"#;
    assert!(!can_pass_eight(&p(players)));
}
