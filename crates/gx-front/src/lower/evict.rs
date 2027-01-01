//! `gx-front::lower::evict`: bounded retention for the keyed derived caches
//! that sit beside a release (`lowered-<key>.jsonl` with its `.idx`,
//! `verdicts-<key>.tsv`, `cmdr-decks-<version>-<key>.tsv`,
//! `source-<sha256>.jsonl`, `names-<key>.tsv`, `standins-<key>.tsv`). Each lowering-code change makes a
//! new key, so without eviction every key stays forever.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How many keys of each kind survive an eviction: more than the trees that work at one time on one machine, or
/// they delete each other's files. The largest kind, `lowered-`, takes about 200 MB a key and 16 s to build.
pub const KEEP_KEYS: usize = 32;

/// The cache kinds: file-name prefix and the extensions that make a key's files.
const CACHES: &[(&str, &[&str])] = &[
    ("lowered-", &["jsonl", "idx"]),
    ("verdicts-", &["tsv"]),
    ("cmdr-decks-", &["tsv"]),
    ("source-", &["jsonl"]),
    ("names-", &["tsv"]),
    ("standins-", &["tsv"]),
];

/// The (kind index, key) a file name belongs to, or `None` for anything else
/// (the release's own files, temporary files, unrelated names).
fn classify(name: &str) -> Option<(usize, &str)> {
    CACHES.iter().enumerate().find_map(|(i, (prefix, exts))| {
        let rest = name.strip_prefix(prefix)?;
        let (key, ext) = rest.rsplit_once('.')?;
        (!key.is_empty() && exts.contains(&ext)).then_some((i, key))
    })
}

/// After `written` was written, deletes the files of all but the newest
/// [`KEEP_KEYS`] keys of its kind in its directory (by newest file mtime per
/// key), never the key of `written`. Files of other kinds and the release's own
/// files are never touched. Best effort: a missing file (another process's
/// eviction) or any other error is ignored.
pub fn evict_old_keys(written: &Path) {
    let Some(dir) = written.parent() else { return };
    let Some(name) = written.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let Some((kind, own_key)) = classify(name) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut keys: BTreeMap<String, (SystemTime, Vec<PathBuf>)> = BTreeMap::new();
    for entry in entries.filter_map(Result::ok) {
        let file_name = entry.file_name();
        let Some((k, key)) = file_name.to_str().and_then(classify) else {
            continue;
        };
        if k != kind {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let slot = keys
            .entry(key.to_owned())
            .or_insert((SystemTime::UNIX_EPOCH, Vec::new()));
        slot.0 = slot.0.max(mtime);
        slot.1.push(entry.path());
    }
    let mut ranked: Vec<_> = keys.into_iter().collect();
    // The written key first, then newest first.
    ranked.sort_by(|a, b| {
        (b.0 == own_key)
            .cmp(&(a.0 == own_key))
            .then(b.1.0.cmp(&a.1.0))
            .then(a.0.cmp(&b.0))
    });
    for (_, (_, files)) in ranked.into_iter().skip(KEEP_KEYS) {
        for f in files {
            // NotFound: another process evicted it first. Fine.
            let _ = std::fs::remove_file(f);
        }
    }
}
