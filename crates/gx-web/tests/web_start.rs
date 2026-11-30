//! The toss winner's choice of who takes the first turn (CR 103.1) at a
//! four-seat table: a person who wins the toss is asked, with one option per
//! seat and no hand dealt yet; a bot that wins it answers by its own policy.
//! Tables are the invented-card demo (no card data needed).

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_server::session::Session;
use gx_web::table::{Config, Table};

fn table(seed: u64) -> Table<gx_scenario::run::engine::ScenarioProgram> {
    let (prog, names, setup) = gx_web::demo::game(seed, true).unwrap_or_else(|e| panic!("{e}"));
    assert!(setup.start_choice, "a gx-web table asks the toss winner");
    let session = Session::new(prog, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let cfg = Config {
        id: "g1".into(),
        human: 0,
        token: "start-token-0".into(),
        policy: "fixed".into(),
        seed,
        bot_seed: seed ^ 0x5eed,
        autopay: true,
    };
    Table::new(session, cfg).unwrap_or_else(|e| panic!("{e}"))
}

fn asked_start(t: &Table<gx_scenario::run::engine::ScenarioProgram>) -> bool {
    t.pending()
        .is_some_and(|p| p.contains("Who goes first?"))
}

/// Seed 2: the person (seat 0) wins the toss.
const PERSON_WINS: u64 = 2;
/// Seed 1: a bot seat wins the toss.
const BOT_WINS: u64 = 1;

fn pending(t: &Table<gx_scenario::run::engine::ScenarioProgram>) -> Value {
    let p = t.pending().unwrap_or_else(|| panic!("a pending decision"));
    json::parse(p.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {p}"))
}

/// The person who wins the toss is asked once, as a choice among the four
/// seats, before any hand is dealt; answering seat 3 gives seat 3 the first
/// turn (CR 103.1).
#[test]
fn the_person_who_wins_the_toss_chooses_who_starts() {
    let mut t = table(PERSON_WINS);
    assert!(asked_start(&t), "the person is asked first");
    assert!(
        t.board().seats.iter().all(|s| s.counts[0] == 0),
        "no hand is dealt before the choice"
    );
    let p = pending(&t);
    let text = |k: &str| p.get(k).and_then(Value::str).unwrap_or("").to_owned();
    assert_eq!(text("kind"), "starting_player");
    assert_eq!(
        text("prompt"),
        "You won the toss. Who goes first?",
        "its own heading, not the generic target prompt"
    );
    let opts = p.get("options").and_then(Value::arr).unwrap_or_default();
    let seats: Vec<(String, i64)> = opts
        .iter()
        .filter(|o| o.get("kind").and_then(Value::str) == Some("player"))
        .map(|o| {
            let l = o.get("label").and_then(Value::str).unwrap_or("");
            (
                l.to_owned(),
                o.get("player").and_then(Value::int).unwrap_or(-1),
            )
        })
        .collect();
    let want: Vec<(String, i64)> = ["You", "Seat 1", "Seat 2", "Seat 3"]
        .iter()
        .zip(0..)
        .map(|(l, n)| ((*l).to_owned(), n))
        .collect();
    assert_eq!(seats, want, "one option per seat, by name");
    let seq = p.get("seq").and_then(Value::int).unwrap_or(-1);
    t.intent(seq, 0, &[3]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!asked_start(&t), "the choice is asked once");
    assert!(
        t.board().seats.iter().all(|s| s.counts[0] > 0),
        "hands are dealt after it"
    );
    for _ in 0..16 {
        let p = pending(&t);
        if p.get("kind").and_then(Value::str) == Some("priority") {
            break;
        }
        let seq = p.get("seq").and_then(Value::int).unwrap_or(-1);
        t.intent(seq, 0, &[0]).unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert_eq!(t.board().head[0], 3, "seat 3 takes the first turn");
    assert_eq!(t.board().head[3], 1, "on turn 1");
}

/// A bot that wins the toss answers by its own policy; the person is not
/// asked, and the first decision is the mulligan.
#[test]
fn a_bot_that_wins_the_toss_starts_without_asking_the_person() {
    let t = table(BOT_WINS);
    assert!(!asked_start(&t), "the person is not asked");
    let p = pending(&t);
    assert_eq!(p.get("kind").and_then(Value::str), Some("mulligan"));
}
