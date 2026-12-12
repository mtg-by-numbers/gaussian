//! The Commander table set (`gx_bench::cmdr_set`): every table links and is
//! legal, a recorded game replays exactly with zero allocations, its `chars`
//! equal a rebuild from zero at every decision, and recording it again gives
//! the same game. One seed a table: the rows play them all.

gx_alloc::install!();

use gx_bench::cmdr_set::{Fixture, TABLES, pool};

fn plays(t: usize) {
    let Some(pool) = pool().expect("the release opens") else {
        eprintln!("cmdr_set: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let table = &TABLES[t];
    let seed = &table.seeds[..1];
    let mut fx = Fixture::new(&pool, &table.decks, seed).expect("the table links and plays");
    let game = fx.games[0].clone();
    assert_eq!(game.stalls, 0, "{}: capacity stalls", table.name);
    let r = fx.run(1).expect("the replay ends where the game ended");
    assert_eq!(r.work, game.answers.len() as u64, "{}", table.name);
    assert_eq!(r.allocs, 0, "{}: the replay allocated", table.name);
    let checked = fx.check_views().expect("chars equal a rebuild from zero");
    assert_eq!(checked, r.work, "{}", table.name);
    let again = Fixture::new(&pool, &table.decks, seed).expect("links again");
    assert_eq!(again.games[0], game, "{}: another game", table.name);
}

#[test]
fn the_mixed_table_replays_shard_a() {
    plays(0);
}

#[test]
fn the_token_table_replays_shard_b() {
    plays(1);
}
