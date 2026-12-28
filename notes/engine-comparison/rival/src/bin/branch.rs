//! One search step at every position of vizier's nine-turn game, as its harness's traversal does it: copy, play, drop; or play and
//! undo. `list` also asks vizier for the options of the new position (cantrip has made them by then). `branch MODE REPEATS ROUNDS`.
#![allow(dead_code)]
#[path = "../../../vizier/tools/engine-comparison/src/cantrip_driver.rs"]
mod cantrip_driver;
#[path = "../../../vizier/tools/engine-comparison/src/perf_control.rs"]
mod perf_control;
#[path = "../../../vizier/tools/engine-comparison/src/scenario.rs"]
mod scenario;
#[path = "../../../vizier/tools/engine-comparison/src/vizier_driver.rs"]
mod vizier_driver;
use std::hint::black_box;
use vizier_magic::ExecutionMode;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (repeats, rounds): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let s = scenario::Scenario::load();
    let n;
    if a[1].starts_with('v') {
        let t = vizier_driver::prepare(&s, ExecutionMode::Search);
        let mut e = t.initial.clone();
        let roots: Vec<_> = t.commands.iter().map(|c| {
            let r = (e.clone(), c.clone());
            e.submit(c.0, c.1.clone());
            e.experimental_trim_search_history();
            r
        }).collect();
        n = roots.len();
        for round in 0..=rounds {
            let mut work: Vec<_> = roots.iter().map(|r| r.0.clone()).collect();
            let gate = perf_control::start("raw_game_search", round);
            for _ in 0..repeats {
                for ((root, (meta, command)), w) in roots.iter().zip(&mut work) {
                    if a[1] == "vundo" {
                        let (o, back) = w.experimental_reversible_submit(*meta, command.clone());
                        black_box(o);
                        back.apply(w);
                    } else {
                        let mut child = root.clone();
                        black_box(child.submit(*meta, command.clone()));
                        child.experimental_trim_search_history();
                        if a[1] == "vlist" && !child.has_ended() {
                            black_box(child.neutral_offers(child.neutral_actor().or(child.neutral_active()).unwrap_or(meta.player)));
                        }
                        black_box(child);
                    }
                }
            }
            perf_control::stop(gate);
            for (r, w) in roots.iter().zip(&work) { assert_eq!(r.0.state(), w.state()); }
        }
    } else {
        let t = cantrip_driver::prepare(&s);
        let mut g = t.initial.fork_for_search();
        let roots: Vec<_> = t.commands.iter().map(|c| {
            let r = (g.fork_for_search(), c.clone());
            cantrip_driver::submit(&mut g, c);
            r
        }).collect();
        n = roots.len();
        for round in 0..=rounds {
            let mut work: Vec<_> = roots.iter().map(|r| r.0.fork_for_search()).collect();
            let gate = perf_control::start("raw_game_search", round);
            for _ in 0..repeats {
                for ((root, command), w) in roots.iter().zip(&mut work) {
                    if a[1] == "cundo" {
                        let at = w.at;
                        cantrip_driver::submit(w, command);
                        w.goto(at);
                        let next = w.tree.next();
                        w.tree = cantrip_engine::tree::Tree::rooted(next, (w.state.mark(), w.log.len()));
                        w.at = next;
                    } else {
                        let mut child = root.fork_for_search();
                        cantrip_driver::submit(&mut child, command);
                        black_box(child);
                    }
                }
            }
            perf_control::stop(gate);
            for (r, w) in roots.iter().zip(&work) { assert_eq!(r.0.state, w.state); }
        }
    }
    println!("steps {}", n * repeats * rounds);
}
