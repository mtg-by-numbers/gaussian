//! `gx-front::ogram`: Oracle text to IR through oracle-grammar.
//!
//! The parser runs upstream; gaussian reads one pinned face release of it
//! (docs/open-questions.md L2). A release is a directory holding
//! `faces.jsonl.gz` (one face per line, its readings as the parser's IR),
//! `oracle-source.jsonl.gz` (the Scryfall Oracle snapshot it parsed, read
//! here only for legality and paper printing: the pool), `manifest.json`, `SHA256SUMS`, and the frozen IR schema of the release's
//! schema version as `schema-241.json` (rebuilt from oracle-grammar's
//! `crates/oracle-ir/schema/history/` deltas). Its files carry card text, so they
//! live outside the repository: [`default_dir`] checks `GX_ORACLE_DIR` first,
//! else `GX_ORACLE_RUNFILE` resolved under `TEST_SRCDIR` (or `RUNFILES_DIR`),
//! else the gitignored `.cards/oracle-grammar/` at the workspace root, and any
//! directory can be passed to [`Release::open`]. With no release present, tests
//! that need one skip and say so, unless `GX_ORACLE_REQUIRE` is set (non-empty
//! and not `0`), in which case missing data panics.
//!
//! [`Release::open`] checks the pins: the manifest and faces hashes in
//! `SHA256SUMS`, the faces hash the manifest names, the release tag, the
//! manifest's schema version and the schema file's own hash and version.
//! [`Release::faces`] decodes the faces and hands each face to a callback as
//! a [`FaceRec`]; the IR stays a [`Value`] that [`crate::census`] walks by
//! the schema (type-directed, so field names are never kinds).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::json::{self, Value};
use crate::{inflate, sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub mod source_cache;
mod unpinned;
use unpinned::{NamedPool, Sums};

/// The pinned release tag.
pub const TAG: &str = "faces-oracle-20261219100206-s241-g0.25.0-r4";
/// SHA-256 of the pinned release's `faces.jsonl.gz`.
pub const FACES_SHA256: &str = "093c18b92cad5ee38ae497056718776d27a46a1f595680ea69c84efce7e3142d";
/// SHA-256 of the pinned release's `manifest.json`.
pub const MANIFEST_SHA256: &str =
    "c58a5f2198ae416edb6c70f093f1523b77c7c0bec04caaa53b3d380008581445";
/// SHA-256 of the pinned release's `oracle-source.jsonl.gz`.
pub const SOURCE_SHA256: &str = "f46635c8e8ae810202238627fd954eaec453735918f7b2384c50e6b77e1530f3";
/// The IR schema version the release is built at.
pub const SCHEMA_VERSION: i64 = 241;
/// SHA-256 of oracle-grammar's frozen schema 241 descriptor.
pub const SCHEMA_SHA256: &str = "05b67c8c402a166ceab545715f71fda0c6a1f1caf9253746a6a716ff677c3034";
/// The schema file's name inside a release directory.
pub const SCHEMA_FILE: &str = "schema-241.json";
/// The snapshot's `legalities` keys [`Release::legalities`] reads, in the
/// legality word's field order (`gx_prog::format::legality::FIELDS`).
pub const LEGALITY_FORMATS: [&str; 7] = [
    "commander",
    "legacy",
    "vintage",
    "pauper",
    "modern",
    "pioneer",
    "standard",
];

/// Why a release was refused.
#[derive(Debug)]
pub enum Error {
    /// A file is missing or unreadable.
    Io(PathBuf, std::io::Error),
    /// A file's hash is not the pinned one.
    Hash(&'static str),
    /// A manifest or schema field disagrees with the pin.
    Pin(&'static str),
    /// A JSON file or line did not parse.
    Json(&'static str, json::Error),
    /// The faces did not decompress.
    Gzip(inflate::Error),
}

impl From<inflate::Error> for Error {
    fn from(e: inflate::Error) -> Self {
        Self::Gzip(e)
    }
}

/// The run-time variable naming the release directory (absolute; it holds
/// `manifest.json`), used by Cargo, developer shells and tools.
pub const DIR_ENV: &str = "GX_ORACLE_DIR";
/// The run-time variable carrying Bazel's `rlocationpath` to
/// `@oracle_grammar//:manifest.json`, resolved under `TEST_SRCDIR` (else
/// `RUNFILES_DIR`) and taken as its parent directory.
pub const RUNFILE_ENV: &str = "GX_ORACLE_RUNFILE";
/// Set to anything but empty or `0` where the release must be present:
/// [`default_dir`] then panics with [`ABSENT`] instead of returning `None`,
/// so a skip cannot pass.
pub const REQUIRE_ENV: &str = "GX_ORACLE_REQUIRE";

/// Inputs to [`locate`], read from the process environment by [`default_dir`].
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    /// `GX_ORACLE_DIR` when set and non-empty.
    pub dir: Option<&'a Path>,
    /// `GX_ORACLE_RUNFILE` when set and non-empty.
    pub runfile: Option<&'a Path>,
    /// `TEST_SRCDIR` (else `RUNFILES_DIR`) when set and non-empty.
    pub runfiles_dir: Option<&'a Path>,
    /// `GX_ORACLE_REQUIRE` set to anything but empty or `0`.
    pub require: bool,
    /// Workspace root holding `.cards/oracle-grammar/`.
    pub workspace: &'a Path,
}

/// Whether a `GX_ORACLE_REQUIRE` value requires the release: `true` unless `v`
/// is `None`, empty, or `"0"`.
pub fn required(v: Option<&std::ffi::OsStr>) -> bool {
    v.is_some_and(|s| !s.is_empty() && s != "0")
}

/// A path environment variable (`GX_ORACLE_DIR`, `GX_ORACLE_RUNFILE`,
/// `TEST_SRCDIR`, `RUNFILES_DIR`, `TEST_TMPDIR`), treating `None` or an empty
/// value as unset.
pub fn env_dir(v: Option<std::ffi::OsString>) -> Option<PathBuf> {
    v.filter(|s| !s.is_empty()).map(PathBuf::from)
}

fn runfiles_root() -> Option<PathBuf> {
    env_dir(std::env::var_os("TEST_SRCDIR")).or_else(|| env_dir(std::env::var_os("RUNFILES_DIR")))
}

/// `runfile` (a Bazel `rlocationpath`) resolved under `runfiles_dir`
/// (`TEST_SRCDIR`, else `RUNFILES_DIR`), taken as its parent directory: where
/// the file it names sits in the runfiles tree.
pub fn resolve_runfile_dir(runfile: &Path, runfiles_dir: &Path) -> Option<PathBuf> {
    runfiles_dir.join(runfile).parent().map(Path::to_path_buf)
}

/// The release directory: `GX_ORACLE_DIR` when set and non-empty (and only it),
/// else `GX_ORACLE_RUNFILE` resolved under `TEST_SRCDIR` (or `RUNFILES_DIR`),
/// else the gitignored `.cards/oracle-grammar/` at the workspace root, if
/// present. Panics when `GX_ORACLE_REQUIRE` is set to anything but empty or `0`
/// and no release is found, and when a release is linked (see
/// [`linked_but_unreadable`]) but cannot be read.
pub fn default_dir() -> Option<PathBuf> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = env_dir(std::env::var_os(DIR_ENV));
    let runfile = env_dir(std::env::var_os(RUNFILE_ENV));
    let runfiles_dir = runfiles_root();
    locate(Env {
        dir: dir.as_deref(),
        runfile: runfile.as_deref(),
        runfiles_dir: runfiles_dir.as_deref(),
        require: required(std::env::var_os(REQUIRE_ENV).as_deref()),
        workspace: &workspace,
    })
}

/// [`default_dir`] with its inputs passed in via [`Env`]. A set `dir`
/// (`GX_ORACLE_DIR`) is the only place looked at, so a wrong one is never
/// masked; likewise a set `runfile` (`GX_ORACLE_RUNFILE`) is resolved only
/// under `runfiles_dir` (`TEST_SRCDIR` or `RUNFILES_DIR`) and is ignored
/// without one (panicking when `require` holds).
///
/// # Panics
///
/// When `env.require` holds and no release directory is found.
pub fn locate(env: Env<'_>) -> Option<PathBuf> {
    let d = if let Some(d) = env.dir {
        d.to_path_buf()
    } else if let Some(rf) = env.runfile {
        let Some(root) = env.runfiles_dir else {
            assert!(
                !env.require,
                "{REQUIRE_ENV} is set to anything but empty or 0 and {RUNFILE_ENV} ({}) has neither TEST_SRCDIR nor RUNFILES_DIR: {ABSENT}",
                rf.display()
            );
            return None;
        };
        let Some(parent) = resolve_runfile_dir(rf, root) else {
            assert!(
                !env.require,
                "{REQUIRE_ENV} is set to anything but empty or 0 and {RUNFILE_ENV} ({}) has no parent directory: {ABSENT}",
                rf.display()
            );
            return None;
        };
        parent
    } else {
        env.workspace.join(".cards/oracle-grammar")
    };
    if d.join("manifest.json").is_file() {
        return Some(d);
    }
    assert!(
        !linked_but_unreadable(&env, &d),
        "a release is linked at {} but it has no readable manifest.json (a broken link, or the wrong directory): {ABSENT}",
        d.display()
    );
    assert!(
        !env.require,
        "{REQUIRE_ENV} is set to anything but empty or 0 and no release at {}: {ABSENT}",
        d.display()
    );
    None
}

/// Whether `d` (found without a `manifest.json`) is a release the developer
/// pointed at, so its absence is an error and not an opt-out: something sits
/// at `d` (a directory, a file or a dangling link) and it came from
/// `GX_ORACLE_DIR` or the workspace link, not a runfile. A `GX_ORACLE_DIR`
/// naming nothing at all, and no link, stay a skip.
pub fn linked_but_unreadable(env: &Env<'_>, d: &Path) -> bool {
    (env.dir.is_some() || env.runfile.is_none()) && d.symlink_metadata().is_ok()
}

/// Directory for derived caches (`lowered-*.jsonl`, `lowered-*.idx`,
/// `verdicts-*.tsv`, `source-*.jsonl`) of a release opened from `release_dir`.
///
/// When the release comes from [`RUNFILE_ENV`] (a read-only Bazel runfiles
/// tree, with [`DIR_ENV`] unset) and `TEST_TMPDIR` is set, returns
/// `TEST_TMPDIR` so derived caches are written for the test binary's run;
/// otherwise returns `release_dir` so caches stay beside the release.
pub fn cache_dir(release_dir: &Path) -> PathBuf {
    cache_dir_with(
        release_dir,
        env_dir(std::env::var_os(DIR_ENV)).as_deref(),
        env_dir(std::env::var_os(RUNFILE_ENV)).as_deref(),
        runfiles_root().as_deref(),
        env_dir(std::env::var_os("TEST_TMPDIR")).as_deref(),
    )
}

/// [`cache_dir`] with its environment inputs passed in, for unit tests.
pub fn cache_dir_with(
    release_dir: &Path,
    env_dir: Option<&Path>,
    runfile: Option<&Path>,
    runfiles_dir: Option<&Path>,
    test_tmpdir: Option<&Path>,
) -> PathBuf {
    if env_dir.is_none()
        && let (Some(rf), Some(root), Some(tmp)) = (runfile, runfiles_dir, test_tmpdir)
        && resolve_runfile_dir(rf, root).as_deref() == Some(release_dir)
    {
        return tmp.to_path_buf();
    }
    release_dir.to_path_buf()
}

/// Why a data-backed test or bench is skipping.
pub const ABSENT: &str = "oracle-grammar release absent: put the pinned release (faces.jsonl.gz, \
oracle-source.jsonl.gz, manifest.json, SHA256SUMS, schema-241.json) in .cards/oracle-grammar/ at the workspace root, \
or name its directory in GX_ORACLE_DIR (Bazel: --repo_env=GX_ORACLE_DIR=<abs path> or tools/cards/fetch.sh)";

/// A checked release.
pub struct Release {
    dir: PathBuf,
    /// The parsed schema.
    pub schema: Value,
    /// The tag and the hashes its files must have: the pins, or its own sums.
    sums: Sums,
    /// The census pool, when a caller names it (`unpinned.rs`); else the rule's.
    pool_ids: Option<NamedPool>,
}

fn read(p: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(p).map_err(|e| Error::Io(p.to_path_buf(), e))
}

fn sums_line<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (h, f) = l.split_once("  ")?;
        (f.trim() == file).then_some(h.trim())
    })
}

