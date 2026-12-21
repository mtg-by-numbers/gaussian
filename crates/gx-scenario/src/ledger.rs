//! `gx-scenario::ledger`: the CR ledger.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (LLD, Algorithms:
//! ledger derivation; Data: the report); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Inputs: the ids at the pin (`tools/spike/cr-ids.txt`), every rule map in
//! `docs/rules/*.md` (each id's home and mechanism), the multiplayer list
//! (`scenarios/multiplayer.txt`) and the run results. Output: one row per id, a
//! TSV report and one ticket per id that does not `follow`.

pub mod alike;
pub mod checked;
pub mod forced;
pub mod strength;
pub mod suggest;
pub mod synthetic;
mod unobservable;

pub use unobservable::Unobservable;

use crate::run::engine::Mutation;
use crate::run::{Credit, Outcome, RunResult};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The CR ids at the pin, in CR order.
#[derive(Clone, Debug, Default)]
pub struct Pin {
    ids: Vec<String>,
    pos: BTreeMap<String, usize>,
}

impl Pin {
    /// Parses `cr-ids.txt`: one id per line, `#` lines are comments.
    pub fn parse(text: &str) -> Pin {
        let mut pin = Pin::default();
        for l in text.lines() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            pin.pos.insert(l.to_string(), pin.ids.len());
            pin.ids.push(l.to_string());
        }
        pin
    }
    pub fn has(&self, id: &str) -> bool {
        self.pos.contains_key(id)
    }
    pub fn ids(&self) -> &[String] {
        &self.ids
    }
    /// Ids from `a` to `b` inclusive, in CR order.
    fn range(&self, a: &str, b: &str) -> Option<&[String]> {
        let (i, j) = (*self.pos.get(a)?, *self.pos.get(b)?);
        (i <= j).then(|| &self.ids[i..=j])
    }
}

/// Where a rule lives, from its rule-map row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    /// The Home cell, as written (a module path plus detail).
    pub home: String,
    /// The Mechanism cell, without backticks.
    pub mechanism: String,
    /// The rule-map `Reference status` cell, as written (empty when the table has none).
    /// Informational evidence about the reference engine only; never read when deriving
    /// gaussian's ledger status.
    pub row_status: String,
    /// `docs/rules/<file>:<line>`.
    pub at: String,
}

/// Leading status word of a rule-map status cell, lowercased and stripped of backticks.
fn row_status_word(cell: &str) -> String {
    let s = cell.trim().trim_start_matches('`');
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '/'))
        .unwrap_or(s.len());
    s[..end].to_ascii_lowercase()
}

/// Note phrases that contradict a `follows` status in a rule-map row.
const INCOMPLETE_PHRASES: &[&str] = &["not built", "waits on", "wait on", "not yet"];

/// When a rule-map status cell declares `follows` with a note marking missing
/// work, returns the offending phrase.
fn follows_incomplete_phrase(cell: &str) -> Option<&'static str> {
    if row_status_word(cell) != "follows" {
        return None;
    }
    let lower = cell.to_ascii_lowercase();
    INCOMPLETE_PHRASES
        .iter()
        .copied()
        .find(|p| lower.contains(p))
}

/// Bare names of every registered mutation, built once from the mutation groups.
fn mutant_names() -> &'static BTreeSet<String> {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| Mutation::variants().map(|m| m.to_string()).collect())
}

/// Every registered mutant bare name appearing as an identifier token in a
/// `Reference status` cell, in order of first appearance.
fn reference_status_mutants(cell: &str) -> Vec<&str> {
    let names = mutant_names();
    let mut found = Vec::new();
    for tok in cell.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if !tok.is_empty() && names.contains(tok) && !found.contains(&tok) {
            found.push(tok);
        }
    }
    found
}

impl Home {
    /// The first `gx-crate::module` path in the home cell, if any.
    pub fn module(&self) -> Option<String> {
        let s = self.home.replace('`', "");
        let i = s.find("gx-")?;
        let tail = &s[i..];
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':'))
            .unwrap_or(tail.len());
        Some(tail[..end].trim_end_matches(':').to_string())
    }
}

