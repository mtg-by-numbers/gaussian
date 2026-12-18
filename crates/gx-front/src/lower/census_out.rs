//! `gx-front::lower::census_out`: the shared census, written away from the
//! release tree under fixed names (`lowered.jsonl`, `lowered.idx`,
//! `verdicts.tsv`, `key.txt`) so one build of it serves every data test of a
//! release instead of each test binary deriving the table for itself.
//!
//! The Bazel `genrule` (`//crates/gx-front:census_table`, `tools/build/card_data.bzl`)
//! is keyed on the release's files and on the `gx-front` sources that build the
//! binary, so the names are fixed and the key, not a name, says which lowering
//! wrote them: readers compare `key.txt` with [`cache::key`] first (`cache::census_dir`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::cache;
use super::census::{Sink, census_into_sink};
use crate::ogram::{Error, Release};
use std::path::Path;

/// The sealed lowered faces of the release's pool.
pub const LOWERED_FILE: &str = "lowered.jsonl";
/// The sealed byte-range sidecar of [`LOWERED_FILE`].
pub const INDEX_FILE: &str = "lowered.idx";
/// The sealed per-card verdicts of the same pass.
pub const VERDICTS_FILE: &str = "verdicts.tsv";
/// The lowering cache key the three files were made at: one hex line, [`cache::key`]
/// (`UNPINNED <tag> <key>` for a release that is not the pin).
pub const KEY_FILE: &str = "key.txt";

/// Runs the census pass and writes it into `out` under the fixed names above.
///
/// A wrong release, an unwritable `out` or an output that did not land is an
/// error: the shared census either exists for its key or the caller re-derives,
/// never a silent partial table.
pub fn census_into(rel: &Release, out: &Path) -> Result<(), Error> {
    let sink = Sink {
        lowered: out.join(LOWERED_FILE),
        idx: out.join(INDEX_FILE),
        verdicts: out.join(VERDICTS_FILE),
    };
    std::fs::create_dir_all(out).map_err(|e| Error::Io(out.to_path_buf(), e))?;
    census_into_sink(rel, &sink)?;
    // An unpinned release's key line says so and names the tag: it is never
    // `cache::key()`, so no reader takes the directory for the shared census.
    let key = if rel.is_unpinned() {
        format!("UNPINNED {} {}\n", rel.tag(), cache::key())
    } else {
        format!("{}\n", cache::key())
    };
    cache::write_atomic(&out.join(KEY_FILE), key.as_bytes());
    for name in [LOWERED_FILE, INDEX_FILE, VERDICTS_FILE, KEY_FILE] {
        let path = out.join(name);
        if !path.is_file() {
            return Err(Error::Io(
                path,
                std::io::Error::from(std::io::ErrorKind::NotFound),
            ));
        }
    }
    Ok(())
}
