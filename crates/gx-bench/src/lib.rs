//! `gx-bench`: instruction counts per transition.
//!
//! Each bench is a plain function run inside the `gx-bench` binary
//! (`gx-bench <bench> <n> [seats]`): setup, then `n` measured iterations
//! under the armed checking allocator. `tools/bench/run.py` runs it at two
//! counts under Callgrind (or `perf stat` where valgrind is missing) and
//! differences the counts.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod cmdr_set;
pub mod policy_cost;
pub mod prog;
pub mod real;
pub mod real_cmdr;
pub mod scale_prog;
pub mod statics_prog;
pub mod suite;
pub mod transition;
pub mod whole_game;
