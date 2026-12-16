//! Sealed per-deck validation cache for [`super::DeckPool`].
//!
//! Caches the pure boolean verdict (`link::link` + format check) per
//! `(stem, content_fnv1a_64)` keyed by compiler/lowering/standin sources,
//! `standins` flag, and `format`, avoiding lowering and compiling all 109
//! precons on every warm startup when only a subset of pods is played.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gx_bench::real_cmdr::standins::stock_cache;
use gx_front::lower::cache::{seal, unseal, write_atomic};
use gx_front::{ogram, sha256};
use gx_prog::format::FormatId;

const VERSION: u32 = 1;

fn stock_key(dir: &Path) -> Option<String> {
    let stem = stock_cache::path(dir).file_stem()?.to_str()?.to_owned();
    Some(stem.strip_prefix("standins-").unwrap_or(&stem).to_owned())
}

fn path(standins: bool, format: FormatId) -> Option<PathBuf> {
    let dir = ogram::default_dir()?;
    let sk = stock_key(&dir)?;
    let raw = format!(
        "deckpool-v{VERSION}|{sk}|{}|{}",
        u8::from(standins),
        format as u8
    );
    let key = &sha256::hex(raw.as_bytes())[..16];
    Some(ogram::cache_dir(&dir).join(format!("deckpool-{key}.tsv")))
}

fn parse(bytes: &[u8]) -> BTreeMap<(String, u64), bool> {
    let mut out = BTreeMap::new();
    let Some(body) = unseal(bytes).and_then(|b| core::str::from_utf8(b).ok()) else {
        return out;
    };
    for line in body.lines() {
        let mut f = line.split('\t');
        let (Some(stem), Some(h), Some(ok)) = (f.next(), f.next(), f.next()) else {
            return BTreeMap::new();
        };
        let Ok(hash) = u64::from_str_radix(h, 16) else {
            return BTreeMap::new();
        };
        let valid = match ok {
            "1" => true,
            "0" => false,
            _ => return BTreeMap::new(),
        };
        if f.next().is_some() {
            return BTreeMap::new();
        }
        out.insert((stem.to_owned(), hash), valid);
    }
    out
}

fn render(entries: &BTreeMap<(String, u64), bool>) -> Vec<u8> {
    use std::fmt::Write;
    let mut out = String::with_capacity(entries.len() * 40);
    for ((stem, hash), &valid) in entries {
        if stem.contains(['\t', '\n', '\r']) {
            continue;
        }
        let _ = writeln!(out, "{stem}\t{hash:016x}\t{}", u8::from(valid));
    }
    out.into_bytes()
}

/// Loads cached `(stem, content_hash) -> valid` verdicts, or empty map on miss.
pub(super) fn load(standins: bool, format: FormatId) -> BTreeMap<(String, u64), bool> {
    let Some(p) = path(standins, format) else {
        return BTreeMap::new();
    };
    let Ok(bytes) = std::fs::read(&p) else {
        return BTreeMap::new();
    };
    parse(&bytes)
}

/// Atomically writes the sealed cache best-effort.
pub(super) fn save(standins: bool, format: FormatId, entries: &BTreeMap<(String, u64), bool>) {
    let Some(p) = path(standins, format) else {
        return;
    };
    write_atomic(&p, &seal(&render(entries)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_verdicts_round_trip_and_reject_tampering() {
        let mut entries = BTreeMap::new();
        entries.insert(("deck_a".to_owned(), 0x0123_4567_89ab_cdef), true);
        entries.insert(("deck_b".to_owned(), 0xfedc_ba98_7654_3210), false);
        entries.insert(("bad\tstem".to_owned(), 42), true);

        let mut sealed = seal(&render(&entries));
        let back = parse(&sealed);
        assert_eq!(back.len(), 2);
        assert_eq!(
            back.get(&("deck_a".to_owned(), 0x0123_4567_89ab_cdef)),
            Some(&true)
        );
        assert_eq!(
            back.get(&("deck_b".to_owned(), 0xfedc_ba98_7654_3210)),
            Some(&false)
        );

        let last = sealed.len() - 1;
        sealed[last] ^= 0xff;
        assert!(parse(&sealed).is_empty());
    }
}
