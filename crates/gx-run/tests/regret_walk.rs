//! The `regret` tool's walk (`gx_run::judge::walk`, regret R1b) on a real
//! recorded game: the judged points are `leaf_screen`'s, with its truths; the
//! walk is deterministic and its document reads back to the same rows; a
//! record the engine plays differently is refused by name before any point is
//! judged. The card data must be present.

gx_alloc::install!();

use gx_log::game::{Game, Header, Refused, read};
use gx_run::judge::walk::{self, Row, Select, Spec};
use gx_run::judge::{self, Playouts, candidates, doc};
use gx_run::pair::game::{self, Live, Tables};
use gx_run::pair::record;
use gx_search::sim::walk::searched;

const CAP: u64 = 3000;
const COMMIT: &str = "test-commit";
const SEED: u64 = 2;

fn path(name: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    dir.join(format!("gx-run-{name}-{}.gxgame", std::process::id()))
}

/// `hbot` at every seat, seed [`SEED`], recorded and read back.
fn recorded(t: &Tables, name: &str) -> (Header, Game) {
    let arms4 = ["hbot", "hbot", "hbot", "hbot"].map(String::from);
    let p = path(name);
    let w = record::Writer::create(&p, &record::header(t, COMMIT, arms4, CAP)).expect("file");
    let mut w = record::Sinks::game(w);
    let mut arms = judge::seats("hbot", t, SEED).expect("hbot");
    record::play(t, SEED, 1, &mut arms, CAP, &mut w).expect("no stall");
    w.finish().expect("written");
    let bytes = std::fs::read(&p).expect("read back");
    let _ = std::fs::remove_file(&p);
    let mut r = read(&bytes).expect("a gxgame/1 file");
    (r.header, r.games.remove(0))
}

fn spec() -> Spec<'static> {
    Spec {
        playouts: Playouts {
            policy: "hbot",
            worlds: 2,
            cap: 10_000,
        },
        reference: Some("hbot"),
        salt: 0,
        signals: false,
    }
}

const SEL: Select = Select {
    seats: 0xF,
    rotations: 0xF,
    kinds: 0xF,
    every: 40,
    max: 2,
};

fn walked(t: &Tables, h: &Header, g: &Game) -> Vec<Row> {
    let mut rows = Vec::new();
    walk::walk(t, h, g, &SEL, &spec(), &mut [], &mut rows).expect("walks");
    rows
}

/// `leaf_screen`'s sibling points of the self-play game: hbot answers every
/// seat and the judge values its candidates, as the screen does.
fn screened(t: &Tables, p: &Playouts<'_>) -> Vec<(u64, Vec<u16>, Vec<Option<f64>>)> {
    let mut live = Live::begin(t, SEED).expect("begins");
    // The game seed, as the screen asks with it: game SEED's hashed number.
    let seed = live.seed;
    let mut pols = judge::seats("hbot", t, seed).expect("hbot");
    let (mut prev, mut points, mut out) = (None, 0u64, Vec::new());
    while live.decisions < CAP {
        let codes = live.codes(t);
        let seat = usize::from(live.dec.answerer);
        let base = live.ask(t, seed, &mut *pols[seat], &codes);
        let last: Option<gx_core::control::Decision> = prev.replace(live.dec);
        if searched(&live.dec, last.map(|p| (p.kind, p.answerer, p.frame))) {
            points += 1;
            let cands = candidates(&codes, base);
            if points.is_multiple_of(SEL.every) && out.len() < 2 && cands.len() >= 2 {
                let truth = judge::playouts(p, t, seed, &mut live, &cands).truth();
                out.push((live.decisions, cands, truth));
            }
        }
        if !live.apply(t, base).expect("applies") {
            break;
        }
    }
    out
}