/// Splits a markdown table row into trimmed cells.
fn cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

/// The ids a rule-map CR cell names: ids, ranges (`a-b`, `a–b`, `400.7a-c`) and lists.
pub fn ids_in(cell: &str, pin: &Pin) -> Result<Vec<String>, String> {
    let cell = cell.replace('`', "").replace(['–', '—'], "-");
    let mut out = Vec::new();
    for part in cell.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let (a, b) = (a.trim(), b.trim());
            let b = if b.len() == 1 && b.as_bytes()[0].is_ascii_lowercase() {
                format!(
                    "{}{b}",
                    a.trim_end_matches(|c: char| c.is_ascii_lowercase())
                )
            } else {
                b.to_string()
            };
            match pin.range(a, &b) {
                Some(ids) => out.extend(ids.iter().cloned()),
                None => return Err(format!("not a range at the pin: {part:?}")),
            }
        } else if pin.has(part) {
            out.push(part.to_string());
        } else {
            return Err(format!("not a CR id at the pin: {part:?}"));
        }
    }
    Ok(out)
}

fn header_cols(c: &[String]) -> (usize, usize, Option<usize>) {
    let h = c.iter().position(|x| x == "Home").unwrap_or(2);
    let m = c.iter().position(|x| x == "Mechanism").unwrap_or(3);
    let s = c
        .iter()
        .position(|x| matches!(x.as_str(), "Reference status" | "Status" | "gorge"))
        .or_else(|| (c.len() > 4).then_some(4));
    (h, m, s)
}

/// Reads every rule map in one rules doc: tables whose header's first cell is `CR`.
/// Columns: CR, Subject, Home, Mechanism, and an optional status column.
pub fn rule_maps(doc: &str, text: &str, pin: &Pin) -> (BTreeMap<String, Home>, Vec<String>) {
    let mut homes = BTreeMap::new();
    let mut problems = Vec::new();
    let mut cols: Option<(usize, usize, Option<usize>)> = None;
    for (n, line) in text.lines().enumerate() {
        if !line.starts_with('|') {
            cols = None;
            continue;
        }
        let c = cells(line);
        if c.first().map(String::as_str) == Some("CR") {
            cols = Some(header_cols(&c));
            continue;
        }
        let Some((hc, mc, sc)) = cols else { continue };
        if c[0].chars().all(|ch| matches!(ch, '-' | ':' | ' ')) {
            continue;
        }
        let at = format!("{doc}:{}", n + 1);
        let row_status = sc.and_then(|i| c.get(i)).cloned().unwrap_or_default();
        if let Some(phrase) = follows_incomplete_phrase(&row_status) {
            problems.push(format!(
                "{at}: row {} says follows with {phrase:?}; mark it partial",
                c[0]
            ));
        }
        for name in reference_status_mutants(&row_status) {
            problems.push(format!(
                "{at}: Reference status names this engine's mutant {name}"
            ));
        }
        match ids_in(&c[0], pin) {
            Ok(ids) => {
                let home = Home {
                    home: c.get(hc).cloned().unwrap_or_default(),
                    mechanism: c.get(mc).map(|m| m.replace('`', "")).unwrap_or_default(),
                    row_status,
                    at: at.clone(),
                };
                for id in ids {
                    if let Some(prev) = homes.insert(id.clone(), home.clone()) {
                        problems.push(format!("{at}: {id} already homed at {}", prev.at));
                    }
                }
            }
            Err(e) => problems.push(format!("{at}: {e}")),
        }
    }
    (homes, problems)
}

/// Ids whose rule needs a four-seat scenario before it can `follow`.
#[derive(Clone, Debug, Default)]
pub struct Multiplayer {
    exact: Vec<String>,
    groups: Vec<String>,
}

