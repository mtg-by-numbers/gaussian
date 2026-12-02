//! `gx-front::lower::cache`: paths, integrity sealing, atomic writes and
//! codecs for the lowered-faces and verdicts caches (D-lowering cache key),
//! hashed from everything `lowered()` reads.
//!
//! Design: module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{
    LOWERED, LOWERED_PREFIX, Lowered, Refusal, SOURCE, Verdicts, effects, families, judge, mech,
    statics, tokens,
};
use crate::census::Schema;
use crate::ogram::{FaceRec, Release};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const HEADER_MAGIC: &str = "gx-cache";
const HEADER_VERSION: &str = "1";
const MAX_TMP_ATTEMPTS: usize = 16;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The kind lists `lowered()` consults besides [`LOWERED`], formatted for the key.
fn kinds_key() -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}",
        statics::KINDS,
        tokens::KINDS,
        effects::KINDS,
        mech::LOWERED,
        mech::MECHANICS,
    )
}

/// The 16-hex-character key of the current lowering cache (faces hash,
/// `lower.rs` text, kind lists and family keys), for sibling derived caches.
pub fn key() -> String {
    cache_key(SOURCE, &kinds_key())[..16].to_owned()
}

/// The lowerable-faces cache of this lowering in a release directory: its
/// name carries the faces hash and a hash of [`LOWERED`], this file's text
/// ([`SOURCE`]), every list `lowered()` reads and every family's name,
/// version and kinds ([`families::key`]), so a changed lowering never reads
/// a stale cache.
pub(super) fn cache_path(dir: &Path) -> PathBuf {
    dir.join(format!("lowered-{}.jsonl", key()))
}

/// The per-card verdicts cache matching [`cache_path`].
pub(super) fn verdicts_cache_path(dir: &Path) -> PathBuf {
    dir.join(format!("verdicts-{}.tsv", key()))
}

/// The cache key for a given text of `lower.rs` and joined kind lists.
fn cache_key(source: &str, kinds: &str) -> String {
    crate::sha256::hex(
        format!(
            "{}|{}|{LOWERED:?}|{LOWERED_PREFIX:?}|{kinds}|{}",
            crate::ogram::FACES_SHA256,
            crate::sha256::hex(source.as_bytes()),
            families::key()
        )
        .as_bytes(),
    )
}

/// Prepends a `gx-cache 1 <lines> <sha256-hex>\n` header to `body`, where
/// `<lines>` is the count of `\n`-terminated lines in `body` and the digest is
/// the SHA-256 of `body`.
pub fn seal(body: &[u8]) -> Vec<u8> {
    let lines = body.iter().filter(|&&b| b == b'\n').count();
    let hash = crate::sha256::hex(body);
    let header = format!("{HEADER_MAGIC} {HEADER_VERSION} {lines} {hash}\n");
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(body);
    out
}

/// Validates a file sealed with [`seal`] and returns the body slice on
/// success. Returns `None` if the header is missing or malformed, the body's
/// line count or trailing newline does not match, or the SHA-256 digest fails.
pub fn unseal(file: &[u8]) -> Option<&[u8]> {
    let nl = file.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&file[..nl]).ok()?;
    let body = &file[nl + 1..];

    let mut parts = header.split(' ');
    let magic = parts.next()?;
    let version = parts.next()?;
    let lines_str = parts.next()?;
    let hash = parts.next()?;
    if parts.next().is_some()
        || magic != HEADER_MAGIC
        || version != HEADER_VERSION
        || !lines_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let expected_lines: usize = lines_str.parse().ok()?;
    let valid_lines = if body.is_empty() {
        expected_lines == 0
    } else {
        body.ends_with(b"\n") && body.iter().filter(|&&b| b == b'\n').count() == expected_lines
    };
    if !valid_lines || hash.len() != 64 || crate::sha256::hex(body) != hash {
        return None;
    }
    Some(body)
}

/// Writes `bytes` to `path` via an exclusively created sibling temporary file
/// `<file name>.tmp-<pid>-<n>` and an atomic rename, so concurrent writers
/// never truncate an inode another writer already renamed into place. On any
/// error (including a read-only or missing directory) removes any temporary
/// file it created and returns silently.
pub fn write_atomic(path: &Path, bytes: &[u8]) {
    let Some(file_name) = path.file_name() else {
        return;
    };
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let pid = std::process::id();
    for _ in 0..MAX_TMP_ATTEMPTS {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut tmp_name = file_name.to_os_string();
        tmp_name.push(format!(".tmp-{pid}-{n}"));
        let tmp = parent.join(tmp_name);
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(mut file) => {
                let written = file.write_all(bytes);
                drop(file);
                if written.is_err() || std::fs::rename(&tmp, path).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return,
        }
    }
}