impl Release {
    /// Opens and checks the release in `dir`.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let sums = String::from_utf8_lossy(&read(&dir.join("SHA256SUMS"))?).into_owned();
        if sums_line(&sums, "manifest.json") != Some(MANIFEST_SHA256)
            || sums_line(&sums, "faces.jsonl.gz") != Some(FACES_SHA256)
            || sums_line(&sums, "oracle-source.jsonl.gz") != Some(SOURCE_SHA256)
        {
            return Err(Error::Pin("SHA256SUMS"));
        }
        let mbytes = read(&dir.join("manifest.json"))?;
        if sha256::hex(&mbytes) != MANIFEST_SHA256 {
            return Err(Error::Hash("manifest.json"));
        }
        let m = json::parse(&mbytes).map_err(|e| Error::Json("manifest.json", e))?;
        if m.get("tag").and_then(Value::str) != Some(TAG) {
            return Err(Error::Pin("manifest tag"));
        }
        let sv = m.get("model").and_then(|x| x.get("schema_version"));
        if sv.and_then(Value::int) != Some(SCHEMA_VERSION) {
            return Err(Error::Pin("manifest schema_version"));
        }
        let fh = m
            .get("assets")
            .and_then(|a| a.get("faces.jsonl.gz"))
            .and_then(|a| a.get("sha256"))
            .and_then(Value::str);
        if fh != Some(FACES_SHA256) {
            return Err(Error::Pin("manifest faces sha256"));
        }
        let src = m
            .get("source_oracle")
            .and_then(|a| a.get("sha256"))
            .and_then(Value::str);
        if src != Some(SOURCE_SHA256) {
            return Err(Error::Pin("manifest source sha256"));
        }
        let sbytes = read(&dir.join(SCHEMA_FILE))?;
        if sha256::hex(&sbytes) != SCHEMA_SHA256 {
            return Err(Error::Hash(SCHEMA_FILE));
        }
        let schema = json::parse(&sbytes).map_err(|e| Error::Json(SCHEMA_FILE, e))?;
        if schema.get("schema_version").and_then(Value::int) != Some(SCHEMA_VERSION) {
            return Err(Error::Pin("schema schema_version"));
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            schema,
            sums: Sums::pinned(),
            pool_ids: None,
        })
    }

    /// The packed bytes of `file`, their hash checked against `sha`: read and
    /// hashed once per process and directory, then shared (the packed archives
    /// are small; the inflated text is the large thing and is never held).
    fn packed(&self, file: &'static str, sha: &str) -> Result<Arc<Vec<u8>>, Error> {
        type Memo = Vec<(PathBuf, &'static str, Arc<Vec<u8>>)>;
        static MEMO: Mutex<Memo> = Mutex::new(Vec::new());
        let find = || {
            MEMO.lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .find(|(d, f, _)| d == &self.dir && *f == file)
                .map(|(_, _, v)| Arc::clone(v))
        };
        if let Some(v) = find() {
            return Ok(v);
        }
        let gz = read(&self.dir.join(file))?;
        if sha256::hex(&gz) != sha {
            return Err(Error::Hash(file));
        }
        // A held copy of the same bytes from another directory is shared:
        // one per process.
        let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
        let held = memo
            .iter()
            .find(|(_, f, v)| *f == file && ***v == *gz)
            .map(|(_, _, v)| Arc::clone(v));
        let gz = held.unwrap_or_else(|| Arc::new(gz));
        memo.push((self.dir.clone(), file, Arc::clone(&gz)));
        Ok(gz)
    }

    /// Calls `f` on each line of `file`, parsed, in order. The packed bytes'
    /// hash is checked before the first line is handed out; the archive is
    /// inflated in pieces, so a call holds one piece, one partial line and
    /// the value in hand, never the whole text.
    fn lines(
        &self,
        file: &'static str,
        sha: &str,
        mut f: impl FnMut(Value, &[u8]) -> Result<(), Error>,
    ) -> Result<usize, Error> {
        let gz = self.packed(file, sha)?;
        let (mut n, mut carry) = (0, Vec::new());
        let mut each = |line: &[u8]| -> Result<(), Error> {
            if !line.is_empty() {
                f(json::parse(line).map_err(|e| Error::Json(file, e))?, line)?;
                n += 1;
            }
            Ok(())
        };
        inflate::gunzip_with(&gz, |piece: &[u8]| -> Result<(), Error> {
            let mut rest = piece;
            while let Some(i) = rest.iter().position(|&c| c == b'\n') {
                if carry.is_empty() {
                    each(&rest[..i])?;
                } else {
                    carry.extend_from_slice(&rest[..i]);
                    each(&carry)?;
                    carry.clear();
                }
                rest = &rest[i + 1..];
            }
            carry.extend_from_slice(rest);
            Ok(())
        })?;
        each(&carry)?;
        Ok(n)
    }

    /// One pass over `oracle-source.jsonl.gz` (hash checked): the tracked-format
    /// pool, every card's legality status codes, and each pool card's rules
    /// text. Memoised per release directory for the process so repeated callers
    /// (`pool`, `legalities`, `faces`, `rules_text`) never gunzip it twice.
    fn source_index(&self) -> Result<Arc<SourceIndex>, Error> {
        type Memo = Vec<(PathBuf, Arc<SourceIndex>)>;
        static MEMO: Mutex<Memo> = Mutex::new(Vec::new());
        static INIT: Mutex<()> = Mutex::new(());
        if let Some(v) = MEMO
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(d, _)| d == &self.dir)
            .map(|(_, v)| Arc::clone(v))
        {
            return Ok(v);
        }
        let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = MEMO
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(d, _)| d == &self.dir)
            .map(|(_, v)| Arc::clone(v))
        {
            return Ok(v);
        }
        if let Some(index) = source_cache::read(&self.dir, &self.sums.source) {
            let index = Arc::new(index);
            MEMO.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((self.dir.clone(), Arc::clone(&index)));
            return Ok(index);
        }
        let mut pool = BTreeSet::new();
        let mut legalities = BTreeMap::new();
        let mut rules_text = BTreeMap::new();
        let mut color_identities = BTreeMap::new();
        self.lines("oracle-source.jsonl.gz", &self.sums.source, |r, _| {
            let Some(id) = source_oracle_id(&r) else {
                return Ok(());
            };
            let l = r.get("legalities");
            let codes =
                LEGALITY_FORMATS.map(|f| match l.and_then(|l| l.get(f)).and_then(Value::str) {
                    Some("legal") => 1,
                    Some("restricted") => 2,
                    Some("banned") => 3,
                    _ => 0,
                });
            legalities.insert(id.to_owned(), codes);
            // Every card with a `legal`, `restricted` or `banned` status in
            // any tracked paper format (`LEGALITY_FORMATS`, per D23) enters
            // the pool — including Commander-banned cards that are legal,
            // restricted or banned in Legacy, Vintage or another tracked
            // format, while keeping digital-only and non-format cards outside.
            // Format status is the whole test: the snapshot keeps one printing
            // per card, and a card's kept printing can be a digital-only one
            // though the card is legal because of its paper printings, so the
            // printing's `games` cannot say it is not paper.
            if in_pool(codes) {
                pool.insert(id.to_owned());
                if let Some(bits) = source_color_identity(&r) {
                    color_identities.insert(id.to_owned(), bits);
                }
                let text = source_rules_text(&r);
                let e = rules_text.entry(id.to_owned()).or_insert_with(String::new);
                if !text.is_empty() && !e.contains(&text) {
                    if !e.is_empty() {
                        e.push_str("\n//\n");
                    }
                    e.push_str(&text);
                }
            }
            Ok(())
        })?;
        let index = SourceIndex {
            pool: Arc::new(pool),
            legalities: Arc::new(legalities),
            rules_text: Arc::new(rules_text),
            color_identities: Arc::new(color_identities),
        };
        source_cache::write(&self.dir, &self.sums.source, &index);
        let index = Arc::new(index);
        MEMO.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((self.dir.clone(), Arc::clone(&index)));
        Ok(index)
    }

    /// The pool: Oracle ids of the snapshot's cards that have a `legal`,
    /// `restricted` or `banned` status in any of [`LEGALITY_FORMATS`] (per D23).
    ///
    /// An owned copy (cloned per call); [`Release::pool_shared`] shares one.
    pub fn pool(&self) -> Result<BTreeSet<String>, Error> {
        Ok((*self.pool_shared()?).clone())
    }

    /// Each snapshot card's legality status codes by Oracle id (the
    /// `card_faces` fallback as [`Release::pool`]), in [`LEGALITY_FORMATS`]
    /// order (the legality word's field order, 15 "Legality word"): `legal`
    /// 1, `restricted` 2, `banned` 3, anything else (or absent) 0.
    pub fn legalities(&self) -> Result<BTreeMap<String, [u8; 7]>, Error> {
        Ok((*self.source_index()?.legalities).clone())
    }

    /// Rules text by Oracle id for every pool card (multi-face cards joined by
    /// `\n//\n`), from the same cached snapshot pass as [`Release::pool`].
    pub fn rules_text(&self) -> Result<BTreeMap<String, String>, Error> {
        Ok((*self.source_index()?.rules_text).clone())
    }

    /// WUBRG colour-identity bits by Oracle id for every pool card, from the
    /// same cached snapshot pass as [`Release::pool`].
    pub fn color_identities(&self) -> Result<BTreeMap<String, u8>, Error> {
        Ok((*self.source_index()?.color_identities).clone())
    }

    /// [`Release::pool`] as the process's one shared copy: every call returns the
    /// same allocation, nothing is cloned.
    pub fn pool_shared(&self) -> Result<Arc<BTreeSet<String>>, Error> {
        if let Some(named) = &self.pool_ids {
            return Ok(Arc::clone(&named.ids));
        }
        Ok(Arc::clone(&self.source_index()?.pool))
    }

    /// [`Release::legalities`] as the shared copy (see [`Release::pool_shared`]).
    pub fn legalities_shared(&self) -> Result<Arc<BTreeMap<String, [u8; 7]>>, Error> {
        Ok(Arc::clone(&self.source_index()?.legalities))
    }

    /// [`Release::rules_text`] as the shared copy (see [`Release::pool_shared`]).
    pub fn rules_text_shared(&self) -> Result<Arc<BTreeMap<String, String>>, Error> {
        Ok(Arc::clone(&self.source_index()?.rules_text))
    }

    /// [`Release::color_identities`] as the shared copy (see [`Release::pool_shared`]).
    pub fn color_identities_shared(&self) -> Result<Arc<BTreeMap<String, u8>>, Error> {
        Ok(Arc::clone(&self.source_index()?.color_identities))
    }

    /// The directory the release was opened from.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Decodes the faces (hash checked) and calls `f` on each in file order
    /// with its raw line, `pool` set from [`Release::pool`].
    pub fn faces(&self, mut f: impl FnMut(&FaceRec, &[u8])) -> Result<usize, Error> {
        let pool = self.pool_shared()?;
        self.lines("faces.jsonl.gz", &self.sums.faces, |v, line| {
            if v.get("schema_version").and_then(Value::int) != Some(SCHEMA_VERSION) {
                return Err(Error::Pin("face schema_version"));
            }
            let mut r = FaceRec::of(v);
            r.pool = pool.contains(&r.oracle_id);
            f(&r, line);
            Ok(())
        })
    }
}

