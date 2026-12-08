//! The driver's file readers (deck directories, deck lists, seed lists, `--only` lists) and its CPU clock.
//! Nothing here names the engine, so `test_canon_map.rs` compiles it on any machine; the driver includes it.

use std::path::{Path, PathBuf};

/// The `*.txt` files of `dir`, sorted by name.
pub fn deck_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

/// `N Name` lines, `#` and `//` comments; a `COMMANDER:` line and everything after a sideboard marker left out.
pub fn read_list(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut cards = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let low = line.to_ascii_lowercase();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") || low.starts_with("commander:") {
            continue;
        }
        if low == "sideboard" || low == "[sideboard]" {
            break;
        }
        let (n, name) = match line.split_once(' ') {
            Some((n, rest)) if n.trim_end_matches('x').parse::<usize>().is_ok() => {
                (n.trim_end_matches('x').parse::<usize>().unwrap_or(1), rest.trim())
            }
            _ => (1, line),
        };
        for _ in 0..n {
            cards.push(name.to_string());
        }
    }
    Ok(cards)
}

pub fn read_seeds(path: Option<&Path>, games: u64) -> Result<Vec<u64>, String> {
    let Some(p) = path else { return Ok((1..=games.max(1)).collect()) };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<u64> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.parse::<u64>().map_err(|_| format!("{}: bad seed {l}", p.display())))
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: empty seed list", p.display()));
    }
    Ok(v)
}

/// `--only FILE`: game numbers, whitespace-separated, in play order; a number may repeat (`3S` plays each
/// matched game three times).
pub fn read_only(path: &Path) -> Result<Vec<u32>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Vec<u32> = text
        .split_whitespace()
        .map(|w| w.parse::<u32>().map_err(|_| format!("{}: bad game number {w}", path.display())))
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: no game numbers", path.display()));
    }
    Ok(v)
}

/// This thread's on-CPU nanoseconds (`/proc/self/schedstat`, first field): gaussian's driver reads the same.
pub fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/self/schedstat").ok()?.split_whitespace().next()?.parse().ok()
}
