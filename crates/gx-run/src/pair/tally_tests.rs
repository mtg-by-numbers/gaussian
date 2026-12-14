//! `--turns`: a game past the turn cap is capped, and the cap reads the table.

use gx_policy::Policies;

use super::arm;
use super::game::{self, Played};

const SEED: u64 = 3;
const CAP: u64 = 20_000;

fn play(turns: Option<u32>) -> Option<Played> {
    let Ok(t) = game::fixed() else {
        assert!(
            std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
            "card data is required"
        );
        eprintln!("skip: no card-data release");
        return None;
    };
    let t = t.with_counts(turns, true);
    let mut arms = arm::seated(&Policies::builtin(), ["random"; 4], &t.book, &t.facts)
        .map(|a| a.into_iter().collect::<Vec<_>>())
        .expect("four random arms");
    Some(game::play(&t, SEED, &mut arms, CAP).expect("the game plays"))
}

#[test]
fn a_game_past_the_turn_cap_ends_capped_and_shorter() {
    let (Some(free), Some(cut)) = (play(None), play(Some(2))) else {
        return;
    };
    assert!(cut.capped && !cut.over, "{cut:?}");
    assert!(cut.decisions < free.decisions, "{cut:?} vs {free:?}");
}
