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
    println!(
        "real_game: winners={:#06b} life={:?} decisions_by_kind[priority,mana,attackers,blockers,target,mulligan,order]={:?}",
        s.winners, s.life, s.by_kind
    );
    // A deck list dump goes only to a caller-chosen path; never into the
    // shared Oracle cache directory.
    if let Some(path) = std::env::var_os("GX_DUMP_DECKS_PATH") {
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
        std::fs::write(path, list).expect("write the deck dump");
    }
    assert_eq!(s.allocs, 0, "the engine allocated while armed");
    assert!(s.turns > 4, "the game reached more than one round");
    assert!(s.casts > 0 && s.lands > 0);
    // CR 608.3: resolved creature spells reach the battlefield and attack.
    assert!(s.attacks > 0);
}

/// The same four decks at Commander settings (CR 903): 40 life from the
/// format row (903.7), and a commander in the command zone for each deck
/// that holds a legendary creature (903.3, 903.6). Lands are played through
/// the listed special action (116.2a) and permanent spells resolve onto the
/// battlefield (608.3), all with zero engine allocations.
#[test]
fn four_real_decks_play_at_commander_settings() {
    let Some((s, _)) = n4::real_play_as(TURNS, true).unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("real_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    println!(
        "real_game commander: commanders={} turns={} decisions={} lands={} casts={} attacks={} combat_damage={} over={} allocs={}",
        s.commanders,
        s.turns,
        s.decisions,
        s.lands,
        s.casts,
        s.attacks,
        s.combat_damage,
        s.over,
        s.allocs
    );
    println!(
        "real_game commander: winners={:#06b} life={:?} by_kind={:?}",
        s.winners, s.life, s.by_kind
    );
    assert_eq!(s.allocs, 0, "the engine allocated while armed");
    assert!(s.turns > 4 && s.casts > 0 && s.lands > 0 && s.attacks > 0);
}
