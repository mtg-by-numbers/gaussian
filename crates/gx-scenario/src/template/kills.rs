//! The wrong-engine report of the interaction templates (#6485): the wrong engines each
//! template's cases kill, and those no tracked scenario kills.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! A case is tried under its template's own wrong engines (`Spec::wrong`) and under every
//! registered one whose row names an id of a rule the case cites ([`rule`]: wider than the
//! ledger's exact id, `run::prove_graded`, so a template can kill what its citations' scenarios
//! do not). A kill is a case that passes on the real engine and differs at an `[expect]` fact on
//! the wrong one. A killed wrong engine is then tried on the tracked scenarios that pass, those
//! citing one of its rules first, until one fails at an `[expect]` fact (`gx-ledger --mutant M
//! --files ...`).

/// The CR rule of an id: `702.19` for `702.19b` under 701 and 702 (each keyword its own rule),
/// else the three digits (`613` for `613.4b`).
pub fn rule(id: &str) -> &str {
    let end = match id.split_once('.') {
        Some((r, rest)) if r == "701" || r == "702" => {
            r.len()
                + 1
                + rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len())
        }
        _ => id.find('.').unwrap_or(id.len()),
    };
    &id[..end]
}

/// Whether `cited` holds an id of a rule one of `ids` is under.
fn shares_rule(cited: &[String], ids: &[&str]) -> bool {
    cited.iter().any(|c| ids.iter().any(|i| rule(i) == rule(c)))
}

/// For each wrong engine tried (the template's own first, then rows in order, each once), the
/// cases it is tried on: every case for its own, else the cases citing an id of a rule its rows name.
pub fn tried<M: Copy + PartialEq>(
    cites: &[Vec<String>],
    rows: &[(M, &[&str])],
    own: &[M],
) -> Vec<(M, Vec<usize>)> {
    let mut out: Vec<(M, Vec<usize>)> = own
        .iter()
        .map(|&m| (m, (0..cites.len()).collect()))
        .collect();
    for &(m, ids) in rows {
        if own.contains(&m) {
            continue;
        }
        let hit: Vec<usize> = (0..cites.len())
            .filter(|&i| shares_rule(&cites[i], ids))
            .collect();
        match out.iter_mut().find(|(n, _)| *n == m) {
            Some((_, cases)) => {
                cases.extend(hit);
                cases.sort_unstable();
                cases.dedup();
            }
            None if !hit.is_empty() => out.push((m, hit)),
            None => {}
        }
    }
    out
}

/// The first of `items`, in order, that `kill` kills.
pub fn first_kill(items: &[usize], kill: impl Fn(usize) -> bool) -> Option<usize> {
    items.iter().copied().find(|&i| kill(i))
}

/// The order a wrong engine whose rows name `ids` is tried on the tracked scenarios (`cites`,
/// each scenario's cited ids, in path order): those citing an id of a rule of `ids` first, then the
/// rest.
pub fn order(ids: &[&str], cites: &[Vec<String>]) -> Vec<usize> {
    let names = |i: &usize| shares_rule(&cites[*i], ids);
    let (mut first, rest): (Vec<usize>, Vec<usize>) = (0..cites.len()).partition(names);
    first.extend(rest);
    first
}

/// One template's line of the report.
pub struct Report<M> {
    pub template: String,
    /// Cases that pass on the real engine (the only ones that can kill).
    pub passed: usize,
    /// Wrong engines tried on at least one passing case.
    pub tried: usize,
    /// Killed wrong engines, in [`tried`] order.
    pub killed: Vec<M>,
    /// The killed ones no tracked scenario kills.
    pub untracked: Vec<M>,
}

/// A count line, then the per-template table: kills and those no tracked scenario kills, by name.
pub fn table<M: std::fmt::Display + PartialEq>(reports: &[Report<M>]) -> String {
    let distinct = |f: fn(&Report<M>) -> &[M]| {
        let mut seen: Vec<&M> = Vec::new();
        for m in reports.iter().flat_map(f) {
            if !seen.contains(&m) {
                seen.push(m);
            }
        }
        seen.len()
    };
    let names = |ms: &[M]| {
        if ms.is_empty() {
            "none".to_string()
        } else {
            ms.iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    let mut s = format!(
        "\nkills: {} wrong engines killed by a template's case, {} of them by no tracked scenario\n\n",
        distinct(|r| &r.killed),
        distinct(|r| &r.untracked)
    );
    s.push_str("| Template | Cases passed | Wrong engines tried | Killed | Killed by no tracked scenario |\n|---|---|---|---|---|\n");
    for r in reports {
        s.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            r.template,
            r.passed,
            r.tried,
            names(&r.killed),
            names(&r.untracked)
        ));
    }
    s
}
