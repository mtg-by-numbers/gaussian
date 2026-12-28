//! vizier's nine-turn game under its own harness's protocol (setup, warm-up round and end checks outside the clock and
//! outside perf), once as published and once with the options listed at every decision, as a player that chooses must.
//! `listed raw|list GAMES ROUNDS`. cantrip builds its option list inside every answer, so it has one row.
#![allow(dead_code)]
#[path = "../../../vizier/tools/engine-comparison/src/cantrip_driver.rs"]
mod cantrip_driver;
#[path = "../../../vizier/tools/engine-comparison/src/perf_control.rs"]
mod perf_control;
#[path = "../../../vizier/tools/engine-comparison/src/scenario.rs"]
mod scenario;
#[path = "../../../vizier/tools/engine-comparison/src/vizier_driver.rs"]
mod vizier_driver;
use std::{hint::black_box, time::Instant};
use vizier_magic::ExecutionMode;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let list = a[1] == "list";
    let (games, rounds): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let t = vizier_driver::prepare(&scenario::Scenario::load(), ExecutionMode::Search);
    let mut asked = 0u64;
    for round in 0..=rounds {
        let mut engines: Vec<_> = (0..games).map(|_| t.initial.clone()).collect();
        let scripts: Vec<_> = (0..games).map(|_| t.commands.clone()).collect();
        let gate = perf_control::start("raw_game_search", round);
        let clock = Instant::now();
        for (e, commands) in engines.iter_mut().zip(scripts) {
            let mut last = None;
            for (meta, command) in commands {
                if list {
                    // Priority, or an attack or block to declare. A target or payment under way (same command id) is no new question.
                    if last != Some(meta.command_id) {
                        black_box(e.neutral_offers(e.neutral_actor().unwrap_or(meta.player)));
                        asked += 1;
                    }
                    last = Some(meta.command_id);
                }
                black_box(e.submit(meta, command));
                e.experimental_trim_search_history();
            }
        }
        let ns = clock.elapsed().as_nanos();
        perf_control::stop(gate);
        for e in &engines { assert_eq!(e.state(), t.final_engine.state()); }
        if round > 0 { print!("{:.5} ", ns as f64 / 1e6 / games as f64); }
    }
    println!("lists a game {}", asked / ((rounds as u64 + 1) * games as u64));
}
