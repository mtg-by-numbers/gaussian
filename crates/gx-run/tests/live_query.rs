//! `live`: the query over `<out>.live.json` files (issue #4359). The flag, the
//! order, the dead run, and a file `pair::live` itself rendered.

gx_alloc::install!();

use gx_run::live_query::{load, parse, rows_of, run, table};
use gx_run::pair::live::{Meta, Run, slot};

fn doc(pid: u64, done: bool, since: u64, longest: u64) -> String {
    format!(
        "{{\"schema\":1,\"tool\":\"pair\",\"pid\":{pid},\"done\":{done},\"command\":[\"pair\",\"--seeds\",\"1:9\"],\
\"games_done\":3,\"games_total\":9,\"workers\":[{{\"in_game\":true,\"seed\":42,\"rotation\":1,\"turn\":4,\
\"step\":\"main1\",\"sims_done\":30,\"sims_budget\":100,\"decisions\":80,\"cap\":5000,\"since_transition_ms\":{since},\
\"waiting\":{{\"seat\":2,\"kind\":\"Priority\",\"options\":5}},\"seat_time\":[{{\"seat\":0,\"think_ms\":900,\
\"engine_ms\":100,\"decisions\":40,\"longest_ms\":{longest},\"longest_turn\":3,\"longest_decision\":17}}]}}]}}"
    )
}

fn rows(text: &str) -> Vec<gx_run::live_query::Row> {
    rows_of("f.live.json", &parse(text).expect("json"))
}

#[test]
fn a_wait_far_over_the_runs_longest_decision_is_flagged_with_its_seed_and_command() {
    let me = u64::from(std::process::id());
    let slow = rows(&doc(me, false, 60_000, 2_000));
    assert!(slow[0].flagged, "{slow:?}");
    let t = table(&slow);
    assert!(t.contains("seed 42 rotation 1"), "{t}");
    assert!(t.contains("command: pair --seeds 1:9"), "{t}");
    assert!(t.contains("seat 2 Priority x5") && t.contains("30/100"), "{t}");
    // Under ten times the longest decision: slow, not flagged.
    assert!(!rows(&doc(me, false, 15_000, 2_000))[0].flagged);
    // Under the floor, whatever the ratio.
    assert!(!rows(&doc(me, false, 4_000, 0))[0].flagged);
}

#[test]
fn a_dead_run_is_not_a_stuck_one_and_a_done_run_is_hidden() {
    let dead = rows(&doc(4_000_000_000, false, 600_000, 100));
    assert_eq!(dead[0].state, "dead");
    assert!(!dead[0].flagged);
    assert_eq!(rows(&doc(1, true, 0, 0))[0].state, "done");
}

#[test]
fn rows_come_slowest_first_over_a_directory() {
    let dir = std::path::PathBuf::from(format!("target/live-query-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).expect("dir");
    let me = u64::from(std::process::id());
    std::fs::write(dir.join("a.live.json"), doc(me, false, 1_000, 5)).expect("a");
    std::fs::write(dir.join("sub/b.live.json"), doc(me, false, 9_000, 5)).expect("b");
    std::fs::write(dir.join("c.live.json"), doc(me, true, 99_000, 5)).expect("c");
    let all = load(&dir, false).expect("load");
    assert_eq!(all.iter().map(|r| r.since_ms).collect::<Vec<_>>(), [Some(9_000), Some(1_000)]);
    let args = [dir.display().to_string(), "--json".to_owned()];
    let j = run(&args).expect("json");
    assert!(parse(&j).is_ok() && j.contains("\"flagged\":true"), "{j}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_pair_wrote_reads_back_with_its_step_and_simulations() {
    let r = Run::new(Meta {
        arms: vec!["a".into(), "b".into()],
        lists: "l".into(),
        seeds: (1, 2),
        commit: "c".into(),
        command: vec!["pair".into(), "--live".into(), "1".into()],
        total: 4,
    });
    let _g = r.install();
    let s = slot().expect("installed");
    s.begin(5, 100);
    s.posed(1, gx_core::control::DecisionKind::Priority, 3, (2, 5));
    let text = r.render(false);
    let back = rows(&text);
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].seed, back[0].step.as_str()), (5, "attackers"));
    assert_eq!(back[0].command, ["pair", "--live", "1"]);
}
