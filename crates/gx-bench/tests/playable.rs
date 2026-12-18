//! Deck lists by name (`gx_bench::real_cmdr::names`) and the "is this deck
//! playable, and why not" report (`gx_bench::real_cmdr::playable`): the
//! pasted form parses; names resolve to the release's Oracle ids (exact,
//! case-folded, either face, "A // B"), never guessed; the four generated
//! Commander decks, rendered back to names in memory, resolve to the same
//! ids, report "playable: yes" and play a seed to a winner with no stall;
//! an unknown name, a duplicate non-basic (CR 903.5b), an off-identity card
//! (903.5c) and a refused card each give their report line and "playable:
//! no". An id file matches a line only by its name's id, never by count or
//! position; `--play` leaves out a list that failed the deck check, and
//! `play` refuses a list of three commanders. Prints counts only. Skips, saying so, when the
//! release is absent. List files are read from a directory the test writes.

gx_alloc::install!();

use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Names, Resolved, Section};
use gx_bench::real_cmdr::playable::{
    DeckReport, Reporter, SeedRun, Summary, json, play, render, unfit,
};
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
        let (pool, names) = std::thread::scope(|s| {
            let n = s.spawn(Names::load);
            let p = Pool::load();
            let n = n.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            (p, n)
        });
        let pool = pool.map_err(or_skip).ok()?;
        let names = names.map_err(or_skip).ok()?;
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

/// An id file in another order resolves each line by id, matched through
/// its name; a line whose name matches no id of the file while the file has
/// an id left over is unresolved, with its line number, not given that id.
#[test]
fn id_files_match_lines_by_name_in_any_order() {
    let n = Names::of([
        ("id-a".to_owned(), 0, "Alpha Thing".to_owned(), true),
        ("id-b".to_owned(), 0, "Beta Thing".to_owned(), true),
    ]);
    let lines = names::parse("Commander\n1 Alpha Thing\nDeck\n1 Beta Thing\n4 Gamma Thing\n");
    let ids = names::ids_tsv("4\tid-g\tdeck\n1\tid-b\tdeck\n1\tid-a\tcommander\n");
    let r = n.resolve_lines(&lines, Some(&ids));
    let got: Vec<(Option<&str>, bool, u32)> = r
        .iter()
        .map(|x| (x.oracle.as_deref(), x.by_name, x.line.at))
        .collect();
    assert_eq!(
        got,
        [
            (Some("id-a"), false, 2),
            (Some("id-b"), false, 4),
            (None, true, 5)
        ],
        "the id file's spare id is not given to the unknown name"
    );
}

/// Two unmatched lines in one section are never paired with the file's two
/// spare ids, in either order: each is unresolved at its own line, whether
/// its name resolves elsewhere or not at all, and the report counts both
/// against the deck.
#[test]
fn two_unmatched_lines_do_not_swap_ids() {
    let n = Names::of([
        ("id-x".to_owned(), 0, "Xanth Thing".to_owned(), true),
        ("id-y".to_owned(), 0, "Yorl Thing".to_owned(), true),
    ]);
    let lines = names::parse("1 Xanth Thing\n1 Yorl Thing\n1 Zeph Unknown\n");
    for ids in [
        "1\tid-q\tdeck\n1\tid-p\tdeck\n1\tid-r\tdeck\n",
        "1\tid-p\tdeck\n1\tid-q\tdeck\n1\tid-r\tdeck\n",
    ] {
        let r = n.resolve_lines(&lines, Some(&names::ids_tsv(ids)));
        assert!(r.iter().all(|x| x.oracle.is_none()), "{r:?}");
        let at: Vec<u32> = r.iter().map(|x| x.line.at).collect();
        assert_eq!(at, [1, 2, 3]);
        let named: Vec<bool> = r.iter().map(|x| x.disagree).collect();
        assert_eq!(
            named,
            [true, true, false],
            "the name resolved, the file did not"
        );
    }
    // A file that covers only some lines leaves the rest to their names.
    let part = names::ids_tsv("1\tid-x\tdeck\n");
    let r = n.resolve_lines(&lines, Some(&part));
    let got: Vec<Option<&str>> = r.iter().map(|x| x.oracle.as_deref()).collect();
    assert_eq!(got, [Some("id-x"), Some("id-y"), None]);
    assert!(r.iter().all(|x| !x.disagree));
}

