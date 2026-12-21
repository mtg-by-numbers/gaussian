//! `gx_run::faults` on real games: a clean seed reports no fault, and a
//! mutant that drops the last option of a one-entry list is found, with the
//! seed and decision that replay it. The card data must be present.

gx_alloc::install!();

use gx_core::control::Decision;
use gx_log::trace::{Head, Recorder};
use gx_run::consequence;
use gx_run::faults::{self, Kind};
use gx_run::pair::game;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, FullLogError, FullMark, StagedLog};

const CAP: u64 = 300;

#[test]
fn a_list_with_its_last_option_dropped_is_an_empty_list_fault() {
    let t = game::fixed().expect("the pinned card release is present");
    let clean = faults::play(&t, 1, CAP, &|_, _| {}).expect("plays");
    assert!(clean.decisions > 50, "{} decisions", clean.decisions);
    assert_eq!(clean.fault, None, "{:?}", clean.fault);

    // The mutant: the last option of every list is dropped, so a list with one
    // entry is posed empty.
    let mutant = |_: &_, codes: &mut Vec<u32>| {
        if codes.len() == 1 {
            codes.pop();
        }
    };
    let run = faults::play(&t, 1, CAP, &mutant).expect("plays");
    let f = run.fault.clone().expect("an empty list is a fault");
    assert_eq!(f.kind, Kind::Empty);
    assert_eq!((f.seed, f.decision), (1, run.decisions));
    assert!(f.line().starts_with("fault empty-list seed=1 decision="), "{}", f.line());
    let text = faults::report(&[run]);
    assert!(text.contains("1 empty-list, 0 exec-error"), "{text}");
}

#[test]
fn another_stall_is_told_with_its_seed_decision_and_reason() {
    let stall = faults::Stall { seed: 7, decision: 12, reason: "Halt".into() };
    assert_eq!(stall.line(), "stall seed=7 decision=12 Halt");
    let run = faults::Run { decisions: 12, fault: None, stalled: Some(stall) };
    let text = faults::report(&[run]);
    assert!(text.starts_with("stall seed=7 decision=12 Halt\n"), "{text}");
    assert!(text.contains("1 other stalls"), "{text}");
}

#[test]
fn a_question_whose_every_answer_gives_one_position_is_listed() {
    let t = game::fixed().expect("the pinned card release is present");
    let clean = consequence::sample(&t, 1, CAP, 1, 6, &|_, i| i).expect("plays");
    assert!(clean.probed > 5, "{} probed", clean.probed);
    assert!(clean.quiet.len() < clean.probed as usize, "{:?}", clean.quiet);

    // The wrong engine: every answer is applied as the first, so no question has a consequence.
    let mutant = consequence::sample(&t, 1, CAP, 1, 6, &|_, _| 0).expect("plays");
    assert_eq!(mutant.quiet.len() as u64, mutant.probed, "{:?}", mutant.quiet);
    assert!(mutant.quiet.len() > clean.quiet.len());
    let text = consequence::report(&[mutant]);
    assert!(text.contains("quiet n="), "{text}");
    assert!(text.contains("first seed=1 decision="), "{text}");
}

#[test]
fn the_order_of_triggers_is_an_allowed_kind_with_its_reason() {
    use gx_run::consequence::{ALLOWED, Key, Quiet, Sampled};
    assert!(ALLOWED.iter().all(|a| !a.reason.is_empty()));
    let key = Key { ask: "TriggerOrder Plain".into(), frame: "TriggerOrder".into(), card: String::new() };
    let q = |allowed| Quiet { key: key.clone(), allowed, seed: 3, decision: 9, options: 2 };
    let run = Sampled { decisions: 10, probed: 2, quiet: vec![q(Some("trigger-order")), q(None)] };
    let text = consequence::report(&[run]);
    let (open, kept) = text.split_once("allowed=").expect("allowed line");
    assert!(open.starts_with("quiet n=1"), "{text}");
    assert!(kept.contains("CR 603.3b") && text.contains("2 quiet (1 not allowed)"), "{text}");
}

/// A directory of this test run's own, removed when the test ends, pass or fail.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        Dir(std::env::temp_dir().join(format!("gx-trace-soak-{}-{name}", std::process::id())))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every decision a game posed with its legal list, in order: what the next answer is
/// drawn from, so two games with the same sequence are the same game.
type Asked = std::cell::RefCell<Vec<(Decision, Vec<u32>)>>;

