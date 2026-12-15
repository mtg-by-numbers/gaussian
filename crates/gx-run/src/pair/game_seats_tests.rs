//! Tests for `pair --game-seats S` (issue #4180).

use std::collections::BTreeSet;
use std::path::Path;

use gx_policy::Policies;

use super::game::{self, N, Played};
use super::seats::{deck_shift, listed_at, seat_of};
use super::{record, stats};

fn parse(line: &str) -> Result<super::Args, String> {
    let argv: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    super::parse(&argv)
}

fn run_to(line: &str, out: &str) -> String {
    let _ = std::fs::remove_file(out);
    let mut argv: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    argv.extend(["--commit", "test", "--out", out].map(str::to_owned));
    super::run(&argv, &Policies::builtin()).expect("pair run succeeds");
    let text = std::fs::read_to_string(out).expect("result written");
    let _ = std::fs::remove_file(out);
    text
}

fn body(doc: &str) -> String {
    doc.lines()
        .filter(|l| !l.starts_with("  \"command\""))
        .fold(String::new(), |a, b| a + b + "\n")
}

#[test]
fn two_seat_nulls_and_scoring() {
    assert_eq!(stats::nulls(2), (0.5, 1.5));
    assert_eq!(stats::nulls(3), (1.0 / 3.0, 2.0));
    assert_eq!(stats::nulls(4), (0.25, 2.5));
    let chk = |seats, over, winners, left, left_at, sh, pl| {
        let g = Played {
            decisions: 50,
            over,
            capped: !over,
            winners,
            left,
            left_at,
            seats,
        };
        assert_eq!((stats::shares(&g), stats::places(&g)), (sh, pl));
    };
    let (n, s0, s1) = (None, [1., 0., 0., 0.], [0., 1., 0., 0.]);
    let (dr, p3) = ([0.5, 0.5, 0., 0.], [1. / 3., 1. / 3., 1. / 3., 0.]);
    let (at1, at2) = ([n, Some(20), n, n], [Some(15), n, n, n]);
    let (at3, at4) = ([Some(30), Some(30), n, n], [n, Some(50), Some(30), n]);
    let at5 = [Some(40), Some(40), Some(40), n];
    chk(2, true, 1, 2, at1, s0, [1., 2., 0., 0.]);
    chk(2, true, 2, 0b1101, at2, s1, [2., 1., 0., 0.]);
    chk(2, false, 0, 0, [n; N], dr, [1.5, 1.5, 0., 0.]);
    chk(2, true, 0, 3, at3, dr, [1.5, 1.5, 0., 0.]);
    chk(3, true, 1, 6, at4, s0, [1., 2., 3., 0.]);
    chk(3, true, 0, 7, at5, p3, [2., 2., 2., 0.]);
}

#[test]
fn cli_lists_and_rotations_at_every_seat_count() {
    let b = "--seeds 1..2 --commit x";
    let t = "--candidate hbot --field heuristic";
    let def = parse(&format!("{b} {t}")).unwrap();
    assert_eq!((def.game_seats, def.rotations), (4, 4));
    for s in 2..=N {
        let a = parse(&format!("{b} {t} --game-seats {s}")).unwrap();
        assert_eq!((a.game_seats, a.rotations), (s, s));
    }
    for ok in [
        format!("{b} {t} --game-seats 2 --rotations 1"),
        format!("{b} --seats hbot,hbot --game-seats 2"),
        format!("{b} --seats hbot,hbot --game-seats 2 --seats-self-check"),
        format!("{b} {t} --game-seats 2 --lists d --decks a,b"),
    ] {
        assert!(parse(&ok).is_ok(), "{ok}");
    }
    for sfx in ["1", "5", "abc", "2 --rotations 3", "2 --lists d --decks a"] {
        assert!(parse(&format!("{b} {t} --game-seats {sfx}")).is_err());
    }
    assert!(parse(&format!("{b} {t} --game-seats 2 --lists d --decks a,b,c")).is_err());
    let bad = [
        "--self-check hbot --game-seats 2 --rotations 1",
        "--seats hbot,hbot",
        "--seats hbot,hbot,hbot --game-seats 2",
        "--seats hbot,heuristic --game-seats 2 --seats-self-check",
        "--seats hbot,hbot --game-seats 2 --seats-self-check --rotations 1",
    ];
    for sfx in bad {
        assert!(parse(&format!("{b} {sfx}")).is_err(), "{sfx}");
    }
    for s in 2..=N {
        for i in 0..s {
            let mut v: Vec<_> = (0..s).map(|r| seat_of(i, r, s)).collect();
            v.sort_unstable();
            assert_eq!(v, (0..s).collect::<Vec<_>>());
            assert!((0..s).all(|r| listed_at(seat_of(i, r, s), r, s) == i));
        }
        for seed in [0u64, 1, 2, 3, 42, u64::MAX] {
            let set: BTreeSet<_> = (0..s).map(|r| deck_shift(seed, r, s)).collect();
            assert_eq!(set.len(), s);
        }
        let set: BTreeSet<_> = (1..=s as u64).map(|sd| deck_shift(sd, 0, s)).collect();
        assert_eq!(set.len(), s);
    }

    let chk = |dir: &str, stems: &[&str], decks: Option<&[String]>, s: usize, want: &str| {
        let p = Path::new(dir);
        let _ = std::fs::remove_dir_all(p);
        std::fs::create_dir_all(p).unwrap();
        for st in stems {
            std::fs::write(p.join(format!("{st}.ids.tsv")), "").unwrap();
        }
        let err = game::lists_for(p, decks, s, false).err().unwrap();
        assert!(err.contains(want), "{err}");
        let _ = std::fs::remove_dir_all(p);
    };
    let ab = ["a", "b"].map(str::to_owned);
    let (l2, l3) = ("target/pair-tests/l2", "target/pair-tests/l3");
    chk(l2, &["a", "b"], None, 4, "found 2");
    chk(l2, &["a", "b"], None, 2, "one commander");
    chk(l3, &["a", "b", "c"], None, 2, "name 2 with --decks");
    chk(l3, &["a", "b", "c"], Some(&ab), 2, "one commander");
}

