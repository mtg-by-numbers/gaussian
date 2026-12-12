//! Scenarios made from other scenarios: relations, and the three outcomes of a generated case.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Nothing here is tracked and nothing feeds the ledger: a case is text, judged once on a
//! fresh real engine, and written out as an ordinary `.scn` only when it fails.

pub mod relate;

use crate::dsl;
use crate::ledger::Pin;
use crate::run::{self, CoreEngine, Failure, Outcome};
use std::path::{Path, PathBuf};

/// One generated scenario: the template or relation that made it, a label, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub template: String,
    pub name: String,
    pub text: String,
}

/// What one case came to. Three outcomes, never mixed, and `Unsupported` for a case the
/// engine cannot run yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every expectation held.
    Pass,
    /// An `[expect]` fact differed: the engine is wrong, or the template says too much.
    Finding(String),
    /// Refused, an open decision, invalid or unobserved: the case is wrong.
    Misfit(String),
    /// The engine cannot run a statement yet.
    Unsupported(String),
}

/// Parses and runs the case on `engine`. Only [`Failure::Expectation`] is a finding; every
/// other failure, an invalid case and a parse error is a misfit; nothing else is a pass.
pub fn judge(case: &Case, pin: &Pin, engine: &mut CoreEngine) -> Verdict {
    let sc = match dsl::parse(&case.text) {
        Ok(sc) => sc,
        Err(p) => return Verdict::Misfit(format!("parse: {p}")),
    };
    let (outcome, cause) = run::run_traced(&sc, pin, engine);
    let first = |ps: &[dsl::Problem]| ps.first().map_or_else(String::new, ToString::to_string);
    match outcome {
        Outcome::Pass => Verdict::Pass,
        Outcome::Fail(ps) if cause == Some(Failure::Expectation) => Verdict::Finding(first(&ps)),
        Outcome::Fail(ps) => {
            let why = cause.map_or("fail", Failure::word);
            Verdict::Misfit(format!("{why}: {}", first(&ps)))
        }
        Outcome::Invalid(ps) => Verdict::Misfit(format!("invalid: {}", first(&ps))),
        Outcome::NotImpl(ps) => Verdict::Unsupported(first(&ps)),
        Outcome::Dry => Verdict::Misfit("dry: the engine observed nothing".to_string()),
    }
}

/// The word after `kw` on the first header line that starts with it.
fn header_word<'a>(text: &'a str, kw: &str) -> Option<&'a str> {
    text.lines()
        .take_while(|l| l.trim() != "[setup]")
        .find_map(|l| {
            l.strip_prefix(kw)?
                .strip_prefix(' ')?
                .split_whitespace()
                .next()
        })
}

/// Writes the case as an ordinary `.scn` under `dir`, in the folder of its first cited id,
/// named by its own `scenario` line. Returns the path.
pub fn write_failure(dir: &Path, case: &Case) -> std::io::Result<PathBuf> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, m.to_string());
    let name = header_word(&case.text, "scenario").ok_or_else(|| bad("no scenario line"))?;
    let id = header_word(&case.text, "cites").ok_or_else(|| bad("no cites line"))?;
    let group = id.get(..3).ok_or_else(|| bad("cited id too short"))?;
    let folder = dir.join(group);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{name}.scn"));
    std::fs::write(&path, &case.text)?;
    Ok(path)
}
