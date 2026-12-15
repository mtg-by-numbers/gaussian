//! `--report reuse` changes no game, and its tally ignores the thread count.

use gx_policy::Policies;

use super::reuse;
use crate::pair::arm::{self, Arm};
use crate::pair::game::{self, Played, Tables};

const NAME: &str = "search-tree-7";
const SEEDS: [u64; 3] = [1, 2, 3];
const CAP: u64 = 20_000;

/// Seed's game with `NAME` at seat 0 and `hbot` at the other three.
fn play(t: &Tables, seed: u64) -> Played {
    let p = Policies::builtin();
    let mut arms: Vec<Box<dyn Arm + '_>> = ["hbot", "hbot", "hbot"]
        .iter()
        .map(|n| arm::arm(&p, n, &t.book, &t.facts).expect("a baseline"))
        .collect();
    arms.insert(
        0,
        arm::arm(&p, NAME, &t.book, &t.facts).expect("a tree arm"),
    );
    game::play(t, seed, &mut arms, CAP).expect("the game plays")
}

/// The report's lines for `NAME`.
fn lines() -> String {
    let all = reuse::report();
    all.lines()
        .filter(|l| l.contains(NAME))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_probe_changes_no_game_and_its_tally_ignores_the_thread_count() {
    let Ok(t) = game::fixed() else {
        assert!(
            std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
            "card data is required"
        );
        eprintln!("skip: no card-data release");
        return;
    };
    let off: Vec<Played> = SEEDS.iter().map(|&s| play(&t, s)).collect();
    assert_eq!(lines(), "", "off, the probe tallied");
    reuse::enable();
    let on: Vec<Played> = SEEDS.iter().map(|&s| play(&t, s)).collect();
    assert_eq!(off, on, "the probe changed a game");
    let serial = lines();
    assert!(serial.contains("searches after an earlier one"), "{serial}");
    reuse::clear();
    let threaded = std::thread::scope(|sc| {
        let hs: Vec<_> = SEEDS
            .iter()
            .map(|&s| {
                let t = &t;
                sc.spawn(move || play(t, s))
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(threaded, on);
    assert_eq!(lines(), serial, "the tally depends on the thread count");
}