#[test]
fn two_seat_end_to_end_nulls_rotations_and_records() {
    let wn = "\"win_share\": {\"mean\": 0.5, \"lo\": 0.5, \"hi\": 0.5, \"null\": 0.5,";
    let pn = "\"place\": {\"mean\": 1.5, \"lo\": 1.5, \"hi\": 1.5, \"null\": 1.5,";

    let cmd = "--self-check hbot --game-seats 2 --seeds 1..1 --cap 150";
    let two = run_to(cmd, "target/pair-tests/gs2-self.json");
    assert!(two.contains("\"seats\": 2,") && two.contains("\"games\": 2,"));
    assert!(two.contains("\"per_deck\": [0, 0]") && two.contains(wn) && two.contains(pn));
    assert_eq!(two.matches("\"seat\":").count(), 2);

    let cmd = "--seats hbot,hbot --seats-self-check --game-seats 2 --seeds 1..1 --cap 150";
    let pod = run_to(cmd, "target/pair-tests/gs2-pod.json");
    assert!(pod.contains("\"kind\": \"seats\"") && pod.contains("\"seats\": 2,"));
    assert_eq!((pod.matches(wn).count(), pod.matches(pn).count()), (2, 2));

    let cmd = "--candidate hbot --field heuristic --game-seats 2 --rotations 1 --seeds 1..2";
    let r1 = run_to(&format!("{cmd} --cap 100"), "target/pair-tests/gs2-r1.json");
    assert!(r1.contains("\"seats\": 2,") && r1.contains("\"games\": 2,"));
    assert!(r1.contains("\"null\": 0.5,") && r1.contains("\"null\": 1.5,"));

    let t = game::fixed().unwrap().with_seats(2).unwrap();
    let rec_run = |dir: &str, args: &str| {
        let _ = std::fs::remove_dir_all(dir);
        let (a, o) = (format!("{args} --record {dir}"), format!("{dir}/out.json"));
        run_to(&a, &o);
        let r = gx_log::game::read(&std::fs::read(format!("{dir}/out.gxgame")).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        r
    };
    let a2 = "--seats hbot,hbot --game-seats 2 --seeds 1..1 --cap 150";
    let rec = rec_run("target/pair-tests/gs2-rot2", a2);
    let starts: BTreeSet<_> = rec.games.iter().map(|g| g.marks[0].hash).collect();
    assert_eq!((rec.header.decks.len(), rec.header.arms.len()), (2, 2));
    assert_eq!((rec.games.len(), starts.len()), (2, 2));
    record::check(&rec.header, &t, "test").unwrap();
    for g in &rec.games {
        assert_eq!(g.place2.len(), 2);
        record::replay(&t, &rec.header, g).unwrap();
    }

    let cz = gx_state::zone::command(N);
    let cmd_of = |s: u64| {
        let live = game::Live::begin_rotated(&t, s, deck_shift(s, 0, 2)).unwrap();
        let sl = live
            .g
            .slots
            .iter()
            .find(|sl| sl.owner() == 0 && sl.zone == cz && sl.card != 0);
        sl.unwrap().card
    };
    assert_eq!((1..=2u64).map(cmd_of).collect::<BTreeSet<_>>().len(), 2);
    let a1 = "--seats hbot,hbot --game-seats 2 --rotations 1 --seeds 1..2 --cap 100";
    let rec1 = rec_run("target/pair-tests/gs2-rot1", a1);
    assert_eq!(rec1.games.len(), 2);
    for g in &rec1.games {
        record::replay(&t, &rec1.header, g).unwrap();
    }

    let dt = "target/pair-tests/gs2-tr";
    let _ = std::fs::remove_dir_all(dt);
    let pt = "--seats search-tree-4,search-tree-4 --game-seats 2 --rotations 1 --seeds 1..1";
    let at = format!("{pt} --cap 150 --train-record {dt} --train-all-seats");
    run_to(&at, &format!("{dt}/out.json"));
    let bytes = std::fs::read(format!("{dt}/out.gxtrain.zst")).unwrap();
    assert!(gx_log::train::is_zstd(&bytes));
    gx_log::train::inspect(&bytes).unwrap();
    let tr = gx_log::train::read(&bytes).unwrap();
    let (r, samples) = (&tr.games[0].result, &tr.games[0].samples);
    assert_eq!((tr.header.seats, tr.games.len()), (2, 1));
    assert_eq!((r.place2.len(), r.shares.len(), r.left.len()), (2, 2, 2));
    assert!(!samples.is_empty() && samples.iter().all(|s| s.seat < 2 && s.value.len() == 2));
    let _ = std::fs::remove_dir_all(dt);
}

#[test]
fn four_seat_output_is_byte_identical_with_and_without_flag() {
    let base = "--candidate hbot --field heuristic --seeds 1..1 --cap 400";
    let a = run_to(base, "target/pair-tests/f4-a.json");
    let b4 = format!("{base} --game-seats 4");
    assert_eq!(body(&a), body(&run_to(&b4, "target/pair-tests/f4-b.json")));
    assert!(a.contains("\"seats\": 4,") && a.contains("\"games\": 4,"));
    assert!(a.contains("\"per_deck\": [0, 0, 0, 0]") && a.contains("\"null\": 0.25,"));
    assert!(a.contains("\"null\": 2.5,") && a.matches("\"seat\":").count() == 4);
    let pod = "--seats hbot,heuristic,hbot,heuristic --seeds 1..1 --cap 400";
    let c = run_to(pod, "target/pair-tests/f4-c.json");
    let d4 = format!("{pod} --game-seats 4");
    assert_eq!(body(&c), body(&run_to(&d4, "target/pair-tests/f4-d.json")));
}

/// A card has one key in every pairing, though its number in the program
/// changes, and a `rows/4` training record is the `rows/2` one but for the
/// card cells.
#[test]
fn card_keys_do_not_depend_on_the_pairing() {
    let c = gx_bench::real_cmdr::load_fixed().unwrap_or_else(|_| panic!("the card release"));
    let dir = std::path::Path::new("target/pair-tests/keys");
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let id = |card: u16| &c.oracle_ids[usize::from(card) - 1];
    for (k, stem) in ["a", "b", "c"].into_iter().enumerate() {
        let mut t = format!("1\t{}\tcommander\n", id(c.commanders[k]));
        for &card in &c.decks[k] {
            t += &format!("1\t{}\tdeck\n", id(card));
        }
        std::fs::write(dir.join(format!("{stem}.ids.tsv")), t).unwrap();
    }
    let pairing = |a: &str, b: &str| {
        let stems = [a.to_owned(), b.to_owned()];
        game::lists_for(dir, Some(&stems), 2, false).unwrap()
    };
    let (ab, bc) = (pairing("a", "b"), pairing("b", "c"));
    let (x, y) = (&ab.decks[1], &bc.decks[0]);
    assert_eq!(x.len(), y.len());
    assert!(x.iter().zip(y).any(|(p, q)| p != q), "other card numbers");
    for (k, (&p, &q)) in x.iter().zip(y).enumerate() {
        let want = gx_encode::facts::card_key(id(c.decks[1][k]));
        assert_eq!((ab.facts.key(p), bc.facts.key(q)), (want, want), "card {k}");
    }

    let record = |enc: &str| {
        let base = "--seats search-tree-4,search-tree-4 --game-seats 2 --rotations 1 --seeds 1..1";
        let at = dir.join(enc.replace('/', "-"));
        let at = at.to_string_lossy();
        let more = format!("--cap 150 --train-record {at} --train-all-seats --train-encoder {enc}");
        run_to(&format!("{base} {more}"), &format!("{at}/out.json"));
        let bytes = std::fs::read(format!("{at}/out.gxtrain.zst")).unwrap();
        assert!(gx_log::train::is_zstd(&bytes));
        gx_log::train::read(&bytes).unwrap()
    };
    let (two, four) = (record("rows/2"), record("rows/4"));
    let t = game::fixed().unwrap();
    let (game_w, seat_w, w) = (7, 21, 30);
    let mut keyed = 0;
    for (p, q) in two.games[0].samples.iter().zip(&four.games[0].samples) {
        let (mut want, at) = (p.cells.clone(), game_w + usize::from(p.rows[1]) * seat_w);
        for row in want[at..].chunks_mut(w).take(usize::from(p.rows[2])) {
            row[2] = t.facts.key(row[2] as u16);
            keyed += u32::from(row[2] != 0);
        }
        assert_eq!(want, q.cells);
        assert_eq!((&p.rows, &p.cands, &p.value), (&q.rows, &q.cands, &q.value));
    }
    assert_eq!(two.games[0].samples.len(), four.games[0].samples.len());
    assert!(keyed > 100, "{keyed} known cards");
    let _ = std::fs::remove_dir_all(dir);
}