/// Whether a card's [`LEGALITY_FORMATS`] status codes place it in the census
/// pool: at least one tracked format has `legal` (1), `restricted` (2) or
/// `banned` (3) (per D23).
pub fn in_pool(codes: [u8; 7]) -> bool {
    codes.iter().any(|&c| c != 0)
}

struct SourceIndex {
    pool: Arc<BTreeSet<String>>,
    legalities: Arc<BTreeMap<String, [u8; 7]>>,
    rules_text: Arc<BTreeMap<String, String>>,
    color_identities: Arc<BTreeMap<String, u8>>,
}

fn source_color_identity(r: &Value) -> Option<u8> {
    let ids = r.get("color_identity")?.arr()?;
    Some(
        ids.iter()
            .filter_map(Value::str)
            .fold(0, |b, c| b | "WUBRG".find(c).map_or(0, |i| 1u8 << i)),
    )
}

fn source_oracle_id(r: &Value) -> Option<&str> {
    r.get("oracle_id").and_then(Value::str).or_else(|| {
        r.get("card_faces")
            .and_then(Value::arr)
            .and_then(|f| f.first())
            .and_then(|f| f.get("oracle_id"))
            .and_then(Value::str)
    })
}

fn source_rules_text(r: &Value) -> String {
    if let Some(t) = r.get("oracle_text").and_then(Value::str) {
        return t.to_owned();
    }
    let mut out = String::new();
    for face in r.get("card_faces").and_then(Value::arr).unwrap_or(&[]) {
        let Some(t) = face.get("oracle_text").and_then(Value::str) else {
            continue;
        };
        if t.is_empty() || out.contains(t) {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n//\n");
        }
        out.push_str(t);
    }
    out
}

