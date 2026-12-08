//! `xengine`'s run inputs and clock: deck directories, seed lists, `--only`
//! lists (#3441) and the thread's CPU time.

use std::path::{Path, PathBuf};

/// The deck files of `dir`: its `*.txt`, sorted by name.
pub(crate) fn deck_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

pub(crate) fn read_seeds(path: Option<&Path>, games: u64) -> Result<Vec<u64>, String> {
    let Some(p) = path else {
        return Ok((1..=games.max(1)).collect());
    };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<u64> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            l.parse::<u64>()
                .map_err(|_| format!("{}: bad seed {l}", p.display()))
        })
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: empty seed list", p.display()));
    }
    Ok(v)
}

/// This thread's on-CPU nanoseconds (`/proc/self/schedstat`, first field).
pub(crate) fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The game numbers a run plays (`--only`, else `0..games`), with `--ops`
/// installed (`xe_ops.rs`).
pub(crate) fn plan(a: &crate::Args, games: u64) -> Result<Vec<u64>, String> {
    if let Some(s) = a.ops.as_deref() {
        crate::xe_ops::install(s, a.ops_reps.unwrap_or(1000))?;
    }
    a.only
        .as_deref()
        .map_or(Ok((0..games).collect()), read_only)
}

/// `--only FILE`: game numbers, whitespace-separated, in play order; a number
/// may repeat (`3S` plays each matched game three times).
pub(crate) fn read_only(path: &Path) -> Result<Vec<u64>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Vec<u64> = text
        .split_whitespace()
        .map(|w| {
            w.parse::<u64>()
                .map_err(|_| format!("{}: bad game number {w}", path.display()))
        })
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: no game numbers", path.display()));
    }
    Ok(v)
}