pub(super) fn format_verdicts(verdicts: &Verdicts) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (id, ks) in verdicts {
        if id.contains(['\t', '\n']) || ks.iter().any(|k| k.contains(['\t', '\n'])) {
            return None;
        }
        out.extend_from_slice(id.as_bytes());
        for k in ks {
            out.push(b'\t');
            out.extend_from_slice(k.as_bytes());
        }
        out.push(b'\n');
    }
    Some(out)
}

pub(super) fn parse_verdicts(bytes: &[u8]) -> Option<Verdicts> {
    let body = unseal(bytes)?;
    let text = std::str::from_utf8(body).ok()?;
    let mut out = BTreeMap::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.split('\t');
        let id = parts.next()?.to_owned();
        let ks: Vec<Refusal> = parts.map(str::to_owned).collect();
        out.insert(id, ks);
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn read_lowered_cache(
    rel: &Release,
) -> Result<Option<Vec<Lowered>>, crate::ogram::Error> {
    let Ok(bytes) = std::fs::read(cache_path(rel.dir())) else {
        return Ok(None);
    };
    let Some(body) = unseal(&bytes) else {
        return Ok(None);
    };
    let schema = Schema::new(&rel.schema).ok_or(crate::ogram::Error::Pin("schema types"))?;
    let mut out = Vec::new();
    for line in body.split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
        let Ok(v) = crate::json::parse(line) else {
            return Ok(None);
        };
        let f = FaceRec::of(v);
        if let Ok(l) = judge(&schema, &f) {
            out.push(l);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

#[cfg(test)]
mod key_tests {
    use super::*;

    fn lists(s: &[&str], t: &[&str], e: &[&str], m: &[&str], ms: &[&str]) -> String {
        format!("{s:?}|{t:?}|{e:?}|{m:?}|{ms:?}")
    }

    #[test]
    fn a_lowering_source_change_changes_the_cache_key() {
        let k = kinds_key();
        assert_eq!(cache_key(SOURCE, &k), cache_key(SOURCE, &k));
        assert_ne!(
            cache_key(SOURCE, &k),
            cache_key(&format!("{SOURCE}\n// edit"), &k)
        );
    }

    #[test]
    fn each_kind_list_is_in_the_cache_key() {
        let base = ["a"; 5].as_slice();
        let wide = ["b"; 5].as_slice();
        let m: &[&str] = &["m"];
        let ms: &[&str] = &["x"];
        let same = cache_key(SOURCE, &lists(base, base, base, m, ms));
        assert_eq!(same, cache_key(SOURCE, &lists(base, base, base, m, ms)));
        assert_ne!(same, cache_key(SOURCE, &lists(wide, base, base, m, ms)));
        assert_ne!(same, cache_key(SOURCE, &lists(base, wide, base, m, ms)));
        assert_ne!(same, cache_key(SOURCE, &lists(base, base, wide, m, ms)));
        assert_ne!(
            same,
            cache_key(SOURCE, &lists(base, base, base, &["m", "n"], ms))
        );
        assert_ne!(
            same,
            cache_key(SOURCE, &lists(base, base, base, m, &["x", "y"]))
        );
        // The live key reads the live lists.
        assert_eq!(
            kinds_key(),
            lists(
                &statics::KINDS,
                &tokens::KINDS,
                &effects::KINDS,
                mech::LOWERED,
                &mech::MECHANICS
            )
        );
    }

    #[test]
    fn verdicts_cache_requires_a_valid_seal() {
        let mut expected = BTreeMap::new();
        expected.insert("id-1".to_owned(), Vec::new());
        expected.insert("id-2".to_owned(), vec!["Effect::Stub".to_owned()]);
        let raw = format_verdicts(&expected).expect("format verdicts");
        assert_eq!(parse_verdicts(&raw), None);
        let sealed = seal(&raw);
        assert_eq!(parse_verdicts(&sealed), Some(expected));
        let nl = sealed.iter().position(|&b| b == b'\n').expect("header") + 1;
        let second_nl = nl
            + sealed[nl..]
                .iter()
                .position(|&b| b == b'\n')
                .expect("first line")
            + 1;
        assert_eq!(parse_verdicts(&sealed[..second_nl]), None);
    }
}