/// One face record of the release.
#[derive(Clone)]
pub struct FaceRec {
    /// The card's Oracle id (`identity.provider_id`).
    pub oracle_id: String,
    /// The face's index on its card.
    pub face_index: i64,
    /// The card's layout (`normal`, `transform`, ...).
    pub layout: String,
    /// In the pool ([`Release::pool`]).
    pub pool: bool,
    /// The parse status (`unique`, ...).
    pub status: String,
    /// Readings the parser kept.
    pub readings: usize,
    /// The selected (or first) reading's card IR (`readings[k].card`), else `Null`.
    pub card: Value,
    /// Its printed power and toughness kind (`Known`, `Absent`, ...).
    pub printed_pt: String,
    /// The face's name, for gitignored deck lists only.
    pub name: String,
    /// A meld card's partner and the card the pair makes, by name
    /// (`context.meld {partner, result}`, CR 701.42b, 712.1); `None` for a card that
    /// names no partner, the melded card included.
    pub meld: Option<(String, String)>,
}

impl FaceRec {
    /// A face from one parsed line (`pool` false), applying [`crate::readings::committed`].
    pub fn of(v: Value) -> Self {
        Self::of_with(crate::readings::committed(), v)
    }

    /// A face from one parsed line (`pool` false), applying `selection`.
    pub fn of_with(selection: &crate::readings::Selection, mut v: Value) -> Self {
        let s = |v: &Value, path: &[&str]| -> String {
            let mut x = v;
            for k in path {
                match x.get(k) {
                    Some(y) => x = y,
                    None => return String::new(),
                }
            }
            x.str().unwrap_or_default().to_owned()
        };
        let oracle_id = s(&v, &["identity", "provider_id"]);
        let face_index = v
            .get("identity")
            .and_then(|i| i.get("face_index"))
            .and_then(Value::int)
            .unwrap_or(0);
        let raw_readings = v.get("readings").and_then(Value::arr).map_or(0, <[_]>::len);
        let raw_status = s(&v, &["status"]);
        // A selection settles only a face the release marks ambiguous; any
        // other status (a failure such as `partial`) keeps its own verdict.
        let selected = (raw_status == "ambiguous" && raw_readings > 1)
            .then(|| selection.reading(&oracle_id, face_index))
            .flatten()
            .filter(|&k| k < raw_readings);
        let idx = selected.unwrap_or(0);
        // The release keeps a `unique` face's readings apart when only their
        // notes differ (which mana cost slot a hybrid reminder names): one
        // card IR is one reading.
        let one_card = raw_status == "unique" && raw_readings > 1 && same_cards(&v);
        let card = match &mut v {
            Value::Obj(m) => m
                .iter_mut()
                .find(|(k, _)| k == "readings")
                .and_then(|(_, r)| match r {
                    Value::Arr(a) => a.get_mut(idx),
                    _ => None,
                })
                .and_then(|r| match r {
                    Value::Obj(m) => m.iter_mut().find(|(k, _)| k == "card"),
                    _ => None,
                })
                .map_or(Value::Null, |(_, c)| core::mem::replace(c, Value::Null)),
            _ => Value::Null,
        };
        let (readings, status) = if selected.is_some() || one_card {
            (1, "unique".to_owned())
        } else {
            (raw_readings, raw_status)
        };
        let status = if status == "unique" && lost_turn_limit(&v, face_index, &card) {
            LOST_TURN_LIMIT.to_owned()
        } else {
            status
        };
        Self {
            oracle_id,
            face_index,
            layout: s(&v, &["identity", "layout"]),
            pool: false,
            status,
            readings,
            card,
            printed_pt: s(&v, &["context", "printed_power_toughness", "kind"]),
            name: s(&v, &["name"]),
            meld: meld_names(&v),
        }
    }
}

