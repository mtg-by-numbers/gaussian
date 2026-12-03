//! `gx-front::lower::census`: one pass over a release's pool faces, lowering
//! every face it can, counting the rest by kind, and writing the lowered
//! faces, their byte-range index and the per-card verdicts to a [`Sink`].
//!
//! The pass and its process memo live here rather than in `lower.rs` (the
//! lowering itself): `lower` runs it for the beside-the-release caches, and
//! `lower::census_out` for the shared census's fixed names, so both come from
//! one implementation.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{CensusRun, Lowered, Refusal, Verdicts, cache, index, judge, tokens};
use crate::census::{Census, Schema};
use crate::ogram::{Error, Release};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type LoweredMemo = Vec<(PathBuf, Arc<Vec<Lowered>>)>;
type VerdictsMemo = Vec<(PathBuf, Arc<Verdicts>)>;

pub(super) static MEMO_LOWERED: Mutex<LoweredMemo> = Mutex::new(Vec::new());
pub(super) static MEMO_VERDICTS: Mutex<VerdictsMemo> = Mutex::new(Vec::new());
pub(super) static MEMO_INIT: Mutex<()> = Mutex::new(());

pub(super) fn memo_get<T>(memo: &Mutex<Vec<(PathBuf, Arc<T>)>>, dir: &Path) -> Option<Arc<T>> {
    memo.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(d, _)| d == dir)
        .map(|(_, v)| Arc::clone(v))
}

pub(super) fn memo_put<T>(memo: &Mutex<Vec<(PathBuf, Arc<T>)>>, dir: &Path, val: Arc<T>) {
    let mut m = memo.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, slot)) = m.iter_mut().find(|(d, _)| d == dir) {
        *slot = val;
    } else {
        m.push((dir.to_path_buf(), val));
    }
}

/// Where one census pass writes its three files.
#[derive(Clone, Debug)]
pub(super) struct Sink {
    /// The sealed lowered faces: `lowered-<key>.jsonl` beside the release, or
    /// `lowered.jsonl` in a shared census directory.
    pub lowered: PathBuf,
    /// The sealed byte-range sidecar of [`Sink::lowered`].
    pub idx: PathBuf,
    /// The sealed per-card verdicts: `verdicts-<key>.tsv`, or `verdicts.tsv`.
    pub verdicts: PathBuf,
}

impl Sink {
    /// The names the caches have always had beside the release (routed to
    /// `TEST_TMPDIR` for a read-only runfiles release), never the shared
    /// census's directory: that one is read only, by design.
    fn beside(dir: &Path) -> Self {
        let lowered = cache::beside_lowered_path(dir);
        Self {
            idx: lowered.with_extension("idx"),
            lowered,
            verdicts: cache::beside_verdicts_path(dir),
        }
    }
}

fn census_inner(rel: &Release, collect_tokens: bool, sink: &Sink) -> Result<CensusRun, Error> {
    let schema = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
    type Entry = (usize, Result<Lowered, Vec<Refusal>>, Vec<u8>);
    let mut by_card: BTreeMap<String, Entry> = BTreeMap::new();
    let mut token_faces = Vec::new();
    rel.faces(|f, line| {
        if !f.pool {
            return;
        }
        if collect_tokens {
            let profs = tokens::face_profiles(&f.card);
            if !profs.is_empty() {
                token_faces.push((f.oracle_id.clone(), profs));
            }
        }
        let e = by_card
            .entry(f.oracle_id.clone())
            .or_insert((0, Err(Vec::new()), Vec::new()));
        e.0 += 1;
        if e.0 > 1 {
            e.1 = Err(vec![format!("Layout::{}", f.layout)]);
            return;
        }
        e.1 = judge(&schema, f);
        if e.1.is_ok() {
            e.2 = line.to_vec();
        }
    })?;
    let mut c = Census::default();
    let mut cards = Vec::new();
    let mut verdicts = BTreeMap::new();
    let mut raw = Vec::new();
    for (id, (_, r, line)) in by_card {
        match r {
            Ok(l) => {
                c.count(Ok(()));
                cards.push(l);
                verdicts.insert(id, Vec::new());
                raw.extend_from_slice(&line);
                raw.push(b'\n');
            }
            Err(ks) => {
                verdicts.insert(id, ks.clone());
                c.count(Err(ks));
            }
        }
    }
    let sealed = cache::seal(&raw);
    cache::write_atomic(&sink.lowered, &sealed);
    index::write_sidecar(&sink.idx, &sealed, &cards);
    if let Some(vraw) = cache::format_verdicts(&verdicts) {
        cache::write_atomic(&sink.verdicts, &cache::seal(&vraw));
    }
    memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(cards.clone()));
    memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(verdicts.clone()));
    Ok(CensusRun {
        census: c,
        cards,
        verdicts,
        token_faces,
    })
}

/// One pass writing the beside-the-release caches of `rel`. The writes are
/// best effort: a release read from a read-only tree (Bazel runfiles) yields
/// the same cards, just without a cache for the next process.
pub(super) fn census_beside(rel: &Release, collect_tokens: bool) -> Result<CensusRun, Error> {
    census_inner(rel, collect_tokens, &Sink::beside(rel.dir()))
}

/// One pass writing the three files of `sink` (the shared census, whose
/// caller checks they landed: [`super::census_out::census_into`]).
pub(super) fn census_into_sink(rel: &Release, sink: &Sink) -> Result<CensusRun, Error> {
    census_inner(rel, false, sink)
}
