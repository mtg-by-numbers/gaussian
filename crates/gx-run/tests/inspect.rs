//! `gx_run::inspect` on real four-seat games: a position opened at a decision
//! equals the game played to it, stepping one recorded decision is the next
//! position, the turn hashes up to it are equal, and a bent record is named.
//! The card data must be present.

gx_alloc::install!();

use gx_log::game::Game;
use gx_policy::Policies;
use gx_run::inspect::{self, At};
use gx_run::pair::game::{self, Live, Tables};
use gx_run::pair::{arm, record};

const CAP: u64 = 400;
const COMMIT: &str = "test-commit";

fn recorded(t: &Tables) -> (gx_log::game::Header, Game) {
    let p = Policies::builtin();
    let arms = ["hbot", "heuristic", "heuristic", "heuristic"].map(String::from);
    let h = record::header(t, COMMIT, arms, CAP);
    let mut arms4 = arm::table(&p, "hbot", "heuristic", 1, &t.book, &t.facts).expect("arms");
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("gx-run-inspect-{}-{n}.gxgame", std::process::id()));
    let mut s = record::Sinks::game(record::Writer::create(&path, &h).expect("file"));
    record::play(t, 3, 1, &mut arms4, CAP, &mut s).expect("plays");
    s.finish().expect("written");
    let bytes = std::fs::read(&path).expect("read back");
    let _ = std::fs::remove_file(&path);
    let r = gx_log::game::read(&bytes).expect("a gxgame/1 file");
    (r.header, r.games.into_iter().next().expect("one game"))
}

fn text(live: &mut Live, t: &Tables) -> String {
    format!(
        "{}\n{}{}",
        inspect::summary(live, t),
        inspect::state(live, t),
        inspect::options(live, t, 200)
    )
}

#[test]
fn a_position_opens_prints_and_steps() {
    let t = game::fixed().expect("the pinned card release is present");
    let (h, g) = recorded(&t);
    assert!(g.choices.len() > 60 && g.marks.len() > 2, "{} decisions", g.choices.len());

    // The start, a middle decision and the end all open, with every mark up to
    // them equal.
    let mid = g.choices.len() as u64 / 2;
    for at in [0, mid, g.choices.len() as u64] {
        let (_, ck) = inspect::open(&t, &h, &g, at).expect("opens");
        assert_eq!(ck.first_bad, None, "at {at}: {}", ck.line());
        assert_eq!(ck.equal, ck.compared);
        assert_eq!(ck.compared + ck.beyond, g.marks.len());
    }

    // The printed options are the posed decision's legal list, one line each.
    let (mut live, _) = inspect::open(&t, &h, &g, mid).expect("opens");
    let count = usize::from(live.dec.count);
    let shown = inspect::options(&mut live, &t, 200);
    assert_eq!(shown.lines().filter(|l| l.starts_with("  [")).count(), count, "{shown}");
    assert!(inspect::state(&mut live, &t).contains("seat 3: life"));

    // Stepping the recorded choice is the position one decision on.
    let before = text(&mut live, &t);
    let mut stepped = live.fork();
    inspect::choose(&t, &mut stepped, &[g.choices[mid as usize]]).expect("steps");
    let (mut next, _) = inspect::open(&t, &h, &g, mid + 1).expect("opens");
    assert_eq!(text(&mut stepped, &t), text(&mut next, &t));
    assert_ne!(before, text(&mut next, &t));

    // `at` forms, and the end of the record.
    assert_eq!(At::parse(&format!("turn:{}", g.marks[1].turn)).and_then(|a| a.resolve(&g)), Ok(g.marks[1].at));
    assert_eq!(At::parse("end").and_then(|a| a.resolve(&g)), Ok(g.choices.len() as u64));
    assert!(At::parse("later").is_err());
    let past = inspect::open(&t, &h, &g, g.choices.len() as u64 + 1);
    assert!(past.err().is_some_and(|e| e.starts_with("PAST_END")));
    let (mut end, _) = inspect::open(&t, &h, &g, g.choices.len() as u64).expect("opens");
    assert!(inspect::options(&mut end, &t, 40).contains("no decision") || !end.over);
    let off = inspect::choose(&t, &mut live, &[u16::MAX]);
    assert!(off.err().is_some_and(|e| e.contains("out of range")));
}

#[test]
fn a_bent_record_names_its_first_turn() {
    let t = game::fixed().expect("the pinned card release is present");
    let (h, g) = recorded(&t);
    let mut bent = g.clone();
    bent.marks[2].hash ^= 1;
    let (_, ck) = inspect::open(&t, &h, &bent, g.choices.len() as u64).expect("opens");
    let (m, _) = ck.first_bad.expect("the bent mark differs");
    assert_eq!((m.turn, ck.equal + 1), (g.marks[2].turn, ck.compared), "{}", ck.line());
    assert!(ck.line().contains("DIFFER at turn"));
    // A mark past the position is not compared.
    let (_, short) = inspect::open(&t, &h, &bent, 0).expect("opens");
    assert_eq!(short.first_bad, None);
    assert_eq!(short.beyond, g.marks.len() - 1);
}