/// The status of a face whose own words limit a once-each-turn permission to
/// its controller's turns while the parse has no such limit (CR 601.3), so it
/// is refused as `Status::lost-turn-limit`. The parser's gap is
/// vishvananda/oracle-grammar#76: drop this with the release that closes it.
pub const LOST_TURN_LIMIT: &str = "lost-turn-limit";

/// Whether the face of line `v`, parsed as `card`, is [`LOST_TURN_LIMIT`].
fn lost_turn_limit(v: &Value, face_index: i64, card: &Value) -> bool {
    let limited = face_rules_text(v, face_index).is_some_and(|t| {
        t.to_ascii_lowercase()
            .contains("once during each of your turns")
    });
    limited
        && card
            .get("abilities")
            .and_then(Value::arr)
            .is_some_and(|abs| {
                abs.iter()
                    .any(|a| any_turn_permission(a) && !names_active_player(a))
            })
}

/// The source's words for face `face_index` of line `v`.
fn face_rules_text(v: &Value, face_index: i64) -> Option<&str> {
    let source = v.get("source")?;
    let face = usize::try_from(face_index)
        .ok()
        .and_then(|i| source.get("card_faces")?.arr()?.get(i));
    face.and_then(|f| f.get("oracle_text"))
        .or_else(|| source.get("oracle_text"))?
        .str()
}

