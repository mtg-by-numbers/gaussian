//! `gx_front::ogram::source_cache`: the sealed, on-disk cache of the
//! [`SourceIndex`] pass over `oracle-source.jsonl.gz`.
//!
//! A read-only release (Bazel runfiles) writes into [`crate::ogram::cache_dir`]
//! (`TEST_TMPDIR`) instead. The cache is trusted exactly as the lowered cache
//! is: its name carries the pinned archive SHA-256, and [`crate::lower::cache::unseal`]
//! checks its own digest and line count on every load, so a missing, short or
//! altered file falls back to hashing and inflating the archive, then rewrites
//! the cache.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{SOURCE_SHA256, SourceIndex};
use crate::lower::cache::{seal, unseal, write_atomic};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The pool rule the cache holds; a new rule renames the file, so a cache built
/// under an older rule is never read (`p3`: any tracked paper format, legal,
/// restricted or banned, no paper test).
const RULE: &str = "p3";

/// The cache file for the archive with SHA-256 `sha`, beside the lowered cache.
pub fn path(dir: &Path, sha: &str) -> PathBuf {
    crate::ogram::cache_dir(dir).join(format!("source-{sha}-{RULE}.jsonl"))
}

/// The cache file for the pinned archive.
fn pinned_path(dir: &Path) -> PathBuf {
    path(dir, SOURCE_SHA256)
}

/// The cached [`SourceIndex`] of the pinned archive, when the file is present,
/// sealed and parses.
pub(super) fn read(dir: &Path) -> Option<SourceIndex> {
    let bytes = std::fs::read(pinned_path(dir)).ok()?;
    let body = unseal(&bytes)?;
    parse(std::str::from_utf8(body).ok()?)
}

/// Writes `index` as a sealed cache beside the release, atomically and
/// silently (a read-only release keeps reading without one).
pub(super) fn write(dir: &Path, index: &SourceIndex) {
    let mut body = String::new();
    for (id, codes) in index.legalities.iter() {
        body.push_str("L\t");
        escape(&mut body, id);
        body.push('\t');
        for &c in codes {
            body.push(char::from(b'0' + c));
        }
        body.push('\n');
    }
    for id in index.pool.iter() {
        body.push_str("P\t");
        escape(&mut body, id);
        body.push('\n');
    }
    for (id, bits) in index.color_identities.iter() {
        body.push_str("C\t");
        escape(&mut body, id);
        body.push('\t');
        body.push_str(&format!("{bits:02x}"));
        body.push('\n');
    }
    for (id, text) in index.rules_text.iter() {
        body.push_str("R\t");
        escape(&mut body, id);
        body.push('\t');
        escape(&mut body, text);
        body.push('\n');
    }
    write_atomic(&pinned_path(dir), &seal(body.as_bytes()));
}

fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next()? {
            '\\' => out.push('\\'),
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            _ => return None,
        }
    }
    Some(out)
}

fn parse(text: &str) -> Option<SourceIndex> {
    let mut pool = BTreeSet::new();
    let mut legalities = BTreeMap::new();
    let mut rules_text = BTreeMap::new();
    let mut color_identities = BTreeMap::new();
    for line in text.split('\n').filter(|l| !l.is_empty()) {
        let mut p = line.split('\t');
        match p.next()? {
            "L" => {
                let id = unescape(p.next()?)?;
                let codes = p.next()?;
                if p.next().is_some() || codes.len() != 7 {
                    return None;
                }
                let mut c = [0u8; 7];
                for (slot, d) in c.iter_mut().zip(codes.bytes()) {
                    *slot = d.checked_sub(b'0').filter(|x| *x <= 3)?;
                }
                legalities.insert(id, c);
            }
            "P" => {
                let id = unescape(p.next()?)?;
                if p.next().is_some() {
                    return None;
                }
                pool.insert(id);
            }
            "C" => {
                let id = unescape(p.next()?)?;
                let bits = u8::from_str_radix(p.next()?, 16).ok()?;
                if p.next().is_some() {
                    return None;
                }
                color_identities.insert(id, bits);
            }
            "R" => {
                let id = unescape(p.next()?)?;
                let text = unescape(p.next()?)?;
                if p.next().is_some() {
                    return None;
                }
                rules_text.insert(id, text);
            }
            _ => return None,
        }
    }
    (!pool.is_empty() && !legalities.is_empty()).then_some(SourceIndex {
        pool: Arc::new(pool),
        legalities: Arc::new(legalities),
        rules_text: Arc::new(rules_text),
        color_identities: Arc::new(color_identities),
    })
}
