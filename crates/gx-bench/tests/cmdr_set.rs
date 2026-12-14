//! The Commander table set (`gx_bench::cmdr_set`): every table links and is
//! legal, a recorded game replays exactly with zero allocations, its `chars`
//! equal a rebuild from zero at every decision, and recording it again gives
//! the same game. One seed a table: the rows play them all.

gx_alloc::install!();

use gx_bench::cmdr_set::trace::Spans;
use gx_bench::cmdr_set::{Fixture, TABLES, pool};

/// The spans of a game cover it: every decision once, the turns in order, and
/// one turn's decisions add up to the turn.
fn spans(fx: &mut Fixture) {
    let total = fx.games[0].answers.len() as u32;
    let turns = fx.trace(0, Spans::Turns).expect("the live bot gives the recorded answers");
    assert_eq!(turns.len() as u32, fx.games[0].turns + 1, "the mulligans and each turn");
    let mut next = 0;
    for (k, s) in turns.iter().enumerate() {
        assert_eq!((s.turn as usize, s.first), (k, next));
        assert!(s.single <= s.decisions);
        next += s.decisions;
    }
    assert_eq!(next, total);
    let t = turns.iter().max_by_key(|s| s.decisions).expect("a turn");
    let each = fx.trace(0, Spans::Decisions(t.turn)).expect("the same game");
    let of: Vec<_> = each.iter().filter(|s| s.turn == t.turn).collect();
    assert_eq!(of.len() as u32, t.decisions);
    assert!(of.iter().enumerate().all(|(k, s)| s.decisions == 1 && s.first == t.first + k as u32));
    assert_eq!(of.iter().map(|s| s.single).sum::<u32>(), t.single);
    assert_eq!(each.iter().map(|s| s.decisions).sum::<u32>(), total);
}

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
    spans(&mut fx);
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

/// A list with cards the compiler refuses: it fails to link as it is, and
/// with stand-ins (as training plays it) it links, plays and checks.
#[test]
fn a_list_with_an_uncompiled_card_checks_only_with_standins() {
    use gx_bench::cmdr_set::{Task, table, table_with};
    let Some(pool) = pool().expect("the release opens") else {
        eprintln!("cmdr_set: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let text = include_str!("m1/standin_needed.ids.tsv");
    let blocked = gx_bench::real_cmdr::names::ids_tsv(text)
        .iter()
        .filter(|(_, id, _)| !pool.reasons(id).is_empty())
        .count();
    if blocked == 0 {
        eprintln!("cmdr_set: SKIP: every card of the list compiles now, so it needs no stand-in");
        return;
    }
    let decks = [text; 4];
    let e = table(&decks, &[1], Task::Check).expect_err("an uncompiled card does not link");
    assert_eq!(e.at, "cmdr_set: link");
    let out = table_with(&decks, &[1], Task::Check, true)
        .expect("the list links and plays with stand-ins")
        .expect("the release is there");
    let line = out.lines().find(|l| l.starts_with("stand-ins: ")).expect("the line says so");
    assert_eq!(line, format!("stand-ins: {blocked} {blocked} {blocked} {blocked}"));
    assert!(out.contains("views: "), "{out}");
}