/// Whether a node under `v` is a once-each-turn `PlayPermission` whose
/// `during` is null.
fn any_turn_permission(v: &Value) -> bool {
    let here = v
        .get("PlayPermission")
        .and_then(|p| p.get("terms"))
        .is_some_and(|t| {
            t.get("limit").and_then(|l| l.get("EachTurn")).is_some()
                && matches!(t.get("during"), None | Some(Value::Null))
        });
    here || match v {
        Value::Arr(xs) => xs.iter().any(any_turn_permission),
        Value::Obj(kv) => kv.iter().any(|(_, x)| any_turn_permission(x)),
        _ => false,
    }
}

/// Whether a node under `v` asks whose turn it is (`PlayerIsActive`).
fn names_active_player(v: &Value) -> bool {
    match v {
        Value::Str(s) => s == "PlayerIsActive",
        Value::Arr(xs) => xs.iter().any(names_active_player),
        Value::Obj(kv) => kv.iter().any(|(_, x)| names_active_player(x)),
        _ => false,
    }
}

/// The partner and result names of a face line's `context.meld`.
fn meld_names(v: &Value) -> Option<(String, String)> {
    let m = v.get("context")?.get("meld")?;
    let name = |k: &str| m.get(k)?.str().filter(|n| !n.is_empty()).map(str::to_owned);
    Some((name("partner")?, name("result")?))
}