#[test]
fn the_walk_judges_leaf_screens_points_with_its_truths() {
    let t = game::fixed().expect("the pinned card release is present");
    let (h, g) = recorded(&t, "regret-points");
    let rows = walked(&t, &h, &g);
    assert_eq!(rows.len(), 2, "two points at every 40th, max 2");
    let screen = screened(&t, &spec().playouts);
    for (r, (k, cands, truth)) in rows.iter().zip(&screen) {
        assert_eq!(r.k, *k);
        assert_eq!((r.seed, r.rotation, r.arm), (SEED, 1, ((r.seat + 3) % 4)));
        let ours: Vec<u16> = r.cands.iter().map(|c| c.index).collect();
        assert_eq!(
            &ours[..cands.len()],
            &cands[..],
            "the recorded choice first"
        );
        let v: Vec<Option<f64>> = r.cands.iter().map(|c| c.v).take(cands.len()).collect();
        assert_eq!(
            &v, truth,
            "decision {k}: the judge's values are the screen's truths"
        );
        assert!(r.reference.is_some() && r.regret.is_some(), "{r:?}");
        assert_eq!(r.class.split('.').count(), 4, "{}", r.class);
    }

    // The document reads back to the same rows.
    let d = doc::Doc {
        commit: COMMIT.to_owned(),
        files: vec!["x.gxgame".to_owned()],
        games: 1,
        arms: vec!["hbot".to_owned()],
        rows: rows
            .iter()
            .map(|r| Row {
                arm: 0,
                ..r.clone()
            })
            .collect(),
        ..doc::Doc::default()
    };
    let text = doc::write(&d);
    let back = doc::read(&text).expect("reads");
    assert_eq!(doc::write(&back), text);
    for (a, b) in back.rows.iter().zip(&d.rows) {
        assert_eq!(
            (a.k, &a.class, a.cands.len()),
            (b.k, &b.class, b.cands.len())
        );
    }

    // Salted worlds are other worlds.
    let mut salted = Vec::new();
    let s = Spec { salt: 7, ..spec() };
    walk::walk(&t, &h, &g, &SEL, &s, &mut [], &mut salted).expect("walks");
    assert_eq!(salted.len(), rows.len());
    assert_ne!(salted, rows);
}

#[test]
fn a_record_the_engine_plays_differently_is_refused_before_judging() {
    let t = game::fixed().expect("the pinned card release is present");
    let (h, g) = recorded(&t, "regret-refused");
    let mut bent = g.clone();
    let m = bent.marks.len() / 2;
    bent.marks[m].hash ^= 1;
    let mut rows = Vec::new();
    let why = walk::walk(&t, &h, &bent, &SEL, &spec(), &mut [], &mut rows).expect_err("refused");
    let turn = bent.marks[m].turn;
    assert!(why.contains(&format!("turn {turn} differs")), "{why}");
    assert!(rows.is_empty(), "nothing judged");
    assert!(matches!(
        record::check(&h, &t, "other"),
        Err(Refused::Commit { .. })
    ));
}

#[test]
fn the_default_row_refits_each_candidates_signals_to_the_leaf() {
    use gx_run::judge::signals::refit;
    use gx_search::eval::Evaluator;
    let t = game::fixed().expect("the pinned card release is present");
    let (h, g) = recorded(&t, "regret-signals");
    let s = Spec {
        playouts: Playouts {
            policy: "hbot",
            worlds: 1,
            cap: 40,
        },
        signals: true,
        ..spec()
    };
    let mut rows = Vec::new();
    walk::walk(&t, &h, &g, &SEL, &s, &mut [], &mut rows).expect("walks");
    let d = doc::Doc {
        signals: judge::signals::names().map(str::to_owned).to_vec(),
        rows: rows
            .iter()
            .map(|r| Row {
                arm: 0,
                ..r.clone()
            })
            .collect(),
        ..doc::Doc::default()
    };
    let back = doc::read(&doc::write(&d)).expect("reads");
    let w = Evaluator::default().weights();
    let mut other = w;
    other[0] = 0;
    let (mut read, mut moved) = (0, 0);
    for r in &back.rows {
        for c in &r.cands {
            let sig = c.sig.as_ref().expect("every candidate carries its signals");
            assert_eq!(refit(sig, r.seat, &w), sig.leaf, "{r:?}");
            read += usize::from(!sig.over);
            moved += usize::from(refit(sig, r.seat, &other) != sig.leaf);
        }
    }
    assert!(read > 0 && moved > 0, "{read} read, {moved} moved");
}
