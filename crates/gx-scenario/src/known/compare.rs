//! The repeated run: two reports compared
//! ([docs/compliance.md](../../../../docs/compliance.md), "Known results").

use gx_front::json::{self, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

/// A case that passed in the earlier report and has another verdict now (or is gone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regression {
    pub id: String,
    /// The new verdict word, or `missing` when the later report has no such case.
    pub now: String,
    pub note: String,
}

/// The verdict and note of each case in a report (the JSON lines; the summary line is skipped).
fn read(report: &str) -> BTreeMap<String, (String, String)> {
    let field = |v: &Value, k: &str| v.get(k).and_then(Value::str).unwrap_or("").to_string();
    report
        .lines()
        .filter_map(|l| json::parse(l.as_bytes()).ok())
        .filter(|v| v.get("verdict").is_some())
        .map(|v| (field(&v, "id"), (field(&v, "verdict"), field(&v, "note"))))
        .collect()
}

/// Every case `passed` in `last` that is not `passed` in `now`, by id.
pub fn regressions(last: &str, now: &str) -> Vec<Regression> {
    let now = read(now);
    read(last)
        .into_iter()
        .filter(|(_, (v, _))| v == "passed")
        .filter_map(|(id, _)| match now.get(&id) {
            Some((v, _)) if v == "passed" => None,
            Some((v, note)) => Some(Regression {
                id,
                now: v.clone(),
                note: note.clone(),
            }),
            None => Some(Regression {
                id,
                now: "missing".into(),
                note: String::new(),
            }),
        })
        .collect()
}

/// The comparison as text: one line per regression, then a summary line.
pub fn render(rs: &[Regression]) -> String {
    let mut out = String::new();
    for r in rs {
        writeln!(out, "passed -> {}: {} {}", r.now, r.id, r.note).unwrap();
    }
    writeln!(
        out,
        "{} cases went from passed to another verdict",
        rs.len()
    )
    .unwrap();
    out
}