impl Multiplayer {
    /// One entry per line: an id (`101.4`) or a group (`800`, covering `800.*`); `#` comments.
    pub fn parse(text: &str) -> Multiplayer {
        let mut m = Multiplayer::default();
        for l in text.lines() {
            let l = l.split('#').next().unwrap_or("").trim();
            if l.is_empty() {
                continue;
            }
            if l.len() == 3 {
                m.groups.push(l.to_string());
            } else {
                m.exact.push(l.to_string());
            }
        }
        m.exact.sort();
        m.groups.sort();
        m
    }
    pub fn covers(&self, id: &str) -> bool {
        self.exact.binary_search_by(|x| x.as_str().cmp(id)).is_ok()
            || self
                .groups
                .binary_search_by(|g| g.as_str().cmp(&id[..id.len().min(3)]))
                .is_ok()
    }
}

/// A ledger status (D23: never `out-of-scope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Follows,
    Partial,
    NotImpl,
    NA,
    Deferred,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Follows => "follows",
            Status::Partial => "partial",
            Status::NotImpl => "not-impl",
            Status::NA => "n/a",
            Status::Deferred => "deferred",
        }
    }
}

/// Cross-engine certification from 12's differ; empty until the differ lands. Its own column: never changes `Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cert {
    A,
    B,
    C,
}

/// One ledger row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub status: Status,
    pub home: Option<Home>,
    pub pass: u32,
    pub fail: u32,
    pub dry: u32,
    /// Passing scenarios whose only kill for this id went to another id the
    /// same mutant row names (16 "One id per kill"); not counted in `dry`.
    pub shared: u32,
    /// How weak the proof of the id is (16 "Follows by strength"): `None`
    /// when a passing scenario's kill is an edge kill (a wrong branch at a
    /// production site that is not a switch-off and credits no other id),
    /// else the weakest credit every proving kill shares: [`Credit::Fixture`]
    /// when no proving kill alters a production line, [`Credit::SharedKill`]
    /// when one is shared with another id, else [`Credit::SwitchOff`]. The id
    /// still counts as `follows`.
    pub weak: Option<Credit>,
    /// Needs a four-seat scenario (the multiplayer list).
    pub multi: bool,
    /// A passing scenario at four or more seats cites it.
    pub four_seat: bool,
    pub cert: Option<Cert>,
    /// Scenario paths citing the id, sorted.
    pub scenarios: Vec<String>,
}

/// Derives every row, in CR order, with no unobservable list. See
/// [`derive_with`].
pub fn derive(
    pin: &Pin,
    homes: &BTreeMap<String, Home>,
    multi: &Multiplayer,
    results: &[RunResult],
) -> Vec<Row> {
    derive_with(pin, homes, multi, &Unobservable::default(), results)
}

/// The lettered subrules of `id` at the pin (`702.15` has `702.15a`..),
/// empty for an id that is not a bare title.
pub fn subrules<'a>(pin: &'a Pin, id: &str) -> Vec<&'a str> {
    pin.pos
        .range::<str, _>((std::ops::Bound::Excluded(id), std::ops::Bound::Unbounded))
        .map(|(k, _)| k.as_str())
        .take_while(|k| k.starts_with(id))
        .filter(|k| {
            let rest = &k[id.len()..];
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase())
        })
        .collect()
}

/// Derives every row, in CR order. See 16's ledger derivation diagram. Two
/// rules follow the diagram (#807): an id in `unobservable` reads `n/a`
/// whatever cites it, and a bare title id (one with lettered subrules)
/// that would follow reads `partial` unless every subrule that is not `n/a`
/// or `deferred` follows. The rule-map `Reference status` column is
/// informational about the reference engine only and never constrains
/// gaussian's status.
pub fn derive_with(
    pin: &Pin,
    homes: &BTreeMap<String, Home>,
    multi: &Multiplayer,
    unobservable: &Unobservable,
    results: &[RunResult],
) -> Vec<Row> {
    let mut rows = derive_base(pin, homes, multi, results);
    for r in &mut rows {
        if unobservable.reason(&r.id).is_some() {
            r.status = Status::NA;
        }
    }
    let status: BTreeMap<&str, Status> = rows.iter().map(|r| (r.id.as_str(), r.status)).collect();
    let demote: Vec<bool> = rows
        .iter()
        .map(|r| {
            r.status == Status::Follows
                && subrules(pin, &r.id).iter().any(|c| {
                    !matches!(
                        status.get(c),
                        Some(Status::Follows | Status::NA | Status::Deferred)
                    )
                })
        })
        .collect();
    for (r, d) in rows.iter_mut().zip(demote) {
        if d {
            r.status = Status::Partial;
        }
    }
    rows
}

