//! The summary object (the last stdout line) and the `[expect]` verdicts.

use super::rows::{Row, quote};
use super::runfile::RunFile;

/// One `[expect]` line and whether it held.
pub struct Verdict {
    pub line: String,
    pub held: bool,
    pub value: String,
}

/// Wins, games, and the 95 % interval of a win share.
pub struct Share {
    pub games: u64,
    pub wins: u64,
    pub share: f64,
    pub lo: f64,
    pub hi: f64,
}

/// The win share of the seat `positions` over `rows`: the share pooled over
/// ended games, and an interval from the spread of ten seed blocks
/// (mean +- 1.96 standard errors of the block shares).
pub fn share(rows: &[Row], seeds: (u64, u64), positions: &[u8]) -> Share {
    let n_seeds = seeds.1 - seeds.0 + 1;
    let blocks = n_seeds.min(10) as usize;
    let mut per = vec![(0u64, 0u64); blocks];
    for r in rows.iter().filter(|r| r.outcome == "ended") {
        let b = ((r.seed - seeds.0) * blocks as u64 / n_seeds) as usize;
        // A swapped game (`seat_swap`) plays the policies of positions 0 and 1
        // exchanged: a win at position 0 is the win of the policy of seat 1.
        let swapped = super::spec::is_swapped(&r.order);
        let at = |w: u8| if swapped && w < 2 { 1 - w } else { w };
        let wins = r
            .winners
            .iter()
            .filter(|&&w| positions.contains(&at(w)))
            .count() as u64;
        per[b].0 += wins;
        per[b].1 += positions.len() as u64;
    }
    let (wins, games) = per.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
    let share = if games == 0 {
        0.0
    } else {
        wins as f64 / games as f64
    };
    let shares: Vec<f64> = per
        .iter()
        .filter(|p| p.1 > 0)
        .map(|p| p.0 as f64 / p.1 as f64)
        .collect();
    let n = shares.len() as f64;
    let se = if shares.len() < 2 {
        0.0
    } else {
        let mean = shares.iter().sum::<f64>() / n;
        let var = shares.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (n - 1.0);
        (var / n).sqrt()
    };
    Share {
        games,
        wins,
        share,
        lo: (share - 1.96 * se).max(0.0),
        hi: (share + 1.96 * se).min(1.0),
    }
}

fn share_json(label: &str, s: &Share) -> String {
    format!(
        "{label},\"games\":{},\"wins\":{},\"share\":{:.4},\"lo\":{:.4},\"hi\":{:.4}}}",
        s.games, s.wins, s.share, s.lo, s.hi
    )
}

/// How many rows ended with `outcome`.
fn count(rows: &[Row], outcome: &str) -> u64 {
    rows.iter().filter(|r| r.outcome == outcome).count() as u64
}

/// The exact-count expectations, the seat bounds, and `same` (the
/// `same_at_workers` result, when the run asks for it).
pub fn verdicts(rf: &RunFile, rows: &[Row], same: Option<Result<(), String>>) -> Vec<Verdict> {
    let x = &rf.expect;
    let mut v = Vec::new();
    let mut exact = |name: &str, want: Option<u64>, got: u64| {
        if let Some(w) = want {
            v.push(Verdict {
                line: format!("{name} = {w}"),
                held: got == w,
                value: got.to_string(),
            });
        }
    };
    exact("loops", x.loops, count(rows, "deccap"));
    exact("panics", x.panics, count(rows, "panic"));
    exact("errors", x.errors, count(rows, "error"));
    if let (Some(counts), Some(r)) = (&x.same_at_workers, same) {
        v.push(Verdict {
            line: format!("same_at_workers = {counts:?}"),
            held: r.is_ok(),
            value: r.err().unwrap_or_else(|| "identical".into()),
        });
    }
    for s in &x.seat {
        let got = share(rows, rf.run.seeds, &[s.seat]);
        let lo_ok = s.min.is_none_or(|m| got.lo >= m);
        let hi_ok = s.max.is_none_or(|m| got.hi <= m);
        v.push(Verdict {
            line: format!(
                "seat {} win_share in [{}, {}]",
                s.seat,
                s.min.map_or("-".into(), |m| m.to_string()),
                s.max.map_or("-".into(), |m| m.to_string())
            ),
            held: lo_ok && hi_ok,
            value: format!("{:.4}..{:.4}", got.lo, got.hi),
        });
    }
    v
}

/// The one-line JSON summary of the run; `standins` is the stand-in
/// stamp's object (zeros when nothing was stood in).
pub fn summary(
    rf: &RunFile,
    standins: &str,
    commit: &str,
    rows: &[Row],
    workers: usize,
    wall_ms: u128,
    v: &[Verdict],
) -> String {
    if let Some(line) = super::seat::plans_line() {
        eprintln!("{line}");
    }
    let ended: Vec<&Row> = rows.iter().filter(|r| r.outcome == "ended").collect();
    let mean_turns = if ended.is_empty() {
        0.0
    } else {
        ended.iter().map(|r| f64::from(r.turns)).sum::<f64>() / ended.len() as f64
    };
    let mut names: Vec<&str> = rf.seats.iter().map(|s| s.policy.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let policies: Vec<String> = names
        .iter()
        .map(|p| {
            let at: Vec<u8> = (0..4u8)
                .filter(|&k| rf.seats[usize::from(k)].policy == *p)
                .collect();
            share_json(
                &format!("{{\"policy\":{}", quote(p)),
                &share(rows, rf.run.seeds, &at),
            )
        })
        .collect();
    let seats: Vec<String> = (0..4u8)
        .map(|k| {
            share_json(
                &format!(
                    "{{\"seat\":{k},\"policy\":{}",
                    quote(&rf.seats[usize::from(k)].policy)
                ),
                &share(rows, rf.run.seeds, &[k]),
            )
        })
        .collect();
    let expect: Vec<String> = v
        .iter()
        .map(|x| {
            format!(
                "{{\"line\":{},\"held\":{},\"value\":{}}}",
                quote(&x.line),
                x.held,
                quote(&x.value)
            )
        })
        .collect();
    format!(
        "{{\"run\":{},\"commit\":{},\"workers\":{workers},\"wall_ms\":{wall_ms},\"games\":{},\"ended\":{},\"deccap\":{},\"turncap\":{},\"stalled\":{},\"panics\":{},\"errors\":{},\"mean_turns\":{mean_turns:.2},\"standins\":{standins},\"policies\":[{}],\"seats\":[{}],\"expect\":[{}]}}",
        quote(&rf.run.name),
        quote(commit),
        rows.len(),
        ended.len(),
        count(rows, "deccap"),
        count(rows, "turncap"),
        rows.iter().filter(|r| r.stalls > 0).count(),
        count(rows, "panic"),
        count(rows, "error"),
        policies.join(","),
        seats.join(","),
        expect.join(",")
    )
}
