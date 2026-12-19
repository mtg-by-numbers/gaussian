//! `gx-front::ogram::unpinned`: a release that is not the pin.
//!
//! [`Release::open`] refuses everything but the one pinned release. Release day
//! and the rehearsal before it need the front end's verdicts on the next
//! release, and the only way was to edit the pin constants and rebuild.
//! [`Release::open_unpinned`] opens a directory against its own `SHA256SUMS`
//! instead: every file hashes to its line there, the manifest names the same
//! faces and source hashes, and the manifest's and the schema file's schema
//! version is [`SCHEMA_VERSION`] (the front end reads one schema). The tag and
//! the hash pins are skipped.
//!
//! It is `pub` but called by nothing except the `gx-census` binary; its
//! output is marked (`key.txt` names the tag and says `UNPINNED`) so it is
//! never mistaken for the shared census.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{
    Error, FACES_SHA256, Release, SCHEMA_FILE, SCHEMA_VERSION, SOURCE_SHA256, TAG, read, sums_line,
};
use crate::json::{self, Value};
use crate::sha256;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

/// A release's tag and the hashes its two archives must have.
pub(super) struct Sums {
    pub(super) tag: String,
    pub(super) faces: String,
    pub(super) source: String,
    pub(super) unpinned: bool,
}

impl Sums {
    pub(super) fn pinned() -> Self {
        Self {
            tag: TAG.to_owned(),
            faces: FACES_SHA256.to_owned(),
            source: SOURCE_SHA256.to_owned(),
            unpinned: false,
        }
    }
}

/// A census pool the caller names, with the digest of its sorted ids: the
/// per-directory memos key on it, so two selections of one directory never
/// share a table (#6199).
pub(super) struct NamedPool {
    pub(super) ids: Arc<BTreeSet<String>>,
    key: String,
}

impl Release {
    /// Opens the release in `dir` against its own `SHA256SUMS`, not the pins.
    ///
    /// Refused: a sums file without the manifest, faces or source line; a file
    /// whose hash is not its line; a manifest naming other hashes than the
    /// sums; a manifest or schema file of another schema version than
    /// [`SCHEMA_VERSION`]. The two archives are hashed here, so a bad one is
    /// refused at open, not at the first read.
    pub fn open_unpinned(dir: &Path) -> Result<Self, Error> {
        let sums = String::from_utf8_lossy(&read(&dir.join("SHA256SUMS"))?).into_owned();
        let line = |file: &str, what: &'static str| {
            sums_line(&sums, file)
                .map(str::to_owned)
                .ok_or(Error::Pin(what))
        };
        let manifest = line("manifest.json", "SHA256SUMS manifest line")?;
        let faces = line("faces.jsonl.gz", "SHA256SUMS faces line")?;
        let source = line("oracle-source.jsonl.gz", "SHA256SUMS source line")?;
        let mbytes = read(&dir.join("manifest.json"))?;
        if sha256::hex(&mbytes) != manifest {
            return Err(Error::Hash("manifest.json"));
        }
        let m = json::parse(&mbytes).map_err(|e| Error::Json("manifest.json", e))?;
        let tag = m
            .get("tag")
            .and_then(Value::str)
            .ok_or(Error::Pin("manifest tag"))?;
        let sv = m.get("model").and_then(|x| x.get("schema_version"));
        if sv.and_then(Value::int) != Some(SCHEMA_VERSION) {
            return Err(Error::Pin("manifest schema_version"));
        }
        let named = |k: &str, sub: &str| m.get(k).and_then(|a| a.get(sub)).and_then(Value::str);
        let faces_asset = m.get("assets").and_then(|a| a.get("faces.jsonl.gz"));
        if faces_asset
            .and_then(|a| a.get("sha256"))
            .and_then(Value::str)
            != Some(&faces)
        {
            return Err(Error::Pin("manifest faces sha256"));
        }
        if named("source_oracle", "sha256") != Some(&source) {
            return Err(Error::Pin("manifest source sha256"));
        }
        let sbytes = read(&dir.join(SCHEMA_FILE))?;
        // The schema file is listed in the sums only by some releases.
        if sums_line(&sums, SCHEMA_FILE).is_some_and(|h| h != sha256::hex(&sbytes)) {
            return Err(Error::Hash(SCHEMA_FILE));
        }
        let schema = json::parse(&sbytes).map_err(|e| Error::Json(SCHEMA_FILE, e))?;
        if schema.get("schema_version").and_then(Value::int) != Some(SCHEMA_VERSION) {
            return Err(Error::Pin("schema schema_version"));
        }
        let rel = Self {
            dir: dir.to_path_buf(),
            schema,
            sums: Sums {
                tag: tag.to_owned(),
                faces: faces.clone(),
                source: source.clone(),
                unpinned: true,
            },
            pool_ids: None,
        };
        rel.packed("faces.jsonl.gz", &faces)?;
        rel.packed("oracle-source.jsonl.gz", &source)?;
        Ok(rel)
    }

    /// This release with the census pool the caller names (Oracle ids): a
    /// card not in `ids` is no pool card, and every card in it is, whatever its
    /// legality (a card before its release is legal in no format).
    #[must_use]
    ///
    /// A named pool's tables are held per selection in the process memo and
    /// never written to or read from the caches beside the release or the
    /// shared census, which hold the rule's pool only (#6199).
    pub fn with_pool_ids(mut self, ids: BTreeSet<String>) -> Self {
        let mut joined = String::new();
        for id in &ids {
            joined.push_str(id);
            joined.push('\n');
        }
        let key = sha256::hex(joined.as_bytes());
        self.pool_ids = Some(NamedPool {
            ids: Arc::new(ids),
            key,
        });
        self
    }

    /// The digest of the named pool's ids, or `None` for the rule's pool: the
    /// lowering memos key on it beside [`Release::dir`].
    pub(crate) fn pool_key(&self) -> Option<&str> {
        self.pool_ids.as_ref().map(|p| p.key.as_str())
    }

    /// The release's tag: the pin's, or the manifest's of an unpinned one.
    pub fn tag(&self) -> &str {
        &self.sums.tag
    }

    /// Whether the release was opened by [`Release::open_unpinned`].
    pub fn is_unpinned(&self) -> bool {
        self.sums.unpinned
    }
}
