use std::path::PathBuf;

use super::*;
use crate::pair::seq::Bounds;

/// A file under the test's own temporary directory holding `text`.
pub(crate) fn file(name: &str, text: &str) -> PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let path = dir.join(format!("gx-run-rule-{}-{name}", std::process::id()));
    std::fs::write(&path, text).expect("the temporary file is written");
    path
}

/// `argv` as `--flag value` pairs, read over 300 seeds.
fn parse(argv: &str) -> Result<Read, String> {
    let (mut g, words) = (
        Given::default(),
        argv.split_whitespace().collect::<Vec<_>>(),
    );
    for pair in words.chunks(2) {
        assert!(g.take(pair[0], pair[1])?, "{pair:?}");
    }
    g.read(300)
}

const GATE: &str = "--seq-alpha 0.05 --seq-beta 0.03 --seq-start 20 --seq-cap 200 \
                    --seq-bounds trunc --seq-accept-at 2.879 --seq-cut-at 0.5";

/// R1b's keys: the statistic and its null, the compound margin, the stall
/// policy (no read needed) and the worst fill.
#[test]
fn the_statistic_and_stall_keys_are_read() {
    let b = parse(
        "--seq 0.15 --seq-statistic place --seq-place-win-margin 0.05 --seq-stall-worst-fill true",
    )
    .unwrap()
    .bounds;
    assert_eq!(
        (b.place, b.null(), b.margin, b.worst_fill),
        (true, 2.5, Some(0.05), true)
    );
    assert!(b.stated && b.stated_b());
    assert_eq!(
        parse("--seq 0.05 --seq-null 0.3").unwrap().bounds.null(),
        0.3
    );
    let stall = parse("--stall-policy drop-seed").unwrap();
    assert!(stall.bounds.drop_seed && !stall.bounds.stated && stall.delta.is_none());
    assert_eq!(
        parse("--seq 0.05 --stall-policy drop-game").unwrap().bounds,
        Bounds::today(1)
    );
    for bad in [
        "--seq-place-win-margin 0.05",
        "--seq-statistic rank",
        "--seq-place-win-margin 0.3 --seq-statistic place",
        "--stall-policy drop-all",
        "--seq-stall-worst-fill yes",
    ] {
        assert!(parse(&format!("--seq 0.05 {bad}")).is_err(), "{bad}");
    }
}

/// One list of settings: every key has one row and one flag, and a flag is
/// `--seq-` and its key but for the three named exceptions.
#[test]
fn every_key_has_one_row_and_its_flag_is_its_name() {
    for (i, k) in KEYS.iter().enumerate() {
        let first = KEYS.iter().position(|o| o.name == k.name);
        assert_eq!(first, Some(i), "{}", k.name);
        assert_eq!(by_flag(k.flag).map(|(j, _)| j), Some(i), "{}", k.flag);
        let want = match k.name {
            "delta" => "--seq".to_owned(),
            "tried" | "stall_policy" => format!("--{}", k.name.replace('_', "-")),
            n => format!("--seq-{}", n.replace('_', "-")),
        };
        assert_eq!(k.flag, want);
        assert!(usage().contains(k.flag));
    }
}

/// The `[rule]` table gives the same read as the flags, layered by
/// `--rule-read`, and records where it came from.
#[test]
fn a_rule_table_reads_as_its_flags() {
    let text = "\
top = 1
[rule]
delta = 0.05
start = 20
cap = 200
bounds = \"trunc\"
accept_at = 9.0

[rule.gate]
alpha = 0.05
beta = 0.03
accept_at = 2.879
cut_at = 0.5

[rule.confirm]
alpha = 0.025
";
    let path = file("stage.toml", text);
    let p = path.display().to_string();
    let flags = parse(&format!("--seq 0.05 {GATE}")).unwrap();
    let table = parse(&format!("--rule {p} --rule-read gate")).unwrap();
    assert_eq!((table.delta, table.bounds), (flags.delta, flags.bounds));
    let source = table.source.unwrap();
    assert_eq!((&source.path, source.read.as_deref()), (&p, Some("gate")));
    // The hash is the table read, not the file's text: the same keys in
    // another order and file hash the same; another value does not.
    let moved = text.replace("start = 20\ncap = 200\n", "cap = 200\nstart = 20\n");
    let moved = file("moved.toml", &moved);
    let same = parse(&format!("--rule-read gate --rule {}", moved.display())).unwrap();
    assert_eq!(same.source.unwrap().hash, source.hash);
    let other = file("other.toml", &text.replace("cut_at = 0.5", "cut_at = 0.75"));
    let differs = parse(&format!("--rule {} --rule-read gate", other.display())).unwrap();
    assert_ne!(differs.source.unwrap().hash, source.hash);
    // Without --rule-read the sub-tables are other reads: [rule] alone is
    // a trunc read with no cut.
    let e = parse(&format!("--rule {p}")).unwrap_err();
    assert!(e.contains("--seq-cut-at"), "{e}");
    // The flags the table does not give still apply.
    let tried = parse(&format!("--tried 3 --rule {p} --rule-read gate")).unwrap();
    assert_eq!(tried.bounds.tried, 3);
}

/// An unknown key, a key given twice, a reserved key off its default, a
/// wrong type and a missing table are refused, by name and line.
#[test]
fn a_rule_table_refuses_by_name() {
    #[rustfmt::skip]
    let cases = [
        ("delta = 0.05\nalhpa = 0.05", "", ":3: `alhpa` is not a key of [rule]"),
        ("delta = 0.05\nalpha = 0.05", "--seq-alpha 0.05", ":3: `alpha` is also given as --seq-alpha; a setting has one source"),
        ("delta = 0.05", "--seq 0.05", ":2: `delta` is also given as --seq; a setting has one source"),
        ("delta = 0.05\nstatistic = \"rank\"", "", ":3: `statistic` is one of \"win\", \"place\""),
        ("delta = 0.05\ncap = \"many\"", "", ":3: `cap` is an integer"),
        ("delta = [0.05]", "", ":2: `delta` has a value of the wrong type"),
        ("delta = 0.05", "--rule-read guard", ": no [rule.guard] table for --rule-read guard"),
    ];
    for (text, flags, want) in cases {
        let path = file("refused.toml", &format!("[rule]\n{text}\n"));
        let e = parse(&format!("{flags} --rule {}", path.display())).unwrap_err();
        assert!(e.ends_with(want), "{e}");
    }
    let path = file("other.toml", "[other]\ndelta = 0.05\n");
    let e = parse(&format!("--rule {}", path.display())).unwrap_err();
    assert!(e.ends_with(": no [rule] table"), "{e}");
    assert!(parse("--seq 0.05 --rule-read gate").is_err());
    assert!(parse("--rule /no/such/rule.toml").is_err());
}
