//! The strength of a `follows` row: the ratchets that keep the three grades honest.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md) (Follows by strength).
//!
//! Two lists beside the ledger's others, each a ratchet: a new entry is a
//! failure, a stale entry is a failure, and the existing entries stay and are
//! counted.
//!
//! - `scenarios/fixture_follows.txt`: the ids that follow on fixture-only
//!   proofs ([`Credit::Fixture`]): no proving wrong engine alters a production
//!   line. A new `follows` row of that grade is refused; the fix is a wrong
//!   branch at a production site (an engine point or a compile toggle).
//! - `scenarios/shared_kills.txt`: the (wrong engine, scenario) pairs that
//!   two or more mutant rows name, so one kill can credit several ids (16 "One
//!   id per kill"). A new pair is refused; the fix is a wrong engine of its
//!   own for the other id.

use super::{Row, Status};
use crate::run::Credit;
use std::collections::BTreeSet;
use std::path::Path;

/// The ids that follow on fixture-only proofs.
pub const FIXTURE_FILE: &str = "scenarios/fixture_follows.txt";

/// The wrong-engine and scenario pairs several rows name.
pub const SHARED_FILE: &str = "scenarios/shared_kills.txt";

/// The listed words of a list file: whitespace-separated, `#` lines are comments.
fn words(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect()
}

/// The weakness of an id's proof from the credits of its passing scenarios
/// ([`Row::weak`]): `None` when one is an edge kill.
pub fn weak(passed: impl Iterator<Item = Credit>) -> Option<Credit> {
    let passed: Vec<Credit> = passed.collect();
    if passed.is_empty() || passed.contains(&Credit::Own) {
        None
    } else if passed.iter().all(|c| *c == Credit::Fixture) {
        Some(Credit::Fixture)
    } else if passed.contains(&Credit::SharedKill) {
        Some(Credit::SharedKill)
    } else {
        Some(Credit::SwitchOff)
    }
}

/// The three grades of `follows` (16 "Follows by strength"): rows with an
/// edge proof, a fixture-only proof, and a switch-off or shared-kill proof.
pub fn grades(rows: &[Row]) -> (usize, usize, usize) {
    let f: Vec<&Row> = rows
        .iter()
        .filter(|r| r.status == Status::Follows)
        .collect();
    let fixture = f
        .iter()
        .filter(|r| r.credit() == Some("fixture only"))
        .count();
    let weak = f.iter().filter(|r| r.credit().is_some()).count() - fixture;
    (f.len() - fixture - weak, fixture, weak)
}

/// The ids listed in [`FIXTURE_FILE`], and the problems reading it.
pub fn read_fixture(root: &Path) -> (BTreeSet<String>, Vec<String>) {
    match std::fs::read_to_string(root.join(FIXTURE_FILE)) {
        Ok(t) => (
            words(&t).into_iter().map(String::from).collect(),
            Vec::new(),
        ),
        Err(e) => (BTreeSet::new(), vec![format!("{FIXTURE_FILE}: {e}")]),
    }
}

/// The `follows` rows whose every proof is fixture only.
pub fn fixture_only(rows: &[Row]) -> BTreeSet<String> {
    rows.iter()
        .filter(|r| r.status == Status::Follows && r.weak == Some(Credit::Fixture))
        .map(|r| r.id.clone())
        .collect()
}

/// The ratchet over [`fixture_only`]: a row of that grade the list lacks is a
/// problem, and so is a listed id that no longer is one (`stale, remove me`).
pub fn fixture_problems(rows: &[Row], listed: &BTreeSet<String>) -> Vec<String> {
    let now = fixture_only(rows);
    let mut out: Vec<String> = now
        .difference(listed)
        .map(|id| {
            format!(
                "CR {id} follows on fixture-only proofs and is not in {FIXTURE_FILE}: add a wrong engine with a production site (an engine point or a compile toggle)"
            )
        })
        .collect();
    out.extend(
        listed
            .difference(&now)
            .map(|id| format!("{FIXTURE_FILE}: {id}: stale, remove me")),
    );
    out
}

/// The (wrong engine, scenario stem) pairs named by two or more claim-scoped
/// rows, from `(name, scenario stems)` rows: one kill of such a pair reaches
/// the ids of every row. (Rule-wide rows of one wrong engine are many ids by
/// design; a scenario that cites two of them is graded `shared kill` by the
/// run itself.)
pub fn shared(rows: &[(String, Vec<String>)]) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for (i, (a, sa)) in rows.iter().enumerate() {
        for (b, sb) in &rows[i + 1..] {
            if a == b {
                out.extend(
                    sa.iter()
                        .filter(|s| sb.contains(s))
                        .map(|s| (a.clone(), s.clone())),
                );
            }
        }
    }
    out
}

/// [`shared`] over the registered claim-scoped wrong engines.
pub fn shared_registered() -> BTreeSet<(String, String)> {
    let rows: Vec<(String, Vec<String>)> = crate::run::engine::Mutation::scoped()
        .map(|(m, _, st)| (m.to_string(), st.iter().map(|s| s.to_string()).collect()))
        .collect();
    shared(&rows)
}

/// The pairs listed in [`SHARED_FILE`] (`name stem` per line), and the problems reading it.
pub fn read_shared(root: &Path) -> (BTreeSet<(String, String)>, Vec<String>) {
    let text = match std::fs::read_to_string(root.join(SHARED_FILE)) {
        Ok(t) => t,
        Err(e) => return (BTreeSet::new(), vec![format!("{SHARED_FILE}: {e}")]),
    };
    let mut out = BTreeSet::new();
    let mut problems = Vec::new();
    for l in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            [] => {}
            [name, stem] => {
                out.insert((name.to_string(), stem.to_string()));
            }
            _ => problems.push(format!("{SHARED_FILE}: want `name scenario-stem`: {l}")),
        }
    }
    (out, problems)
}

/// The ratchet over [`shared`]: a pair the list lacks, and a listed pair no
/// two rows name any more.
pub fn shared_problems(
    found: &BTreeSet<(String, String)>,
    listed: &BTreeSet<(String, String)>,
) -> Vec<String> {
    let mut out: Vec<String> = found
        .difference(listed)
        .map(|(m, s)| {
            format!(
                "{m} on {s} is named by two rows, so one kill credits two ids: give the second id a wrong engine of its own (not in {SHARED_FILE})"
            )
        })
        .collect();
    out.extend(
        listed
            .difference(found)
            .map(|(m, s)| format!("{SHARED_FILE}: {m} {s}: stale, remove me")),
    );
    out
}
