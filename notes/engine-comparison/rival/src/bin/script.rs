//! vizier's published nine-turn scripted game on both rivals, through that harness's own preparation code (its decks, script
//! and checks); only the loop that is counted is here. `script vizier|cantrip N`.
#![allow(dead_code)]
#[path = "../../../vizier/tools/engine-comparison/src/cantrip_driver.rs"]
mod cantrip_driver;
#[path = "../../../vizier/tools/engine-comparison/src/scenario.rs"]
mod scenario;
#[path = "../../../vizier/tools/engine-comparison/src/vizier_driver.rs"]
mod vizier_driver;
use std::hint::black_box;
use vizier_magic::ExecutionMode;

#[inline(never)]
fn counted_script_vizier(e: &mut vizier_magic::MagicEngine, c: Vec<vizier_driver::Command>) {
    for (meta, command) in c { black_box(e.submit(meta, command)); e.experimental_trim_search_history(); }
}
#[inline(never)]
fn counted_script_cantrip(e: &mut cantrip_engine::Game, c: Vec<cantrip_driver::Command>) {
    for (id, p, a) in c { e.answer(id, p, a).unwrap(); }
}
fn cpu_ms() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap();
    s.rsplit(')').next().unwrap().split_whitespace().nth(11).unwrap().parse::<u64>().unwrap() * 10
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: u64 = a[2].parse().unwrap();
    let s = scenario::Scenario::load();
    let t0;
    let k;
    if a[1] == "vizier" {
        let t = vizier_driver::prepare(&s, ExecutionMode::Search);
        k = t.commands.len();
        t0 = cpu_ms();
        for _ in 0..n { let mut e = t.initial.clone(); counted_script_vizier(&mut e, t.commands.clone()); black_box(e); }
    } else {
        let t = cantrip_driver::prepare(&s);
        k = t.commands.len();
        t0 = cpu_ms();
        for _ in 0..n { let mut e = t.initial.fork_for_search(); counted_script_cantrip(&mut e, t.commands.clone()); black_box(e); }
    }
    println!("script {} n {n} answers {k} cpu_ms {} us_per {:.1}", a[1], cpu_ms() - t0, (cpu_ms() - t0) as f64 * 1e3 / n as f64);
}
