//! The live status's writer against a game thread that never comes back.

use std::sync::mpsc;
use std::time::Duration;

use gx_core::control::DecisionKind;

use super::*;

fn meta() -> Meta {
    Meta {
        arms: vec!["a".into(), "b".into()],
        lists: "fixed".into(),
        seeds: (1, 2),
        commit: "c".into(),
        command: vec!["--x".into()],
        total: 8,
    }
}

/// The number after `key` in `text`.
fn num(text: &str, key: &str) -> u64 {
    let at = text.find(key).unwrap_or_else(|| panic!("{key} in {text}")) + key.len();
    text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .expect("a number")
}

/// A game thread blocked inside an answer: the file still appears, its time
/// since the last transition grows between two reads, it is not `done`, and
/// it names the seat, kind and option count the game waits on. After the
/// thread is released and the writer stopped, the file says `done`.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test deadline and a poll are real time"
)]
fn a_blocked_game_thread_still_shows_a_growing_time() {
    let path = std::path::PathBuf::from(format!(
        "target/live-tests/block-{}.json",
        std::process::id()
    ));
    let run = Run::new(meta());
    let writer = Writer::start(run.clone(), path.clone(), Duration::from_millis(20));
    let (posed, posed_rx) = mpsc::channel::<()>();
    let (release, release_rx) = mpsc::channel::<()>();
    let game = {
        let run = run.clone();
        std::thread::spawn(move || {
            let _guard = run.install();
            let s = slot().expect("installed");
            s.begin(7, 100);
            s.posed(2, DecisionKind::DeclareBlockers, 5, (3, 3));
            posed.send(()).expect("main waits");
            // The engine hangs here: no counter moves until released.
            release_rx.recv().expect("released");
            game_over(false, false);
        })
    };
    posed_rx.recv().expect("posed");
    let key = "\"since_transition_ms\":";
    let read = || std::fs::read_to_string(&path).unwrap_or_default();
    // Poll, never a fixed sleep: a loaded machine may starve the writer for a while.
    let wait = |until: &dyn Fn(&str) -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let text = read();
            if until(&text) || std::time::Instant::now() > end {
                return text;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let first = wait(&|t| t.contains(key));
    let at = num(&first, key);
    let second = wait(&|t| t.contains(key) && num(t, key) >= at + 50);
    assert!(!first.contains("\"done\":true"), "{first}");
    assert!(
        first.contains("\"seat\":2,\"kind\":\"DeclareBlockers\",\"options\":5"),
        "{first}"
    );
    assert!(
        num(&second, key) >= at + 50,
        "time since the last transition did not grow:\n{first}\n{second}"
    );
    release.send(()).expect("game thread alive");
    game.join().expect("game thread");
    writer.finish();
    let last = std::fs::read_to_string(&path).expect("the final file");
    assert!(last.contains("\"done\":true"), "{last}");
    assert!(
        last.contains(&format!("\"pid\":{}", std::process::id())),
        "{last}"
    );
    assert_eq!(num(&last, "\"games_done\":"), 1);
    std::fs::remove_file(&path).ok();
}

/// An answer applied moves the transition clock and books the seat's time.
#[test]
fn an_applied_answer_counts_for_its_seat() {
    let run = Run::new(meta());
    let _g = run.install();
    let s = slot().expect("installed");
    s.begin(1, 10);
    s.posed(1, DecisionKind::Priority, 2, (1, 3));
    let since = s.answered(1);
    s.applied(1, since);
    let text = run.render(false);
    assert!(text.contains("\"decisions\":1,\"cap\":10"), "{text}");
    assert!(text.contains("{\"seat\":1,\"think_ms\":"), "{text}");
    assert!(
        text.contains("\"longest_turn\":1,\"longest_decision\":1"),
        "{text}"
    );
}

/// A search's simulations done show against its budget, and never stop it.
#[test]
fn a_search_probe_counts_simulations_and_never_stops() {
    let run = Run::new(meta());
    let _g = run.install();
    let s = slot().expect("installed");
    s.begin(1, 10);
    s.posed(1, DecisionKind::Priority, 2, (1, 3));
    let mut probe = sims(100);
    assert!(!probe.stop(37));
    let text = run.render(false);
    assert!(
        text.contains("\"step\":\"main1\",\"sims_done\":37,\"sims_budget\":100"),
        "{text}"
    );
}
