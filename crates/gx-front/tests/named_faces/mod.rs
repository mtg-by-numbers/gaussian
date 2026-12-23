//! The faces a test file names, read from the pinned release once per test process. A pass
//! over the release takes over two seconds of CPU, so a file with many tests on single
//! faces makes one pass and keeps the faces its own text names.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use gx_front::census::Schema;
use gx_front::ogram::{FaceRec, Release};

/// The release `open` gives and its faces whose Oracle id starts with an eight-character
/// word of `source`, in file order; `None` with no release. The file that includes this
/// module has its own copy of the store, so both arguments are the same at every call.
fn named(
    open: fn() -> Option<Release>,
    source: &str,
) -> Option<&'static (Release, Vec<FaceRec>)> {
    static NAMED: OnceLock<Option<(Release, Vec<FaceRec>)>> = OnceLock::new();
    NAMED
        .get_or_init(|| {
            let rel = open()?;
            let words: BTreeSet<&str> = source
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| w.len() == 8)
                .collect();
            let mut faces = Vec::new();
            rel.faces(|f, _| {
                if f.oracle_id.get(..8).is_some_and(|w| words.contains(w)) {
                    faces.push(f.clone());
                }
            })
            .expect("faces read");
            Some((rel, faces))
        })
        .as_ref()
}

/// The release's schema and the faces `source` names (`named`); `None` with no release.
/// `source` is the test file's own text (`include_str!`). The test file opens the release
/// itself, so the check of `card_data` in BUILD.bazel sees that it does.
pub fn faces(
    open: fn() -> Option<Release>,
    source: &str,
) -> Option<(Schema<'static>, &'static [FaceRec])> {
    let (rel, faces) = named(open, source)?;
    Some((Schema::new(&rel.schema).expect("schema types"), faces))
}
