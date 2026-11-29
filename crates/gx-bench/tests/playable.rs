//! Deck lists by name (`gx_bench::real_cmdr::names`) and the "is this deck
//! playable, and why not" report (`gx_bench::real_cmdr::playable`): the
//! pasted form parses; names resolve to the release's Oracle ids (exact,
//! case-folded, either face, "A // B"), never guessed; the four generated
//! Commander decks, rendered back to names in memory, resolve to the same
//! ids, report "playable: yes" and play a seed to a winner with no stall;
//! an unknown name, a duplicate non-basic (CR 903.5b), an off-identity card
//! (903.5c) and a refused card each give their report line and "playable:
//! no". Prints counts only. Skips, saying so, when the release is absent;
//! the real deck lists are read only from `GX_DECKS_DIR` and skip loudly
//! when it is unset.

gx_alloc::install!();

use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Names, Resolved, Section};
use gx_bench::real_cmdr::playable::{DeckReport, Reporter, Summary, play, render};
use gx_bench::real_cmdr::{self, RealCmdr};

/// Turns a game may take (as `real_commander`'s test).
const TURNS: u32 = 240;

/// The pool, the release's names and the four generated decks, loaded
/// once for the binary; `None` when the release is absent.
fn data() -> Option<&'static (Pool, Names, RealCmdr)> {
    static DATA: OnceLock<Option<(Pool, Names, RealCmdr)>> = OnceLock::new();
    DATA.get_or_init(|| {
        let or_skip = |e: Missing| match e {
            Missing::Absent => None::<()>,
            Missing::Broken(b) => panic!("{b}"),
        };
        let pool = Pool::load().map_err(or_skip).ok()?;
        let names = Names::load().map_err(or_skip).ok()?;
        let c = real_cmdr::load().map_err(or_skip).ok()?;
        Some((pool, names, c))
    })
    .as_ref()
}

fn skip() {
    println!("playable: SKIP: {}", gx_front::ogram::ABSENT);
}

/// Deck `k` of the generated decks as a pasted list: a `Commander` section,
/// then `Deck` with consecutive copies counted.
fn text_of(c: &RealCmdr, k: usize) -> String {
    let name = |id: u16| c.names[usize::from(id) - 1].clone();
    let mut t = format!("Commander:\n1 {}\n\nDeck\n", name(c.commanders[k]));
    let mut lines: Vec<(u16, u32)> = Vec::new();
    for &id in &c.decks[k] {
        match lines.last_mut() {
            Some((last, n)) if *last == id => *n += 1,
            _ => lines.push((id, 1)),
        }
    }
    for (id, n) in lines {
        t += &format!("{n} {}\n", name(id));
    }
    t
}

fn report_of(p: &Pool, name: &str, lines: &[Resolved]) -> DeckReport {
    Reporter::new(p).report(name, lines)
}

/// The pasted form: headers in any case with an optional colon, counts
/// with or without an `x`, set codes and collector numbers dropped,
/// comments and the sideboard skipped, lines before a header in the deck.
#[test]
fn pasted_lists_parse() {
    let text = "# a comment\n2x First Name (ABC) 12\nCOMMANDER:\nSecond Name [XYZ]\n\
                deck\n3 Third Name\nSideboard\n1 Fourth Name\nMain:\n1 Fifth // Sixth\n";
    let got = names::parse(text);
    let want = [
        (2, "First Name", Section::Main),
        (1, "Second Name", Section::Commander),
        (3, "Third Name", Section::Main),
        (1, "Fifth // Sixth", Section::Main),
    ];
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, (n, name, s)) in got.iter().zip(want) {
        assert_eq!((g.count, g.name.as_str(), g.section), (n, name, s));
    }
}

