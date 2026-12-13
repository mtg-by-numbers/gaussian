//! `pair --batch` (`gx_run::pair::run_batch`, issue #5025): two jobs of one
//! process, with different decks and different nets, give each the document,
//! record and training file the same job gives alone (but for the paths its
//! command line names); a job that fails ends its own document with the error
//! and the next job still runs. The card data must be present.

gx_alloc::install!();

use std::path::{Path, PathBuf};

use gx_bench::real_cmdr::fixed;
use gx_infer::mlp::test_net;
use gx_policy::Policies;

fn run_pair(args: &[&str]) -> Result<(), String> {
    let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    gx_run::pair::run(&argv, &Policies::builtin())
}

/// A fresh directory under `target/`, where result files must live.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let d = base
        .join("target")
        .join("pair-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch directory");
    d
}

/// The four pinned decks as `.ids.tsv` lists `001` to `004` in `dir`.
fn lists(dir: &Path) {
    std::fs::create_dir_all(dir).expect("a lists directory");
    for k in 0..4 {
        let mut text = format!("1\t{}\tcommander\n", fixed::COMMANDERS[k]);
        for id in fixed::SPELLS[k] {
            text.push_str(&format!("1\t{id}\tmain\n"));
        }
        let basics = 99 - fixed::SPELLS[k].len();
        text.push_str(&format!("{basics}\t{}\tmain\n", fixed::BASICS[k]));
        std::fs::write(dir.join(format!("00{}.ids.tsv", k + 1)), text).expect("a list");
    }
}

/// One job's command line: its own decks, net and output directory `out`.
fn job(lists: &Path, out: &Path, which: usize, nets: &Path, record: bool) -> Vec<String> {
    let net = nets.join(format!("net{which}.gxnet"));
    let arm = format!(
        "search-tree-4[leaf=mix;net={};signals=net:value;weights=64]",
        net.display()
    );
    let dir = |d: &str| out.join(d).to_string_lossy().into_owned();
    let mut a: Vec<String> = [
        "--candidate", &arm, "--field", "hbot", "--lists", &lists.to_string_lossy(),
        "--seeds", "1..3", "--cap", "40", "--commit", "test-commit", "--live", "0",
        "--out", &dir("result.json"), "--train-record", &dir("train"),
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    if record {
        a.extend(["--record".to_owned(), dir("rec")]);
    }
    if which == 1 {
        a.extend(["--decks", "001,002,003,004"].map(str::to_owned));
    } else {
        a.extend(["--game-seats", "2", "--decks", "003,004"].map(str::to_owned));
    }
    a
}

/// The files under `dir`, by name, read whole.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).expect("a directory") {
        let p = e.expect("an entry").path();
        if p.is_dir() {
            for (n, b) in files(&p) {
                out.push((format!("{}/{n}", p.file_name().unwrap().to_string_lossy()), b));
            }
        } else {
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

fn line(argv: &[String]) -> String {
    argv.iter().map(|a| format!("'{a}'")).collect::<Vec<_>>().join(" ")
}

/// A batch of the two jobs (the four-seat one and the two-seat one) with a
/// job that cannot start before them, played `width` games at once, against
/// the same two jobs alone; `record` adds `--record`, which `--jobs` refuses.
fn same_as_alone(width: &str, record: bool) {
    if gx_run::pair::game::fixed().is_err() {
        eprintln!("skipped: the pinned card release is not linked (tools/cards/fetch.sh)");
        return;
    }
    let dir = scratch(&format!("batch{width}"));
    let (l, nets) = (dir.join("lists"), dir.join("nets"));
    lists(&l);
    std::fs::create_dir_all(&nets).unwrap();
    std::fs::write(nets.join("net1.gxnet"), test_net(7, 4, None)).unwrap();
    std::fs::write(nets.join("net2.gxnet"), test_net(9, 2, None)).unwrap();

    let (alone, batched) = (dir.join("alone"), dir.join("batched"));
    for which in [1, 2] {
        let a = job(&l, &alone.join(which.to_string()), which, &nets, record);
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        run_pair(&a).expect("the job alone");
    }
    // A job that cannot start comes first: it ends its own document, and the
    // two after it still run.
    let bad = ["--candidate", "nope", "--field", "hbot", "--seeds", "1..1", "--commit", "c",
        "--out", &batched.join("bad.json").to_string_lossy()]
    .map(str::to_owned);
    let text = format!(
        "# two jobs\n{}\n\n{}\n{}\n",
        line(&bad),
        line(&job(&l, &batched.join("1"), 1, &nets, record)),
        line(&job(&l, &batched.join("2"), 2, &nets, record)),
    );
    let failed = gx_run::pair::run_batch(&Policies::builtin(), &text, Some(width));
    assert_eq!(failed, 1);

    let doc = std::fs::read_to_string(batched.join("bad.json")).expect("the failed job's document");
    assert!(doc.starts_with("{\"kind\": \"error\"") && doc.contains("nope"), "{doc}");

    for which in ["1", "2"] {
        let (a, b) = (files(&alone.join(which)), files(&batched.join(which)));
        assert_eq!(a.iter().any(|(n, _)| n.ends_with(".gxgame")), record, "{a:?}");
        assert!(a.iter().any(|(n, _)| n.ends_with(".gxtrain")), "{a:?}");
        let names = |f: &[(String, Vec<u8>)]| f.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        assert_eq!(names(&a), names(&b), "job {which}: the same files");
        let (from, to) = (
            batched.join(which).to_string_lossy().into_owned(),
            alone.join(which).to_string_lossy().into_owned(),
        );
        for ((name, x), (_, y)) in a.iter().zip(&b) {
            // The command line names the output paths and its `--jobs`;
            // nothing else differs.
            let y = if name.ends_with(".json") {
                let text = String::from_utf8(y.clone()).unwrap().replace(&from, &to);
                text.replace(&format!(", \"--jobs\", \"{width}\""), "").into_bytes()
            } else {
                y.clone()
            };
            assert!(*x == y, "job {which}: {name} differs at {width} games at once");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_batch_job_gives_what_the_same_job_gives_alone() {
    same_as_alone("1", true);
}

#[test]
fn jobs_side_by_side_give_what_the_same_jobs_give_alone() {
    same_as_alone("8", false);
}

#[test]
fn record_with_parallel_jobs_is_refused_by_name() {
    let e = run_pair(&[
        "--candidate", "hbot", "--field", "hbot", "--seeds", "1..2", "--commit", "c", "--jobs",
        "2", "--record", "target/x",
    ])
    .expect_err("--record with --jobs 2");
    assert!(e.contains("--record") && e.contains("--jobs"), "{e}");
    // Sequential reads and one job keep their meaning.
    let ok = ["--candidate", "hbot", "--field", "hbot", "--seeds", "1..2", "--commit", "c"];
    let mut a = ok.to_vec();
    a.extend(["--record", "target/x", "--jobs", "1", "--out", "/not/under/the/target-dir"]);
    let e = run_pair(&a).expect_err("a bad out path");
    assert!(!e.contains("--jobs"), "{e}");
}

#[test]
fn decks_without_lists_is_refused() {
    let e = run_pair(&[
        "--candidate", "hbot", "--field", "hbot", "--seeds", "1..2", "--commit", "c", "--decks",
        "001,002,003,004",
    ])
    .expect_err("--decks without --lists");
    assert!(e.contains("--decks names four lists of --lists DIR"), "{e}");
}
