//! A run is a function of its scenario: made again, it gives the same result and leaves
//! the same state. The other checks here read one run of each scenario, so a run that
//! differs the second time (an address, a clock, state kept in the process) shows only here.

use super::runs;
use gx_scenario::run::{self, CoreEngine, RunResult};

/// One scenario in [`EVERY`], in file order, from position [`FIRST`].
const EVERY: usize = 20;
const FIRST: usize = 7;

/// The scenario at `path` on a fresh real engine: the result and the final store's blob.
fn once(path: &str) -> (RunResult, Option<Vec<u8>>) {
    let (root, inputs, _) = runs::clean();
    let mut engine = CoreEngine::new();
    let result = run::run_file(root, &root.join(path), &inputs.pin, &mut engine);
    let state = engine
        .state_blob()
        .map(|b| b.unwrap_or_else(|e| panic!("{path}: {e}")));
    (result, state)
}

#[test]
fn a_scenario_run_twice_gives_the_same_result_and_state() {
    let (_, _, clean) = runs::clean();
    let picked: Vec<&RunResult> = clean.iter().skip(FIRST).step_by(EVERY).collect();
    let mut states = 0;
    let mut problems = Vec::new();
    for first in &picked {
        let ((a, was), (b, is)) = (once(&first.path), once(&first.path));
        if a != b || a != **first {
            problems.push(format!("{}: {first:?}, then {a:?}, then {b:?}", first.path));
        } else if was != is {
            problems.push(format!("{}: the same result from another state", first.path));
        }
        states += usize::from(was.is_some());
    }
    println!("run twice: {} scenarios, {states} final states compared", picked.len());
    assert!(states > 0, "no scenario left a state to compare");
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