/// Whether every reading of the parsed line `v` holds the same `card`.
fn same_cards(v: &Value) -> bool {
    let rs = v.get("readings").and_then(Value::arr).unwrap_or(&[]);
    let card = |r: &Value| r.get("card").cloned();
    rs.first()
        .is_some_and(|f| rs.iter().all(|r| card(r) == card(f)))
}

#[cfg(test)]
mod tests {
    use super::{FaceRec, LOST_TURN_LIMIT, in_pool};
    use crate::json::parse;

    /// One face line: `words` over a once-each-turn permission, `during` and
    /// `condition` as given.
    fn status(words: &str, during: &str, condition: &str) -> String {
        let line = format!(
            r#"{{"status":"unique","source":{{"oracle_text":"{words}"}},"readings":[{{"card":{{"abilities":[{{"condition":{condition},"changes":[{{"PlayPermission":{{"terms":{{"limit":{{"EachTurn":1}},"during":{during}}}}}}}]}}]}}}}]}}"#
        );
        FaceRec::of(parse(line.as_bytes()).expect("a line")).status
    }

    #[test]
    fn a_lost_turn_limit_is_its_own_status() {
        let yours = "Once during each of your turns, x.";
        let you = r#"{"kind":"One"}"#;
        assert_eq!(status(yours, "null", "null"), LOST_TURN_LIMIT);
        assert_eq!(status(yours, you, "null"), "unique");
        let active = r#"{"kind":"PlayerIsActive"}"#;
        assert_eq!(status(yours, "null", active), "unique");
        assert_eq!(status("Once each turn, x.", "null", "null"), "unique");
    }

    #[test]
    fn in_pool_accepts_any_tracked_format_status() {
        assert!(!in_pool([0; 7]));
        for slot in 0..7 {
            for code in [1, 2, 3] {
                let mut codes = [0u8; 7];
                codes[slot] = code;
                assert!(in_pool(codes), "slot={slot} code={code}");
            }
        }
        // Commander-banned, Vintage-restricted enters the pool.
        assert!(in_pool([3, 3, 2, 0, 0, 0, 0]));
    }
}