/// The report puts two unmatched lines in `unresolved` with their line
/// numbers, counts them, and says "playable: no".
#[test]
fn unmatched_lines_count_against_the_deck() {
    let Some((p, n, c)) = data() else {
        return skip();
    };
    let mut lines = names::parse(&text_of(c, 0));
    // The id file holds every line's id but the last two, which it gives
    // ids no name has; the last two lines carry names no card has.
    let mut ids = String::new();
    let keep = lines.len() - 2;
    for r in n.resolve_lines(&lines[..keep], None) {
        let sec = if r.line.section == Section::Commander {
            "commander"
        } else {
            "deck"
        };
        ids += &format!(
            "{}\t{}\t{sec}\n",
            r.line.count,
            r.oracle.as_deref().unwrap_or("")
        );
    }
    ids += "1\tid-p\tdeck\n1\tid-q\tdeck\n";
    for (l, nm) in lines[keep..]
        .iter_mut()
        .zip(["Zzyzx Nonesuch Qwop", "Zzyzx Another Qwop"])
    {
        l.name = nm.to_owned();
    }
    let ids = names::ids_tsv(&ids);
    let d = report_of(p, "two", &n.resolve_lines(&lines, Some(&ids)));
    assert_eq!(d.unresolved.len(), 2, "{:?}", d.unresolved);
    let ats: Vec<u32> = d.unresolved.iter().map(|(a, _, _)| *a).collect();
    assert_eq!(ats, [lines[keep].at, lines[keep + 1].at]);
    assert!(!d.playable());
    let text = render(&d, true);
    assert!(text.contains("unresolved=2"), "{text}");
    assert!(text.contains("(line "), "{text}");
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
    // One link serves every seed of a table: each seed in a shared call
    // plays as it does alone, whatever games came before it.
    let seeds: Vec<u64> = (1..=6).collect();
    let together = play(p, &lists, &seeds, TURNS).unwrap_or_else(|e| panic!("{e}"));
    for (s, t) in seeds.iter().zip(&together) {
        let alone = play(p, &lists, &[*s], TURNS).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&alone[0], t, "seed {s} alone and in a table of seeds");
    }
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

/// `--play` leaves out a list that failed the deck check, saying why; a fit
/// list stays (two commanders are seated, CR 702.124), and `--strip` keeps a
/// failed one (its lines are cut on purpose). `play` refuses three commanders.
#[test]
fn play_leaves_out_unfit_lists() {
    let Some((p, n, c)) = data() else {
        return skip();
    };
    let lines = n.resolve_lines(&names::parse(&text_of(c, 0)), None);
    let fit = report_of(p, "fit", &lines);
    assert!(fit.playable());
    assert_eq!(unfit(&fit, false), None);
    // A 60-card list fails the deck check (903.5a).
    let short = &lines[..lines.len() - 2];
    let d = report_of(p, "short", short);
    assert!(!d.playable());
    let why = unfit(&d, false).expect("a failed check is not played");
    assert!(why.starts_with("the deck check failed"), "{why}");
    assert_eq!(unfit(&d, true), None, "stripped lists are a smoke test");
    // Two commanders are fit; three are refused (CR 702.124g).
    let mut two = fit.clone();
    two.commanders = (2, 2);
    assert_eq!(unfit(&two, false), None);
    let mut list = names::list_of(&lines);
    let second = list.commanders[0].clone();
    list.commanders.push(second.clone());
    list.commanders.push(second);
    let err = play(p, &[list], &[1], TURNS).expect_err("three commanders are refused");
    assert!(err.contains("more than two commanders"), "{err}");
}