/// Exact, folded, either face and "A // B" resolve; a pool card wins a
/// shared name and a whole name wins over another card's face; an unknown
/// name gives its nearest names and no id.
#[test]
fn names_resolve_never_guess() {
    let face = |id: &str, k: i64, n: &str, pool: bool| (id.to_owned(), k, n.to_owned(), pool);
    let n = Names::of([
        face("id-1", 0, "Qorvex Zummel", true),
        face("id-2", 0, "Front Wyndle", true),
        face("id-2", 1, "Back Wyndle", true),
        face("id-3", 0, "Qorvex Zummel", false),
        face("id-0", 0, "Plain Thrabb", true),
        face("id-0", 1, "Lone Thrabb", true),
        face("id-4", 0, "Lone Thrabb", true),
        face("id-5", 0, "Caf\u{e9} Gromm", true),
    ]);
    assert_eq!(n.resolve("Qorvex Zummel"), Ok("id-1"), "pool wins");
    assert_eq!(n.resolve("qorvex   ZUMMEL"), Ok("id-1"), "folded");
    assert_eq!(n.resolve("Back Wyndle"), Ok("id-2"), "either face");
    assert_eq!(n.resolve("Front Wyndle // Back Wyndle"), Ok("id-2"));
    assert_eq!(n.resolve("Lone Thrabb"), Ok("id-4"), "whole name wins");
    assert_eq!(n.resolve("Cafe Gromm"), Ok("id-5"), "accents fold");
    let near = n
        .resolve("Qorvex Zumel")
        .expect_err("a typo is not guessed");
    assert_eq!(near.first().map(String::as_str), Some("Qorvex Zummel"));
    assert!(n.resolve("Nothing Like It At All").is_err());
}

/// An id file in another order resolves each line by id; a line whose name
/// resolves elsewhere takes the file's unused id of its count and section.
#[test]
fn id_files_match_lines_in_any_order() {
    let n = Names::of([
        ("id-a".to_owned(), 0, "Alpha Thing".to_owned(), true),
        ("id-b".to_owned(), 0, "Beta Thing".to_owned(), true),
    ]);
    let lines = names::parse("Commander\n1 Alpha Thing\nDeck\n1 Beta Thing\n4 Gamma Thing\n");
    let ids = names::ids_tsv("4\tid-g\tdeck\n1\tid-b\tdeck\n1\tid-a\tcommander\n");
    let r = n.resolve_lines(&lines, Some(&ids));
    let got: Vec<(Option<&str>, bool, bool)> = r
        .iter()
        .map(|x| (x.oracle.as_deref(), x.by_name, x.disagree))
        .collect();
    assert_eq!(
        got,
        [
            (Some("id-a"), false, false),
            (Some("id-b"), false, false),
            (Some("id-g"), false, true)
        ]
    );
}

/// The four generated decks, pasted by name, resolve to the ids the
/// lowered pool gives those names, report "playable: yes", and play one
/// seed at one table to a winner with no capacity stall.
#[test]
fn generated_decks_are_playable_and_play() {
    let Some((p, n, c)) = data() else {
        return skip();
    };
    let mut lists: Vec<List> = Vec::new();
    for k in 0..4 {
        let lines = n.resolve_lines(&names::parse(&text_of(c, k)), None);
        for r in &lines {
            assert_eq!(r.oracle.as_deref(), p.resolve(&r.line.name), "same id");
        }
        let d = report_of(p, &format!("gen{k}"), &lines);
        let text = render(&d, false);
        print!("{text}");
        assert_eq!(d.size, 100, "deck {k}");
        assert!(text.contains("playable: yes"), "deck {k}: {text}");
        lists.push(names::list_of(&lines));
    }
    let runs = play(p, &lists, &[1], TURNS).unwrap_or_else(|e| panic!("{e}"));
    let r = &runs[0];
    println!(
        "playable: seed 1 turns={} winners={:#06b} stalls={} allocs={} families={}",
        r.turns,
        r.winners,
        r.stalls,
        r.allocs,
        r.families.len()
    );
    assert!(r.over && r.winners != 0, "a winner: {r:?}");
    assert_eq!(r.stalls, 0, "no capacity stall");
    assert_eq!(r.allocs, 0, "no allocation while armed");
}

/// Deck 0 by name, with `edit` applied to its resolved lines.
fn edited(edit: impl FnOnce(&mut Vec<Resolved>, &Pool, &Names, &RealCmdr)) -> Option<String> {
    let (p, n, c) = data()?;
    let mut lines = n.resolve_lines(&names::parse(&text_of(c, 0)), None);
    edit(&mut lines, p, n, c);
    let d = report_of(p, "edited", &lines);
    let text = render(&d, true);
    assert!(!d.playable(), "{text}");
    assert!(text.contains("playable: no"), "{text}");
    Some(text)
}

/// The first main-deck line that is not a basic land (count 1).
fn first_spell(lines: &[Resolved]) -> usize {
    lines
        .iter()
        .position(|r| r.line.section == Section::Main && r.line.count == 1)
        .expect("a spell line")
}

/// Takes one copy off the last (basic land) line.
fn one_basic_less(lines: &mut [Resolved]) {
    if let Some(r) = lines.last_mut() {
        r.line.count -= 1;
    }
}