/// A traced game is the game: the event trace (`gx_log::trace`, under the `Full` journal
/// and a ring that can refuse a rollback) changes no decision and no legal list, up to
/// the game's end, and a seat that concedes between two answers leaves in both (CR
/// 104.3a). The game has a rollback under the trace and a concession the engine puts
/// off. The trace brackets the departure and the step after it apart.
///
/// Kills: a traced game that differs from the untraced one after its first decisions (a
/// log that refuses the rollback the game makes; a hook that answers for the engine),
/// which a comparison of decision counts at the cap does not see.
#[test]
fn a_traced_game_with_concessions_is_the_untraced_game() {
    let t = game::fixed().expect("the pinned card release is present");
    let dir = Dir::new("same");
    let plain = faults::Opts { concede: 40, ..faults::Opts::default() };
    let traced = faults::Opts { trace: Some(&dir.0), ..plain };
    let (asked_a, asked_b) = (Asked::default(), Asked::default());
    let note = |to: &Asked, d: &Decision, codes: &Vec<u32>| to.borrow_mut().push((*d, codes.clone()));
    let a = faults::play_with(&t, 1, 20_000, &|d, c| note(&asked_a, d, c), &plain).expect("plays");
    let b = faults::play_with(&t, 1, 20_000, &|d, c| note(&asked_b, d, c), &traced).expect("plays");
    assert_eq!(a, b, "the same run, traced or not");
    assert!(a.decisions > 100 && asked_a.borrow().len() as u64 == a.decisions, "{a:?}");
    assert!(*asked_a.borrow() == *asked_b.borrow(), "the same decisions and legal lists");
    let path = dir.0.join("fixed").join("s000001-random-c40.ndjson");
    let text = std::fs::read_to_string(&path).expect("the trace");
    let count = |what: &str| text.matches(what).count() as u64;
    assert!(text.starts_with("{\"t\":\"trace\",\"v\":2,\"harness\":\"soak\",\"id\":\"decks=fixed seed=1 policy=random cap=20000 concede=40 standins=0\",\"seats\":4"), "{}", &text[..200]);
    // The game ended (three seats conceded), so the whole game was compared.
    assert!(text.ends_with("\"why\":\"over\"}\n"), "{}", &text[text.len() - 80..]);
    assert_eq!(count(",\"o\":\"apply\",\"idx\":"), b.decisions);
    assert_eq!(count("{\"t\":\"dec\","), count(",\"o\":\"decision\"}"), "a dec line per call that ends at a decision");
    assert_eq!(count("\"k\":\"SeatLeaves\",\"ca\":1,"), 3, "three concessions end a four-seat game");
    // The log went back over rows once (the game the plain run plays has that rollback too),
    // and one concession was put off.
    let cut = text.lines().find(|l| l.starts_with("{\"t\":\"rb\"")).expect("a rollback");
    assert!(!cut.ends_with(",\"drop\":0}"), "{cut}");
    assert!(count(",\"o\":\"blocked\"}") >= 1, "a concession put off");
    // Each departure is a `leave` call that ends `ok`, then a `step` call of its own.
    let lines: Vec<&str> = text.lines().collect();
    let leaves: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].contains(",\"o\":\"leave\",\"mask\":")).collect();
    assert!(leaves.len() >= 3, "{} leave calls", leaves.len());
    for at in leaves {
        let ret = at + lines[at..].iter().position(|l| l.starts_with("{\"t\":\"ret\"")).expect("its ret");
        if lines[ret].ends_with(",\"o\":\"blocked\"}") {
            assert_eq!(ret, at + 1, "a concession put off writes no row");
        } else {
            assert!(lines[ret].ends_with(",\"o\":\"ok\"}"), "{}", lines[ret]);
            assert!(lines[at..ret].iter().any(|l| l.contains("\"k\":\"SeatLeaves\"")), "the departure is the leave call's");
            assert!(lines[ret + 1].ends_with(",\"o\":\"step\"}"), "then the step: {}", lines[ret + 1]);
        }
    }
}

