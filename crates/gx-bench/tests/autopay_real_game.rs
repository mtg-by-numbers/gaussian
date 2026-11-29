//! The real-card game with automatic payment (05 "Automatic payment"):
//! the same four decks, deal and policy as `real_game`, played once with
//! the mana window posed and once with the engine paying by its rule, both
//! under the armed checking allocator. Prints both results and the
//! decisions by kind; skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::transition::n4;
use gx_core::control::game::Options;

/// Turns to play (ten rounds of four seats).
const TURNS: u32 = 40;

#[test]
fn autopay_real_game_needs_no_mana_window() {
    let explicit = n4::real_play_with(TURNS, false, Options::DEFAULT);
    let auto = n4::real_play_with(TURNS, false, Options { autopay: true });
    let (Some((e, _)), Some((a, _))) = (
        explicit.unwrap_or_else(|e| panic!("{e:?}")),
        auto.unwrap_or_else(|e| panic!("{e:?}")),
    ) else {
        println!("autopay_real_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    for (name, s) in [("explicit", &e), ("autopay", &a)] {
        println!(
            "autopay_real_game {name}: turns={} decisions={} lands={} casts={} attacks={} combat_damage={} over={} winners={:#06b} life={:?} by_kind[priority,mana,attackers,blockers,target,mulligan,order]={:?} allocs={}",
            s.turns,
            s.decisions,
            s.lands,
            s.casts,
            s.attacks,
            s.combat_damage,
            s.over,
            s.winners,
            s.life,
            s.by_kind,
            s.allocs
        );
    }
    assert_eq!(
        (e.allocs, a.allocs),
        (0, 0),
        "the engine allocated while armed"
    );
    assert_eq!(
        a.by_kind[1], 0,
        "every cast paid by the rule, no window posed"
    );
    assert_eq!(
        e.decisions - a.decisions,
        e.by_kind[1],
        "only the mana window decisions go"
    );
}

/// One game of `options` (for an instruction count per game under
/// callgrind, collecting inside `real_play_with` only).
fn one(options: Options) {
    let r = n4::real_play_with(TURNS, false, options).unwrap_or_else(|e| panic!("{e:?}"));
    if let Some((s, _)) = r {
        assert_eq!(s.allocs, 0);
    }
}

#[test]
fn autopay_real_game_one_explicit() {
    one(Options::DEFAULT);
}

#[test]
fn autopay_real_game_one_autopay() {
    one(Options { autopay: true });
}
