//! `gx-front::lower::cache`: the names of the lowered-faces and verdicts
//! caches (D-lowering cache key), hashed from everything `lowered()` reads.
//!
//! Design: module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{LOWERED, LOWERED_PREFIX, SOURCE, effects, families, mech, statics, tokens};
use std::path::{Path, PathBuf};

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

/// The lowerable-faces cache of this lowering in a release directory: its
/// name carries the faces hash and a hash of [`LOWERED`], this file's text
/// ([`SOURCE`]), every list `lowered()` reads and every family's name,
/// version and kinds ([`families::key`]), so a changed lowering never reads
/// a stale cache.
pub(super) fn cache_path(dir: &Path) -> PathBuf {
    let key = cache_key(SOURCE, &kinds_key());
    dir.join(format!("lowered-{}.jsonl", &key[..16]))
}

/// The per-card verdicts cache matching [`cache_path`].
pub(super) fn verdicts_cache_path(dir: &Path) -> PathBuf {
    let key = cache_key(SOURCE, &kinds_key());
    dir.join(format!("verdicts-{}.tsv", &key[..16]))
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

#[cfg(test)]
mod key_tests {
    use super::*;

    fn lists(s: [&str; 5], t: [&str; 5], e: [&str; 5], m: &[&str], ms: &[&str]) -> String {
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
        let base = ["a"; 5];
        let wide = ["b"; 5];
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
                statics::KINDS,
                tokens::KINDS,
                effects::KINDS,
                mech::LOWERED,
                &mech::MECHANICS
            )
        );
    }
}
