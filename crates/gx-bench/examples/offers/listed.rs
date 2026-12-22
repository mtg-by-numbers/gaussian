//! What each seeded board lists, to compare two heads (#6350): a change that stops listing a
//! play can leave every finding as it was, so the findings alone do not show it.
//! `offers --boards --listed` prints one `LISTED` line a board beside the findings, and
//! `offers --listed-diff BASE HEAD` compares two such outputs of the same seeds and knobs: each
//! board that lists a play less (`LOST`, exit 1) or more (`GAINED`), and each board only one of
//! the runs played (`SKIPPED`, exit 1). A play is its card's Oracle id and its class, face or
//! ability and mode; a board that lists it twice names it twice.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `boards::print` prints the `LISTED` lines.
pub static SHOW: AtomicBool = AtomicBool::new(false);

/// Each played board's listed plays, by seed, sorted.
pub type Listed = BTreeMap<u64, Vec<String>>;

/// One `LISTED seed=N play...` line a board.
pub fn lines(by: &Listed) -> String {
    let mut out = String::new();
    for (seed, plays) in by {
        let _ = writeln!(out, "LISTED seed={seed} {}", plays.join(" "));
    }
    out
}

/// The `LISTED` lines of a run's output; every other line is left out.
pub fn parse(text: &str) -> Listed {
    text.lines()
        .filter_map(|l| {
            let mut words = l.strip_prefix("LISTED seed=")?.split_whitespace();
            let seed = words.next()?.parse().ok()?;
            Some((seed, words.map(str::to_owned).collect()))
        })
        .collect()
}

/// `a` less `b`, each play as often as `a` has it more.
fn less(a: &[String], b: &[String]) -> Vec<String> {
    let mut b = b.to_vec();
    a.iter()
        .filter(|&x| match b.iter().position(|y| y == x) {
            Some(i) => {
                b.swap_remove(i);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// The report lines of `head` against `base`, and whether anything was lost.
pub fn diff(base: &Listed, head: &Listed) -> (Vec<String>, bool) {
    let (mut out, mut lost, mut differ) = (vec![], false, 0);
    let mut seeds: Vec<u64> = base.keys().chain(head.keys()).copied().collect();
    seeds.sort_unstable();
    seeds.dedup();
    for &seed in &seeds {
        let at = out.len();
        match (base.get(&seed), head.get(&seed)) {
            (Some(a), Some(b)) => {
                let gone = less(a, b);
                if !gone.is_empty() {
                    lost = true;
                    out.push(format!("LOST seed={seed} {}", gone.join(" ")));
                }
                let new = less(b, a);
                if !new.is_empty() {
                    out.push(format!("GAINED seed={seed} {}", new.join(" ")));
                }
            }
            (a, _) => {
                lost = true;
                let only = if a.is_some() { "base" } else { "head" };
                out.push(format!("SKIPPED seed={seed} played only by {only}"));
            }
        }
        differ += usize::from(out.len() > at);
    }
    if seeds.is_empty() {
        lost = true;
        out.push("no LISTED line in either file".to_owned());
    }
    out.push(format!(
        "offers --listed-diff: {differ} of {} boards differ",
        seeds.len()
    ));
    (out, lost)
}

/// The `--listed-diff BASE HEAD` run; `None` for any other command line, after noting
/// `--listed`.
pub fn cli(args: &[String]) -> Option<ExitCode> {
    SHOW.store(args.iter().any(|a| a == "--listed"), Ordering::Relaxed);
    let at = args.iter().position(|a| a == "--listed-diff")?;
    let read = |k: usize| {
        let path = args.get(at + k).ok_or("--listed-diff takes BASE HEAD")?;
        std::fs::read_to_string(path)
            .map(|t| parse(&t))
            .map_err(|e| format!("{path}: {e}"))
    };
    Some(match (read(1), read(2)) {
        (Ok(base), Ok(head)) => {
            let (out, lost) = diff(&base, &head);
            out.iter().for_each(|l| println!("{l}"));
            ExitCode::from(u8::from(lost))
        }
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("offers: error: {e}");
            ExitCode::from(2)
        }
    })
}