fn derive_base(
    pin: &Pin,
    homes: &BTreeMap<String, Home>,
    multi: &Multiplayer,
    results: &[RunResult],
) -> Vec<Row> {
    let mut by_id: BTreeMap<&str, Vec<&RunResult>> = BTreeMap::new();
    for r in results {
        for c in &r.cites {
            by_id.entry(c.as_str()).or_default().push(r);
        }
    }
    pin.ids()
        .iter()
        .map(|id| {
            let rs = by_id.get(id.as_str()).map(Vec::as_slice).unwrap_or(&[]);
            let own = |r: &&&RunResult| r.credit != Credit::Shared;
            let count = |w: &str| {
                rs.iter()
                    .filter(own)
                    .filter(|r| r.outcome.word() == w)
                    .count() as u32
            };
            let (pass, fail, dry) = (count("pass"), count("fail"), count("dry"));
            let shared = rs.iter().filter(|r| r.credit == Credit::Shared).count() as u32;
            let weak = strength::weak(
                rs.iter()
                    .filter(|r| r.outcome == Outcome::Pass)
                    .map(|r| r.credit),
            );
            let four_seat = rs
                .iter()
                .any(|r| r.seats >= 4 && r.outcome == Outcome::Pass);
            let is_multi = multi.covers(id);
            let home = homes.get(id).cloned();
            let mech = home.as_ref().map(|h| h.mechanism.as_str()).unwrap_or("");
            let status = if pass > 0 && fail == 0 && (!is_multi || four_seat) {
                Status::Follows
            } else if pass > 0 || shared > 0 {
                Status::Partial
            } else if mech == "definition" {
                Status::NA
            } else if mech == "deferred" {
                Status::Deferred
            } else {
                Status::NotImpl
            };
            let mut scenarios: Vec<String> = rs.iter().map(|r| r.path.clone()).collect();
            scenarios.sort();
            Row {
                id: id.clone(),
                status,
                home,
                pass,
                fail,
                dry,
                shared,
                weak,
                multi: is_multi,
                four_seat,
                cert: None,
                scenarios,
            }
        })
        .collect()
}

/// The TSV header of the report.
pub const TSV_HEADER: &str =
    "cr\tstatus\thome\tmechanism\tpass\tfail\tdry\tfour_seat\tcert\tscenarios\tcredit";

impl Row {
    /// The qualifier the report shows beside the status (16 "Follows by
    /// strength"): on a `follows` row whose proof is weak, `fixture only`
    /// (no proving kill alters a production line), `shared kill` (a proving
    /// kill also credits another id) or `switch-off only` (every proving
    /// kill switches its rule off); `shared mutant` on a `partial` row that
    /// only a shared row's kill reached; else `None` (an edge proof).
    pub fn credit(&self) -> Option<&'static str> {
        match (self.status, self.weak) {
            (Status::Follows, Some(Credit::Fixture)) => Some("fixture only"),
            (Status::Follows, Some(Credit::SharedKill)) => Some("shared kill"),
            (Status::Follows, Some(_)) => Some("switch-off only"),
            (Status::Partial, _) if self.pass == 0 && self.shared > 0 => Some("shared mutant"),
            _ => None,
        }
    }
}

fn tsv_cell(s: &str) -> String {
    s.replace(['\t', '\n'], " ")
}