/// An unknown name: an `unresolved` line with no id, and "playable: no".
#[test]
fn unknown_name_says_so() {
    let Some(text) = edited(|lines, _, n, _| {
        let i = first_spell(lines);
        let line = Line {
            name: "Zzyzx Nonesuch Qwop".into(),
            ..lines[i].line.clone()
        };
        lines[i] = n.resolve_lines(&[line], None).remove(0);
    }) else {
        return skip();
    };
    assert!(text.contains("unresolved=1"), "{text}");
    assert!(
        text.contains("unresolved \"Zzyzx Nonesuch Qwop\""),
        "{text}"
    );
}

/// A non-basic twice (CR 903.5b): the program links, the deck check says
/// `Copies`.
#[test]
fn duplicate_non_basic_fails_the_check() {
    let Some(text) = edited(|lines, _, _, _| {
        let i = first_spell(lines);
        lines[i].line.count = 2;
        one_basic_less(lines);
    }) else {
        return skip();
    };
    assert!(text.contains("link: linked"), "{text}");
    assert!(text.contains("deck check (CR 903.5): Copies"), "{text}");
}

/// A card outside the commander's colour identity (CR 903.5c): the deck
/// check says `Identity`.
#[test]
fn off_identity_card_fails_the_check() {
    let Some(text) = edited(|lines, p, n, c| {
        let own = c.facts[usize::from(c.commanders[0])].identity.bits();
        let other = c.decks[1]
            .iter()
            .copied()
            .find(|&id| {
                let b = c.facts[usize::from(id)].identity.bits();
                b != 0 && b & !own != 0
            })
            .expect("an off-colour card in deck 1");
        let name = c.names[usize::from(other) - 1].clone();
        let i = first_spell(lines);
        let line = Line {
            name,
            ..lines[i].line.clone()
        };
        lines[i] = n.resolve_lines(&[line], None).remove(0);
        assert!(lines[i].oracle.as_deref() == p.resolve(&lines[i].line.name));
    }) else {
        return skip();
    };
    assert!(text.contains("deck check (CR 903.5): Identity"), "{text}");
}

/// A pool card the front end refuses: its kinds on a `card` line, counted
/// under `blocked`, no link tried.
#[test]
fn refused_card_gives_its_kinds() {
    let Some(text) = edited(|lines, p, _, _| {
        let refused = p
            .ids()
            .find(|id| !p.is_lowered(id) && !p.reasons(id).is_empty())
            .expect("a refused pool card")
            .to_owned();
        let i = first_spell(lines);
        lines[i].oracle = Some(refused);
        lines[i].by_name = false;
    }) else {
        return skip();
    };
    assert!(text.contains("compiled=99/100"), "{text}");
    assert!(text.contains("  blocked "), "{text}");
    assert!(text.contains("link: not tried"), "{text}");
}

/// The real deck lists in `GX_DECKS_DIR` (outside the repository): every
/// list parses to 100 cards and every line resolves to an id; prints per
/// list the cards that compile and the top blocking reasons, counts only.
#[test]
fn deck_lists_from_the_environment() {
    let Some(dir) = std::env::var_os("GX_DECKS_DIR") else {
        println!(
            "playable: SKIP (LOUD): GX_DECKS_DIR is unset, so no real deck list was read; \
             set it to a directory of <name>.txt lists to run this test"
        );
        return;
    };
    let Some((p, n, _)) = data() else {
        return skip();
    };
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .expect("GX_DECKS_DIR reads")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|f| f.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no lists in GX_DECKS_DIR");
    let mut rep = Reporter::new(p);
    let mut decks = Vec::new();
    for f in &files {
        let (stem, lines) = names::read_list(n, f).unwrap_or_else(|e| panic!("{e}"));
        let d = rep.report(&stem, &lines);
        println!(
            "playable: list {stem} compiled={}/{} by_name={} disagree={} unresolved={}",
            d.compiled,
            d.size,
            d.by_name,
            d.disagree,
            d.unresolved.len()
        );
        assert_eq!(d.size, 100, "list {stem}");
        assert!(d.unresolved.is_empty(), "list {stem}: every line resolves");
        decks.push(d);
    }
    let s = Summary::of(&decks);
    for r in s.rows.iter().take(10) {
        println!(
            "playable: reason {} cards={} decks={}",
            r.reason, r.cards, r.decks
        );
    }
}
