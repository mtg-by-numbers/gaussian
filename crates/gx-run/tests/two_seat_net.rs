//! A net of two value seats as a search arm's `net:value` signal (issue #4180): it plays a
//! two-seat game, and a game of another seat count refuses it at set-up, by name, before the
//! first decision. The card data must be present.

gx_alloc::install!();

use gx_infer::mlp::test_net;
use gx_policy::Policies;

fn run_pair(args: &[&str]) -> Result<(), String> {
    let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    gx_run::pair::run(&argv, &Policies::builtin())
}

/// Under `target/`, where a result file must live.
fn scratch(name: &str) -> std::path::PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let d = base
        .join("target")
        .join("pair-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch directory");
    d
}

/// One game of `--game-seats seats`, the search arm at seat 0 with `net` at leaf weight 64.
fn play(dir: &std::path::Path, net: &str, seats: &str) -> Result<(), String> {
    let arm = format!("search-tree-4[leaf=mix;net={net};signals=net:value;weights=64]");
    let out = dir.join(format!("seats-{seats}.json"));
    run_pair(&[
        "--candidate",
        &arm,
        "--field",
        "hbot",
        "--game-seats",
        seats,
        "--seeds",
        "1..1",
        "--rotations",
        "1",
        "--cap",
        "60",
        "--commit",
        "test-commit",
        "--out",
        &out.to_string_lossy(),
    ])
}

#[test]
fn a_two_seat_net_plays_two_seats_and_is_refused_at_four_by_name() {
    if gx_run::pair::game::fixed().is_err() {
        eprintln!("skipped: the pinned card release is not linked (tools/cards/fetch.sh)");
        return;
    }
    let dir = scratch("two");
    let path = dir.join("two.gxnet");
    std::fs::write(&path, test_net(7, 2, None)).expect("a net file");
    let path = path.to_string_lossy().into_owned();

    play(&dir, &path, "2").expect("a two-seat net plays a two-seat game");

    let e = play(&dir, &path, "4").expect_err("a two-seat net in a four-seat game");
    assert!(
        e.contains("`net:value`") && e.contains("has 2 value seats and the game has 4"),
        "{e}"
    );

    // A net of four seats in a two-seat game is not refused today: it reads its first two cells,
    // which do not sum to the pot.
    let four = dir.join("four.gxnet");
    std::fs::write(&four, test_net(7, 4, None)).expect("a net file");
    play(&dir, &four.to_string_lossy(), "2").expect("a four-seat net plays two seats today");
    let _ = std::fs::remove_dir_all(&dir);
}