/// The report: a header line, then one line per id in CR order. Deterministic.
pub fn tsv(rows: &[Row]) -> String {
    let mut out = String::from(TSV_HEADER);
    out.push('\n');
    for r in rows {
        let (home, mech) = match &r.home {
            Some(h) => (
                h.module().unwrap_or_else(|| "none".into()),
                h.mechanism.clone(),
            ),
            None => ("unhomed".into(), "".into()),
        };
        let four = match (r.multi, r.four_seat) {
            (_, true) => "yes",
            (true, false) => "needed",
            (false, false) => "-",
        };
        let cert = match r.cert {
            Some(Cert::A) => "A",
            Some(Cert::B) => "B",
            Some(Cert::C) => "C",
            None => "-",
        };
        let scen = if r.scenarios.is_empty() {
            "-".to_string()
        } else {
            r.scenarios.join(",")
        };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.id,
            r.status.word(),
            tsv_cell(&home),
            tsv_cell(&mech),
            r.pass,
            r.fail,
            r.dry,
            four,
            cert,
            tsv_cell(&scen),
            r.credit().unwrap_or("-")
        ));
    }
    out
}

/// One line: the count of ids per status, in status order, the `follows`
/// rows by strength ([`grades`]), then how many `partial` rows are a shared
/// mutant.
pub fn summary(rows: &[Row]) -> String {
    let mut n: BTreeMap<Status, usize> = BTreeMap::new();
    for r in rows {
        *n.entry(r.status).or_default() += 1;
    }
    let parts: Vec<String> = [
        Status::Follows,
        Status::Partial,
        Status::NotImpl,
        Status::NA,
        Status::Deferred,
    ]
    .iter()
    .map(|s| format!("{} {}", s.word(), n.get(s).copied().unwrap_or(0)))
    .collect();
    let (edge, fixture, weak) = strength::grades(rows);
    let shared = rows
        .iter()
        .filter(|r| r.credit() == Some("shared mutant"))
        .count();
    format!(
        "ledger: {} ids; {}; follows edge {edge}, fixture only {fixture}, switch-off or shared kill {weak}; partial shared mutant {shared}",
        rows.len(),
        parts.join(", "),
    )
}

/// The ticket for a row that does not `follow`, from the one template in 16.
pub fn ticket(r: &Row) -> Option<String> {
    if matches!(r.status, Status::Follows | Status::NA) {
        return None;
    }
    let module = r
        .home
        .as_ref()
        .and_then(Home::module)
        .unwrap_or_else(|| "unhomed".into());
    let area = module
        .strip_prefix("gx-")
        .and_then(|m| m.split("::").next())
        .unwrap_or("rules");
    let (home, mech, at) = match &r.home {
        Some(h) => (h.home.as_str(), h.mechanism.as_str(), h.at.as_str()),
        None => ("none", "none", "no rule map row"),
    };
    let group = &r.id[..3];
    let scen = if r.scenarios.is_empty() {
        format!("none yet: write one under scenarios/{group}/")
    } else {
        r.scenarios.join(", ")
    };
    let four = if r.multi && !r.four_seat {
        "\n- a passing four-seat scenario cites it"
    } else {
        ""
    };
    Some(format!(
        "title: CR {id}: {status} in {module}\n\
         labels: area/{area}, ledger/{status}\n\
         \n\
         Rule: CR {id}\n\
         Home: {home}\n\
         Mechanism: {mech} (rule map {at})\n\
         Status: {status} (pass {p}, fail {f}, dry {d})\n\
         Scenarios: {scen}\n\
         \n\
         Done when:\n\
         - at least one passing scenario cites CR {id} and none fails{four}\n\
         - the ledger row reads follows\n",
        id = r.id,
        status = r.status.word(),
        p = r.pass,
        f = r.fail,
        d = r.dry,
    ))
}

