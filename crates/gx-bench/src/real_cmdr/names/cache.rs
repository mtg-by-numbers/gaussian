//! Sealed on-disk cache of the release's card names (`names-<key>.tsv`),
//! avoiding unpacking and JSON-parsing `faces.jsonl.gz` (~2.3s) on every launch.
//!
//! Format and cache key match `examples/xengine/names_cache.rs` and
//! `gx_front::lower::evict`, so existing `names-<key>.tsv` files beside the
//! release are reused directly.

use std::path::{Path, PathBuf};

use gx_front::lower::cache::{seal, unseal, write_atomic};
use gx_front::{ogram, sha256};

use super::Names;
use crate::real::Missing;

/// File layout version (matches `xengine/names_cache.rs`).
const VERSION: u32 = 1;

type Face = (String, i64, String, bool);

/// 16-hex-character key from the release's pinned hashes and [`VERSION`].
fn key() -> String {
    let text = format!(
        "names-v{VERSION}|{}|{}|{}",
        ogram::FACES_SHA256,
        ogram::SOURCE_SHA256,
        ogram::SCHEMA_SHA256
    );
    sha256::hex(text.as_bytes())[..16].to_owned()
}

fn path_in(dir: &Path) -> PathBuf {
    ogram::cache_dir(dir).join(format!("names-{}.tsv", key()))
}

fn format_faces(faces: &[Face]) -> Option<Vec<u8>> {
    use std::fmt::Write;
    let mut out = String::with_capacity(faces.len() * 64);
    for (id, k, name, pool) in faces {
        if id.contains(['\t', '\n']) || name.contains(['\t', '\n']) {
            return None;
        }
        let _ = writeln!(out, "{id}\t{k}\t{}\t{name}", u8::from(*pool));
    }
    Some(out.into_bytes())
}

fn parse_faces(file: &[u8]) -> Option<Vec<Face>> {
    let text = std::str::from_utf8(unseal(file)?).ok()?;
    let mut out = Vec::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        let id = f.next()?.to_owned();
        let k = f.next()?.parse().ok()?;
        let pool = match f.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let name = f.next()?.to_owned();
        if f.next().is_some() || id.is_empty() {
            return None;
        }
        out.push((id, k, name, pool));
    }
    (!out.is_empty()).then_some(out)
}

/// Loads the release's names from `names-<key>.tsv` when whole and sealed,
/// otherwise reads `faces.jsonl.gz` and writes the cache best-effort.
pub(super) fn load() -> Result<Names, Missing> {
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let path = path_in(&dir);
    if let Ok(bytes) = std::fs::read(&path)
        && let Some(faces) = parse_faces(&bytes)
    {
        return Ok(Names::of(faces));
    }
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let mut faces = Vec::new();
    rel.faces(|f, _| {
        faces.push((f.oracle_id.clone(), f.face_index, f.name.clone(), f.pool));
    })
    .map_err(|e| broken(&e))?;
    if let Some(raw) = format_faces(&faces) {
        write_atomic(&path, &seal(&raw));
    }
    Ok(Names::of(faces))
}