/// A scratch directory: Bazel's `TEST_TMPDIR`, else Cargo's per-target one.
fn scratch(name: &str) -> std::path::PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(std::path::PathBuf::from))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let d = base.join(name);
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// A directory of list files, read the way `gx-bench --decks <dir>` reads
/// real ones: the test writes two lists into its own scratch directory (no
/// environment variable decides whether it runs). Deck 0 of the generated
/// decks is a complete list; the second is deck 1 with its last line an
/// unknown name, so one list resolves fully and one has an unresolved line.
#[test]
fn deck_lists_are_read_from_a_directory() {
    let Some((p, n, c)) = data() else {
        return skip();
    };
    let dir = scratch("playable-lists");
    let good = text_of(c, 0);
    let mut bad = text_of(c, 1);
    let cut = bad.trim_end().rfind('\n').expect("a last line");
    let count = bad[cut..]
        .split_whitespace()
        .next()
        .unwrap_or("1")
        .to_owned();
    bad.truncate(cut + 1);
    bad += &format!("{count} Zzyzx Nonesuch Qwop\n");
    std::fs::write(dir.join("a-good.txt"), &good).expect("write");
    std::fs::write(dir.join("b-bad.txt"), &bad).expect("write");
    let cli = names::Cli::parse(&[dir.to_string_lossy().into_owned()]).expect("a directory");
    assert_eq!(cli.files.len(), 2, "its two .txt files, sorted");
    let mut rep = Reporter::new(p);
    let mut decks = Vec::new();
    for f in &cli.files {
        let (stem, lines) = names::read_list(n, f).unwrap_or_else(|e| panic!("{e}"));
        decks.push(rep.report(&stem, &lines));
    }
    let [a, b] = &decks[..] else {
        panic!("two reports")
    };
    assert_eq!((a.name.as_str(), b.name.as_str()), ("a-good", "b-bad"));
    assert_eq!(a.size, 100);
    assert!(
        a.unresolved.is_empty() && a.playable(),
        "{}",
        render(a, false)
    );
    assert_eq!(b.size, 100);
    assert_eq!(b.unresolved.len(), 1, "{}", render(b, false));
    assert_eq!(
        b.unresolved[0].0,
        bad.lines().count() as u32,
        "its line number"
    );
    assert!(!b.playable());
    let s = Summary::of(&decks);
    assert_eq!(s.clear, 1, "the good list needs nothing");
}

/// `render_run` prints `approx=N` after `stalls=` without failing on it, and
/// `json` appends `mana_approx` and `mana_approx_max` after `stalls`.
#[test]
fn run_report_and_json_include_mana_approx() {
    let run = SeedRun {
        seed: 7,
        turns: 12,
        decisions: 40,
        casts: 9,
        commander_casts: 2,
        over: true,
        winners: 0b0010,
        losses: vec![(0, "life")],
        stalls: 0,
        mana_approx: 11,
        mana_approx_max: 3,
        repl_max: 7,
        control_max: 96,
        allocs: 0,
        families: vec!["vanilla"],
    };
    let text = names::render_run(&run);
    assert!(text.contains("stalls=0 approx=11 allocs=0"), "{text}");
    assert!(!text.contains("FAIL"), "mana_approx is report-only: {text}");
    let doc = json(&[], &Summary::default(), &[run]);
    assert!(
        doc.contains("\"stalls\":0,\"mana_approx\":11,\"mana_approx_max\":3,\"repl_max\":7,\"control_max\":96,\"allocs\":0"),
        "{doc}"
    );
}

/// A list the deck check refuses (CR 903.5b: a nonbasic card twice, `Copies`)
/// is not counted clear, though every card compiles; one it passes is.
#[test]
fn refused_list_is_not_counted_clear() {
    let ok = DeckReport {
        name: "ok".into(),
        check: Some(Ok(())),
        ..DeckReport::default()
    };
    let twice = DeckReport {
        name: "twice".into(),
        check: Some(Err(("Copies".into(), Some("nonbasic".into())))),
        ..DeckReport::default()
    };
    let rows: [(&[&DeckReport], usize, Option<&str>); 3] = [
        (&[&ok], 1, None),
        (&[&ok, &twice], 1, Some("refused: Copies")),
        (&[&twice], 0, Some("refused: Copies")),
    ];
    for (decks, clear, line) in rows {
        let owned: Vec<DeckReport> = decks.iter().map(|d| (*d).clone()).collect();
        assert_eq!(Summary::of(&owned).clear, clear);
        assert_eq!(
            owned.last().and_then(DeckReport::refused).as_deref(),
            line
        );
    }
}
