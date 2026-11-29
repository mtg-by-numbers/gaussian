//! Deck lists by Oracle id, kept in the gitignored card directory (the
//! repo holds no card names), and what blocks each from being seated.
//!
//! A list is a file `<release dir>/decks/<deck name>.txt`: one card per
//! line, `<oracle id> <count>` separated by white space (a missing count is
//! 1); blank lines and lines starting with `#` are skipped. [`report`]
//! says per list how many cards compile and, for each card that does not,
//! the refusal that blocks it (the front end's refusal kinds, the
//! compiler's `engine:` or `compile:` kind, or `pool:absent` for an id not
//! in the release's legal pool), counted by reason, ids only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gx_front::{lower, ogram};

use crate::real::Missing;

/// One deck list's report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListReport {
    /// The file's stem.
    pub name: String,
    /// Cards in the list (counts summed).
    pub cards: u32,
    /// Distinct Oracle ids.
    pub distinct: usize,
    /// Cards that compile (counts summed).
    pub compiled: u32,
    /// Cards blocked per refusal reason (counts summed; a card with several
    /// refusal kinds counts under each).
    pub reasons: BTreeMap<String, u32>,
    /// Each blocked Oracle id and its reasons.
    pub blocked: Vec<(String, Vec<String>)>,
    /// Every card compiles and the distinct cards fit the program's
    /// routine id space (1,023 cards): the deck can be seated.
    pub seatable: bool,
}

/// The routine id space of [`crate::real::RealBook`], in cards.
const ID_SPACE: usize = 1_023;

/// The list directory of the release at `release`.
pub fn dir_of(release: &Path) -> PathBuf {
    release.join("decks")
}

/// Parses one list: (Oracle id, count) lines.
pub fn parse(text: &str) -> Result<Vec<(String, u32)>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut w = line.split_whitespace();
        let id = w.next().unwrap_or_default().to_string();
        let count = match w.next() {
            Some(c) => c
                .parse::<u32>()
                .map_err(|_| format!("line {}: count {c:?}", n + 1))?,
            None => 1,
        };
        out.push((id, count));
    }
    Ok(out)
}

/// Every list in the release's `decks/` directory, reported; `Ok(empty)`
/// when there is no list, [`Missing::Absent`] with no release.
pub fn report() -> Result<Vec<ListReport>, Missing> {
    let release = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let mut files: Vec<PathBuf> = match std::fs::read_dir(dir_of(&release)) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "txt"))
            .collect(),
        Err(_) => return Ok(Vec::new()),
    };
    files.sort();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let rel = ogram::Release::open(&release).map_err(|e| broken(&e))?;
    let verdicts = lower::verdicts(&rel).map_err(|e| broken(&e))?;
    let lowered = lower::cached(&rel).map_err(|e| broken(&e))?;
    let st = gx_compile::filter::Subtypes::default();
    let mut why: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for l in &lowered {
        let r = gx_compile::layout::compile(&l.card, &st).err();
        why.insert(l.oracle_id.as_str(), r.into_iter().collect());
    }
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| broken(&e))?;
        let list = parse(&text).map_err(Missing::Broken)?;
        let mut r = ListReport {
            name: f
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ..ListReport::default()
        };
        let mut ids: Vec<&str> = list.iter().map(|(id, _)| id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        r.distinct = ids.len();
        for (id, n) in &list {
            r.cards += n;
            let reasons: Vec<String> = match (why.get(id.as_str()), verdicts.get(id)) {
                (Some(v), _) => v.clone(),
                (None, Some(ks)) if !ks.is_empty() => ks.clone(),
                _ => vec!["pool:absent".to_string()],
            };
            if reasons.is_empty() {
                r.compiled += n;
                continue;
            }
            for k in &reasons {
                *r.reasons.entry(k.clone()).or_default() += n;
            }
            r.blocked.push((id.clone(), reasons));
        }
        r.seatable = r.compiled == r.cards && r.distinct <= ID_SPACE && r.cards > 0;
        out.push(r);
    }
    Ok(out)
}