/// Scenarios a change affects: those citing an id whose home module a changed
/// path belongs to. A path `crates/gx-core/src/control/sba.rs` is module
/// `gx-core::control`; a change to `docs/rules/` or `scenarios/` affects the
/// scenarios citing that doc's ids or that file.
pub fn affected(
    homes: &BTreeMap<String, Home>,
    results: &[RunResult],
    changed: &[&str],
) -> Vec<String> {
    let mut mods: Vec<String> = Vec::new();
    let mut docs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for p in changed {
        let parts: Vec<&str> = p.split('/').collect();
        if let ["crates", krate, "src", rest @ ..] = parts.as_slice() {
            let first = rest
                .first()
                .map(|f| f.trim_end_matches(".rs"))
                .unwrap_or("lib");
            if first == "lib" || first == "main" {
                mods.push((*krate).to_string());
            } else {
                mods.push(format!("{krate}::{first}"));
            }
        } else if let ["docs", "rules", doc] = parts.as_slice() {
            docs.push(format!("docs/rules/{doc}"));
        } else if parts.first() == Some(&"scenarios") {
            files.push((*p).to_string());
        }
    }
    let hit = |id: &str| {
        homes.get(id).is_some_and(|h| {
            let m = h.module().unwrap_or_default();
            let doc = h.at.rsplit_once(':').map(|x| x.0).unwrap_or("");
            mods.iter().any(|c| {
                m == *c
                    || m.starts_with(&format!("{c}::"))
                    || (!c.contains("::") && m.split("::").next() == Some(c.as_str()))
            }) || docs.iter().any(|d| d == doc)
        })
    };
    let mut out: Vec<String> = results
        .iter()
        .filter(|r| files.contains(&r.path) || r.cites.iter().any(|c| hit(c)))
        .map(|r| r.path.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The repo root: the directory holding `tools/spike/cr-ids.txt`. Bazel tests run
/// in the runfiles tree, so the working directory is tried first; Cargo tests run
/// in the crate, so `CARGO_MANIFEST_DIR/../..` is next.
pub fn root() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(ws) = std::env::var_os("BUILD_WORKSPACE_DIRECTORY") {
        cands.push(PathBuf::from(ws));
    }
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd);
    }
    if let Some(m) = option_env!("CARGO_MANIFEST_DIR") {
        cands.push(Path::new(m).join("../.."));
    }
    cands
        .into_iter()
        .find(|c| c.join("tools/spike/cr-ids.txt").is_file())
}

/// Everything the ledger reads from the repo.
pub struct Inputs {
    pub pin: Pin,
    pub homes: BTreeMap<String, Home>,
    pub multi: Multiplayer,
    /// Ids that read `n/a` with a reason (`scenarios/unobservable.txt` and
    /// `scenarios/variant-only.txt`).
    pub unobservable: Unobservable,
    /// Rule-map problems (bad ids, ids homed twice) and `n/a`-list problems;
    /// `check.py` reports the rule-map ones too.
    pub problems: Vec<String>,
}

/// Reads the pin, every `docs/rules/*.md` rule map (sorted by file name) and the multiplayer list.
pub fn inputs(root: &Path) -> std::io::Result<Inputs> {
    let pin = Pin::parse(&std::fs::read_to_string(
        root.join("tools/spike/cr-ids.txt"),
    )?);
    let mut docs: Vec<PathBuf> = std::fs::read_dir(root.join("docs/rules"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    docs.sort();
    let mut homes = BTreeMap::new();
    let mut problems = Vec::new();
    for d in docs {
        let name = format!(
            "docs/rules/{}",
            d.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        );
        let (h, p) = rule_maps(&name, &std::fs::read_to_string(&d)?, &pin);
        for (id, home) in h {
            if let Some(prev) = homes.insert(id.clone(), home) {
                problems.push(format!("{id} homed in {} and {name}", prev.at));
            }
        }
        problems.extend(p);
    }
    let multi = std::fs::read_to_string(root.join("scenarios/multiplayer.txt"))
        .map(|t| Multiplayer::parse(&t))
        .unwrap_or_default();
    let (mut unobservable, p) = std::fs::read_to_string(root.join("scenarios/unobservable.txt"))
        .map(|t| Unobservable::parse(&t, &pin, "scenarios/unobservable.txt"))
        .unwrap_or_default();
    problems.extend(p);
    let (variant_only, p) = std::fs::read_to_string(root.join("scenarios/variant-only.txt"))
        .map(|t| Unobservable::parse(&t, &pin, "scenarios/variant-only.txt"))
        .unwrap_or_default();
    problems.extend(p);
    unobservable.merge(variant_only, &mut problems);
    Ok(Inputs {
        pin,
        homes,
        multi,
        unobservable,
        problems,
    })
}
