//! The budget of watches (#4400): one game counts at most `tally::MAX_WATCHES` different "this
//! turn" filters, over the cards of all its decks (`gx_bench::real::watches::link` refuses a game
//! past it). Over every card of the pinned release this prints
//! `census: watches all <n> most-on-one-card <n> worst-four-decks <n>`, and it fails when the four
//! decks of `census_watches.ids` together need more than a game holds: the four preconstructed
//! decks, of 117, whose cards together list the most different watches. A card of theirs that
//! starts to compile counts from then on.
//!
//! The four are chosen again, over a folder of `<deck>.ids.tsv` files (count, Oracle id, section),
//! with Cargo only; it prints the four and their number:
//!
//! ```sh
//! GX_DECKS=<folder> cargo test -p gx-compile --test tests census_watches -- --nocapture
//! ```
//!
//! Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::tokens::Face;
use gx_front::{lower, ogram};
use gx_prog::spell::tally::{MAX_CHANGING_ATTACKS, MAX_WATCHES, Watch, changing_attack};
use std::collections::{BTreeMap, BTreeSet};

/// The four decks: a `# <deck>` line, then its Oracle ids, one a line.
const WORST_FOUR: &str = include_str!("census_watches.ids");

/// A set of watches, by their number in the census's table.
type Set = BTreeSet<usize>;

/// Adds the watches of `row`, of its abilities and of the tokens they make.
fn collect(row: &Row, table: &mut Vec<Watch>, out: &mut Set) {
    let own = row.watches.iter().chain(&row.cost_mods.watches).chain(&row.enter.watches);
    let abilities = row.abilities.iter().flat_map(|a| &a.watches);
    let triggers = row.triggers.iter().flat_map(|t| &t.watches);
    for w in own.chain(abilities).chain(triggers) {
        let k = table.iter().position(|x| x == w).unwrap_or_else(|| {
            table.push(*w);
            table.len() - 1
        });
        out.insert(k);
    }
    let made = &row.tokens;
    let lists = made.abilities.iter().chain(&made.triggers).flatten();
    for f in made.spell.iter().chain(lists).chain(&made.repl) {
        face(f, table, out);
    }
}

fn face(f: &Face, table: &mut Vec<Watch>, out: &mut Set) {
    collect(&f.row, table, out);
    if let Some(b) = &f.back {
        face(b, table, out);
    }
}

fn union<'a>(sets: impl IntoIterator<Item = &'a Set>) -> Set {
    sets.into_iter().flatten().copied().collect()
}

/// The watches of the compiled cards among `ids`.
fn deck<'a>(ids: impl Iterator<Item = &'a str>, of: &BTreeMap<&str, Set>) -> Set {
    union(ids.filter_map(|id| of.get(id)))
}

/// The four of `decks` with the most different watches together, and their number.
fn worst(decks: &[(String, Set)]) -> (Vec<&str>, usize) {
    let bits = |s: &Set| {
        let mut b = [0u64; 8];
        for &k in s {
            b[k / 64] |= 1 << (k % 64);
        }
        b
    };
    let or = |a: &[u64; 8], b: &[u64; 8]| core::array::from_fn(|i| a[i] | b[i]);
    let n = |b: &[u64; 8]| b.iter().map(|w| w.count_ones() as usize).sum::<usize>();
    let of: Vec<[u64; 8]> = decks.iter().map(|(_, s)| bits(s)).collect();
    let mut best = (Vec::new(), 0);
    for a in 0..of.len() {
        for b in a + 1..of.len() {
            let ab = or(&of[a], &of[b]);
            for c in b + 1..of.len() {
                let abc = or(&ab, &of[c]);
                for (d, last) in of.iter().enumerate().skip(c + 1) {
                    let all = n(&or(&abc, last));
                    if all > best.1 {
                        best = (vec![a, b, c, d], all);
                    }
                }
            }
        }
    }
    let names = best.0.iter().map(|&i| decks[i].0.as_str()).collect();
    (names, best.1)
}

#[test]
fn the_four_decks_with_the_most_watches_fit_in_one_game() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    st.set_card_names(
        cards
            .iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    let (mut table, mut of) = (Vec::new(), BTreeMap::new());
    for l in cards.iter() {
        st.next_judged();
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
        if let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) {
            let mut set = Set::new();
            for r in &rows {
                collect(r, &mut table, &mut set);
            }
            of.insert(l.oracle_id.as_str(), set);
        }
    }
    let most = of.values().map(Set::len).max().unwrap_or(0);
    let four: Vec<Set> = (WORST_FOUR.split("# ").skip(1))
        .map(|d| deck(d.lines().skip(1), &of))
        .collect();
    assert_eq!(four.len(), 4, "census_watches.ids holds four decks");
    let game = union(&four);
    println!(
        "census: watches all {} most-on-one-card {most} worst-four-decks {}",
        table.len(),
        game.len()
    );
    if let Some(dir) = std::env::var_os("GX_DECKS") {
        let mut decks = Vec::new();
        for e in std::fs::read_dir(dir).expect("the deck folder reads") {
            let path = e.expect("a file").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if let Some(name) = name.strip_suffix(".ids.tsv") {
                let text = std::fs::read_to_string(&path).expect("a deck reads");
                let ids = text.lines().filter_map(|l| l.split('\t').nth(1));
                decks.push((name.to_owned(), deck(ids, &of)));
            }
        }
        decks.sort();
        let (names, n) = worst(&decks);
        println!(
            "census: watches of {} decks, worst four {names:?} {n}",
            decks.len()
        );
        for (k, w) in table.iter().enumerate() {
            let on = of.values().filter(|s| s.contains(&k)).count();
            let in_decks = decks.iter().filter(|(_, s)| s.contains(&k)).count();
            println!(
                "census: watch {k} edge {} cards {on} decks {in_decks}",
                w.edge
            );
        }
    }
    assert!(!table.is_empty(), "no compiled card lists a watch");
    assert!(
        game.len() <= MAX_WATCHES,
        "four real decks need {} watches and a game holds {MAX_WATCHES}: \
         stop, the owner decides (a card that needs a new one must wait)",
        game.len()
    );
    let changing = table.iter().filter(|w| changing_attack(w)).count();
    println!("census: watches of attackers by what may change {changing}");
    assert!(
        changing <= MAX_CHANGING_ATTACKS,
        "all cards together need {changing} watches of attackers by what may change and a game \
         holds {MAX_CHANGING_ATTACKS}: count them for real decks, as above"
    );
}
