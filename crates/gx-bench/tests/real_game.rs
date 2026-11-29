//! A four-seat game of real cards (gx-bench::real, `real_game.rs`): four
//! 100-card decks built only from lowerable pool cards, played by a fixed
//! policy for up to `TURNS` turns under the armed checking allocator. Prints
//! counts only; the deck list (card names) goes to the gitignored release
//! directory. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::transition::n4;

/// Turns to play (ten rounds of four seats).
const TURNS: u32 = 40;

#[test]
fn four_real_decks_play() {
    let Some((s, real)) = n4::real_play(TURNS).unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("real_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    println!(
        "real_game: lowerable={} colours={:?} spells_per_deck={:?}",
        real.lowerable, real.colours, real.spells
    );
    println!(
        "real_game: turns={} decisions={} lands={} casts={} attacks={} combat_damage={} over={} allocs={}",
        s.turns, s.decisions, s.lands, s.casts, s.attacks, s.combat_damage, s.over, s.allocs
    );
    if let Some(dir) = gx_front::ogram::default_dir() {
        let mut list = String::new();
        for (k, d) in real.decks.iter().enumerate() {
            for &c in d {
                let name = real
                    .names
                    .get(usize::from(c) - 1)
                    .map_or("?", String::as_str);
                list.push_str(&format!("{k}\t{c}\t{name}\n"));
            }
        }
        let _ = std::fs::write(dir.join("poc-decks.tsv"), list);
    }
    assert_eq!(s.allocs, 0, "the engine allocated while armed");
    assert!(s.turns > 4, "the game reached more than one round");
    assert!(s.casts > 0 && s.lands > 0);
}
