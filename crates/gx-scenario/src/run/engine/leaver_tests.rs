//! A player leaves the game at another player's question (CR 104.3a, 800.4a): what they take along may be
//! all that was asked about. Whatever is asked next has an answer, and the game goes on.

use super::undo_tests::four;
use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;

/// How many answers are given after a player left, the first each time.
const AFTER: usize = 6;

fn save(e: &mut CoreEngine) -> Vec<u8> {
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = four(e).g.encode(&mut b).expect("the save");
    b.truncate(n);
    b
}

fn load(e: &mut CoreEngine, b: &[u8]) {
    let g = four(e);
    let mut into = Box::new(n4::Store::EMPTY);
    into.decode(b).expect("the load");
    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
}

/// What is wrong with the questions that follow the leaving of `seat`, when something is.
fn after(e: &mut CoreEngine, seat: u8) -> Option<String> {
    let gone = dsl::Action {
        seat: dsl::Seat(seat),
        verb: dsl::Verb::Concede,
        args: Vec::new(),
    };
    if let Err(why) = e.apply(&gone) {
        return Some(format!("p{} concede: {why:?}", seat + 1));
    }
    let g = four(e);
    // What the scenario scripts for its shuffles is not what this game goes on to ask.
    g.tape.end_script();
    for n in 0..AFTER {
        let dec = match g.pending() {
            Ok(Some(dec)) => dec,
            Ok(None) => return None,
            Err(why) => return Some(format!("p{} left, question {n}: {why:?}", seat + 1)),
        };
        if dec.count == 0 {
            return Some(format!(
                "p{} left: {:?} of p{} has no answer",
                seat + 1,
                dec.kind,
                dec.seat + 1
            ));
        }
        if dec.kind == ctl::DecisionKind::Priority {
            return None;
        }
        let r = g.control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, 0)
        });
        if let Err(why) = r {
            return Some(format!("p{} left, answer {n}: {why:?}", seat + 1));
        }
    }
    None
}

/// Plays the scenario `text`; at each choice another player leaves, each in turn, and the game is
/// loaded as it was. What was wrong, and how many leavings were tried.
fn each_leaves(name: &str, text: &str) -> (Vec<String>, usize) {
    let (mut bad, mut tried) = (Vec::new(), 0);
    let Ok(sc) = dsl::parse(text) else {
        return (bad, tried);
    };
    let mut e = CoreEngine::with_rng_fallback(7);
    if e.setup(&sc).is_err() || !matches!(e.game, Some(Either::N4(_))) {
        return (bad, tried);
    }
    for (i, s) in sc.steps.iter().enumerate() {
        let dsl::Step::Act(a) = &s.item else {
            continue;
        };
        if let Ok(Some(dec)) = four(&mut e).pending()
            && dec.kind == ctl::DecisionKind::Choose
            && !four(&mut e).g.regions().mb.is_open()
        {
            let (blob, tape) = (save(&mut e), four(&mut e).tape.clone());
            let seats = sc.seats.min(4);
            let live = (0..seats).filter(|&s| !has_left(&mut e, s));
            let live = live.collect::<Vec<_>>();
            for &seat in &live {
                // With one player left the game is over (CR 104.2a).
                if seat == dec.seat || live.len() < 3 {
                    continue;
                }
                tried += 1;
                if let Some(why) = after(&mut e, seat) {
                    bad.push(format!("{name} step {i}: {why}"));
                }
                load(&mut e, &blob);
                four(&mut e).tape = tape.clone();
            }
        }
        if e.apply(a).is_err() {
            break;
        }
    }
    (bad, tried)
}

/// Whether seat `s` has left the game.
fn has_left(e: &mut CoreEngine, s: u8) -> bool {
    let r = four(e).g.regions();
    let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    r.header.seat_fields[at] & 1 << s != 0
}

/// The boards whose questions lose what they ask about: a kind of counter on a permanent or on a
/// player, and a division of combat damage.
const BOARDS: &[&str] = &[
    "601/a-real-counter-of-a-kind-its-controller-picks-is-removed",
    "122/a-real-second-counter-of-a-picked-kind-goes-on-a-player",
    "122/a-real-counter-of-a-picked-kind-moves-to-a-second-creature",
    "800/a-division-of-combat-damage-is-over-when-both-blockers-left-with-their-player",
];

/// Another player leaves at each question of [`BOARDS`], or of every scenario in the folders that
/// `GX_LEAVE` names ("608 800"), a search by hand.
#[test]
fn a_question_whose_objects_left_with_a_player_is_over() {
    let root = crate::ledger::root().expect("the repository's files");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    match std::env::var("GX_LEAVE") {
        Ok(dirs) => {
            for d in dirs.split(' ') {
                let dir = std::fs::read_dir(root.join("scenarios").join(d)).expect("the folder");
                files.extend(dir.map(|f| f.expect("a file").path()));
            }
        }
        Err(_) => files.extend(
            BOARDS
                .iter()
                .map(|b| root.join(format!("scenarios/{b}.scn"))),
        ),
    }
    files.sort();
    let mut bad = Vec::new();
    for f in &files {
        let name = f.file_stem().expect("a name").to_string_lossy();
        let text = std::fs::read_to_string(f).expect("the text");
        for why in each_leaves(&name, &text).0 {
            println!("{why}");
            bad.push(why);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