/// Two tables whose lists have names (not numbers) write to two folders, each named in
/// its header's `id`, and no list's name is written; a table of numbered lists is named by
/// the numbers.
/// Kills: one name for every table of named lists (the second game's file replaces the
/// first's, and the header replays neither).
#[test]
fn two_tables_of_named_lists_write_two_traces_and_no_name() {
    let dir = Dir::new("tables");
    let o = faults::Opts { trace: Some(&dir.0), ..faults::Opts::default() };
    let named = |stems: [&str; 4]| {
        let mut t = game::fixed().expect("the pinned card release is present");
        t.source = game::Source::Lists(stems.iter().map(|s| (*s).to_owned()).collect());
        t
    };
    let tables = [
        named(["deck-a", "deck-b", "deck-c", "deck-d"]),
        named(["deck-e", "deck-f", "deck-g", "deck-h"]),
        named(["deck-ad", "eck-b", "deck-c", "deck-d"]),
        named(["001", "deck-b", "003", "004"]),
        named(["001", "002", "003", "004"]),
    ];
    for t in &tables {
        faults::play_with(t, 1, 30, &|_, _| (), &o).expect("plays");
    }
    let mut folders: Vec<String> = std::fs::read_dir(&dir.0).expect("the trace folder").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    folders.sort();
    assert_eq!(folders.len(), 5, "a folder per table: {folders:?}");
    assert_eq!(folders[0], "001+002+003+004");
    for folder in &folders {
        let text = std::fs::read_to_string(dir.0.join(folder).join("s000001-random.ndjson")).expect("the table's trace");
        let head = text.lines().next().expect("a header");
        assert!(head.contains(&format!("\"id\":\"decks={folder} seed=1 policy=random cap=30 ")), "{head}");
        assert!(!text.contains("deck-"), "a list's name is written: {head}");
        assert!(text.ends_with("\"why\":\"cap\"}\n"), "the whole game is in its own file");
    }
    for folder in &folders[1..] {
        let hex = folder.strip_prefix("lists-").unwrap_or_else(|| panic!("{folder}"));
        assert!(hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "{folder}");
    }
}

/// A log that counts what it is told and can refuse to go back.
#[derive(Default)]
struct Told {
    rows: u64,
    staged: u32,
    refuse: bool,
    checked: std::cell::Cell<u32>,
}

impl FullLog for Told {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, _ev: &Event) {
        self.rows += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark { ring_tail: self.rows, ..FullMark::ZERO }
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.checked.set(self.checked.get() + 1);
        match mark.ring_tail > self.rows {
            true => Err(FullLogError::Ahead { mark: mark.ring_tail, tail: self.rows }),
            false => Ok(()),
        }
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        if self.refuse {
            return Err(FullLogError::Ahead { mark: mark.ring_tail, tail: self.rows });
        }
        self.rows = mark.ring_tail;
        Ok(())
    }
}

impl StagedLog for Told {
    fn stage(&mut self, _ev: &Event, _words: &[u16]) {
        self.staged += 1;
    }
}

/// The tap hands every call on to the log it wraps, and writes a rollback line only for
/// a rollback the wrapped log made.
/// Kills: a staged payload kept from the wrapped log, an `rb` line written before the
/// wrapped log refuses (a reader would cut rows the game kept), and a `check` the tap
/// answers itself.
#[test]
fn the_tap_hands_every_call_on_and_writes_only_the_rollbacks_made() {
    let dir = Dir::new("tap");
    let path = dir.0.join("tap.ndjson");
    let head = Head { harness: "test", id: "tap", seats: 4, point: "" };
    let rec = Recorder::create(&path, &head).expect("the trace file opens");
    let mut tap = faults::Tap { inner: Told::default(), rec };
    let ev = Event::new(EventKind::MarkOpen, 0);
    tap.append(&ev);
    let mark = tap.mark();
    tap.staged().expect("a tap takes staged payloads").stage(&ev, &[7, 8]);
    tap.append(&ev);
    tap.append(&ev);
    assert_eq!((tap.inner.rows, tap.inner.staged, tap.rec.rows()), (3, 1, 3));
    // `check` is the wrapped log's answer: a mark at a kept row holds, one ahead of the rows does not.
    let ahead = FullMark { ring_tail: 9, ..mark };
    assert!(tap.check(mark).is_ok() && tap.check(ahead).is_err());
    assert_eq!(tap.inner.checked.get(), 2);
    tap.inner.refuse = true;
    assert!(tap.restore(mark).is_err());
    assert_eq!(tap.rec.rows(), 3, "a refused rollback cuts no row");
    tap.inner.refuse = false;
    tap.restore(mark).expect("goes back");
    assert_eq!((tap.inner.rows, tap.rec.rows()), (1, 1));
    drop(tap);
    let text = std::fs::read_to_string(&path).expect("the trace");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[2], "{\"t\":\"e\",\"i\":1,\"k\":\"MarkOpen\",\"stn\":2,\"st\":[7,8]}");
    assert_eq!(lines[4..], ["{\"t\":\"rb\",\"ln\":1,\"to\":1,\"drop\":2}", "{\"t\":\"end\",\"ln\":2,\"rows\":1,\"why\":\"\"}"]);
}
