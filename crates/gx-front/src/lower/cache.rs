//! `gx-front::lower::cache`: paths, integrity sealing, atomic writes and
//! codecs for the lowered-faces and verdicts caches (D-lowering cache key),
//! hashed from everything `lowered()` reads.
//!
//! Design: module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{
    LOWERED, LOWERED_PREFIX, Lowered, Refusal, SOURCE, Verdicts, census_out, effects,
    faces::judge_card, families, mech, statics, tokens,
};
use crate::census::Schema;
use crate::ogram::{FaceRec, Release};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const HEADER_MAGIC: &str = "gx-cache";
const HEADER_VERSION: &str = "2";
/// What every sealed cache file's header line starts with.
pub(super) const HEADER_PREFIX: &str = "gx-cache 2 ";
const MAX_TMP_ATTEMPTS: usize = 16;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Every lowering source file hashed into [`key`]: `readings.toml` and every
/// `src/**/*.rs` file except `src/lib.rs` (the module list), `src/sha256.rs`
/// (the key's own hash: a change there changes every key already) and
/// `src/lower/key_tests.rs`. Paths are relative to this file, so a file
/// directly under `src/` is `../<name>.rs`.
pub const LOWER_SOURCES: &[(&str, &str)] = &[
    ("../census.rs", include_str!("../census.rs")),
    ("../inflate.rs", include_str!("../inflate.rs")),
    ("../json.rs", include_str!("../json.rs")),
    ("../lower.rs", SOURCE),
    ("../ogram.rs", include_str!("../ogram.rs")),
    (
        "../ogram/source_cache.rs",
        include_str!("../ogram/source_cache.rs"),
    ),
    ("../readings.rs", include_str!("../readings.rs")),
    ("../toggle.rs", include_str!("../toggle.rs")),
    ("../../readings.toml", include_str!("../../readings.toml")),
    ("ability.rs", include_str!("ability.rs")),
    ("ability/event.rs", include_str!("ability/event.rs")),
    ("ability/parts.rs", include_str!("ability/parts.rs")),
    ("ability/tapcost.rs", include_str!("ability/tapcost.rs")),
    ("ability/unions.rs", include_str!("ability/unions.rs")),
    ("ability/ward.rs", include_str!("ability/ward.rs")),
    ("anyof.rs", include_str!("anyof.rs")),
    ("arith.rs", include_str!("arith.rs")),
    ("atkdef.rs", include_str!("atkdef.rs")),
    ("cache.rs", include_str!("cache.rs")),
    ("casting.rs", include_str!("casting.rs")),
    ("cda.rs", include_str!("cda.rs")),
    ("census.rs", include_str!("census.rs")),
    ("census_out.rs", include_str!("census_out.rs")),
    ("case.rs", include_str!("case.rs")),
    ("class.rs", include_str!("class.rs")),
    ("cmdr.rs", include_str!("cmdr.rs")),
    ("transform.rs", include_str!("transform.rs")),
    ("costred.rs", include_str!("costred.rs")),
    ("counter.rs", include_str!("counter.rs")),
    ("cycling.rs", include_str!("cycling.rs")),
    ("dedup.rs", include_str!("dedup.rs")),
    ("discard.rs", include_str!("discard.rs")),
    ("dmgtrig.rs", include_str!("dmgtrig.rs")),
    ("effects.rs", include_str!("effects.rs")),
    ("evict.rs", include_str!("evict.rs")),
    ("faces.rs", include_str!("faces.rs")),
    ("enter.rs", include_str!("enter.rs")),
    ("evsubj.rs", include_str!("evsubj.rs")),
    ("families.rs", include_str!("families.rs")),
    ("filter.rs", include_str!("filter.rs")),
    ("flow.rs", include_str!("flow.rs")),
    ("gift.rs", include_str!("gift.rs")),
    ("backup.rs", include_str!("backup.rs")),
    ("grant.rs", include_str!("grant.rs")),
    ("kicker_branch.rs", include_str!("kicker_branch.rs")),
    ("index.rs", include_str!("index.rs")),
    ("index/scan.rs", include_str!("index/scan.rs")),
    ("lanes.rs", include_str!("lanes.rs")),
    ("lanes/m1_l17.rs", include_str!("lanes/m1_l17.rs")),
    ("lanes/m1_l19.rs", include_str!("lanes/m1_l19.rs")),
    ("lanes/m1_l21.rs", include_str!("lanes/m1_l21.rs")),
    ("lanes/m1_l22.rs", include_str!("lanes/m1_l22.rs")),
    ("lanes/m1_l25.rs", include_str!("lanes/m1_l25.rs")),
    ("lanes/m1_r7.rs", include_str!("lanes/m1_r7.rs")),
    ("lanes/m1_s1.rs", include_str!("lanes/m1_s1.rs")),
    ("lanes/m1_s4.rs", include_str!("lanes/m1_s4.rs")),
    ("lanes/m1_s5.rs", include_str!("lanes/m1_s5.rs")),
    ("lanes/m1_s7.rs", include_str!("lanes/m1_s7.rs")),
    ("lanes/m1_s10.rs", include_str!("lanes/m1_s10.rs")),
    ("lanes/m1_s11.rs", include_str!("lanes/m1_s11.rs")),
    ("lanes/m1_t2.rs", include_str!("lanes/m1_t2.rs")),
    ("lanes/m1_t3.rs", include_str!("lanes/m1_t3.rs")),
    ("lanes/m1_t4.rs", include_str!("lanes/m1_t4.rs")),
    ("lanes/m1_t5.rs", include_str!("lanes/m1_t5.rs")),
    ("lanes/m1_t7.rs", include_str!("lanes/m1_t7.rs")),
    ("lanes/m1_t8.rs", include_str!("lanes/m1_t8.rs")),
    ("lanes/m1_t10.rs", include_str!("lanes/m1_t10.rs")),
    ("lanes/m1_t12.rs", include_str!("lanes/m1_t12.rs")),
    ("lanes/m1_t13.rs", include_str!("lanes/m1_t13.rs")),
    ("lanes/m1_t14b.rs", include_str!("lanes/m1_t14b.rs")),
    ("lanes/m1_t15.rs", include_str!("lanes/m1_t15.rs")),
    ("lanes/m1_t16.rs", include_str!("lanes/m1_t16.rs")),
    ("lanes/m1_counters.rs", include_str!("lanes/m1_counters.rs")),
    ("lanes/m1_state.rs", include_str!("lanes/m1_state.rs")),
    ("lanes/m1_thisway.rs", include_str!("lanes/m1_thisway.rs")),
    ("lanes/m1_z4.rs", include_str!("lanes/m1_z4.rs")),
    ("lanes/m1_z6.rs", include_str!("lanes/m1_z6.rs")),
    ("lanes/m1_z8.rs", include_str!("lanes/m1_z8.rs")),
    ("lanes/m1_z9.rs", include_str!("lanes/m1_z9.rs")),
    ("lanes/m1_z10.rs", include_str!("lanes/m1_z10.rs")),
    ("lanes/m1_z12.rs", include_str!("lanes/m1_z12.rs")),
    ("lanes/m1_z13.rs", include_str!("lanes/m1_z13.rs")),
    ("lanes/m1_z14.rs", include_str!("lanes/m1_z14.rs")),
    ("lanes/core_link.rs", include_str!("lanes/core_link.rs")),
    ("lanes/core_word.rs", include_str!("lanes/core_word.rs")),
    ("lanes/core_copy.rs", include_str!("lanes/core_copy.rs")),
    ("lanes/core_trig.rs", include_str!("lanes/core_trig.rs")),
    ("lanes/core_value.rs", include_str!("lanes/core_value.rs")),
    ("lanes/m1p_impulse.rs", include_str!("lanes/m1p_impulse.rs")),
    ("lanes/m1p_look.rs", include_str!("lanes/m1p_look.rs")),
    ("lanes/m1p_reveal.rs", include_str!("lanes/m1p_reveal.rs")),
    ("lanes/m1p_permit.rs", include_str!("lanes/m1p_permit.rs")),
    ("lanes/m1p_raid.rs", include_str!("lanes/m1p_raid.rs")),
    ("lanes/sb_trig.rs", include_str!("lanes/sb_trig.rs")),
    ("lanes/m1p_history.rs", include_str!("lanes/m1p_history.rs")),
    ("lanes/m1p_copytok.rs", include_str!("lanes/m1p_copytok.rs")),
    ("lanes/m1p_created.rs", include_str!("lanes/m1p_created.rs")),
    ("lanes/m1p_dmgrepl.rs", include_str!("lanes/m1p_dmgrepl.rs")),
    (
        "lanes/m1p_zonerepl.rs",
        include_str!("lanes/m1p_zonerepl.rs"),
    ),
    ("lanes/m1p_loyalty.rs", include_str!("lanes/m1p_loyalty.rs")),
    ("lanes/m1p_combat.rs", include_str!("lanes/m1p_combat.rs")),
    (
        "lanes/m1p_counters.rs",
        include_str!("lanes/m1p_counters.rs"),
    ),
    ("lanes/m1p_kw.rs", include_str!("lanes/m1p_kw.rs")),
    ("lanes/m1p_fight.rs", include_str!("lanes/m1p_fight.rs")),
    ("lanes/m1p_addcost.rs", include_str!("lanes/m1p_addcost.rs")),
    ("lanes/m1p_costred.rs", include_str!("lanes/m1p_costred.rs")),
    ("lanes/m1p_mana.rs", include_str!("lanes/m1p_mana.rs")),
    ("lanes/m1p_subject.rs", include_str!("lanes/m1p_subject.rs")),
    ("lanes/m1p_targets.rs", include_str!("lanes/m1p_targets.rs")),
    ("lanes/m1p_delayed.rs", include_str!("lanes/m1p_delayed.rs")),
    ("lanes/m1p_small.rs", include_str!("lanes/m1p_small.rs")),
    ("lanes/m1p_count.rs", include_str!("lanes/m1p_count.rs")),
    ("lanes/m1p_choose.rs", include_str!("lanes/m1p_choose.rs")),
    ("lanes/m1p_yard.rs", include_str!("lanes/m1p_yard.rs")),
    ("lanes/m1p_behold.rs", include_str!("lanes/m1p_behold.rs")),
    ("library.rs", include_str!("library.rs")),
    ("library/look.rs", include_str!("library/look.rs")),
    ("mana.rs", include_str!("mana.rs")),
    ("mech.rs", include_str!("mech.rs")),
    ("mech/kw3/bushido.rs", include_str!("mech/kw3/bushido.rs")),
    ("mech/kw2.rs", include_str!("mech/kw2.rs")),
    ("mech/kw3.rs", include_str!("mech/kw3.rs")),
    ("mech/kw3/kw4.rs", include_str!("mech/kw3/kw4.rs")),
    ("modal.rs", include_str!("modal.rs")),
    ("pay.rs", include_str!("pay.rs")),
    ("play.rs", include_str!("play.rs")),
    ("player_rule.rs", include_str!("player_rule.rs")),
    ("players.rs", include_str!("players.rs")),
    ("proto.rs", include_str!("proto.rs")),
    ("replace.rs", include_str!("replace.rs")),
    ("rule.rs", include_str!("rule.rs")),
    ("sacrifice.rs", include_str!("sacrifice.rs")),
    ("saga.rs", include_str!("saga.rs")),
    ("split.rs", include_str!("split.rs")),
    ("statics.rs", include_str!("statics.rs")),
    ("tokens.rs", include_str!("tokens.rs")),
    ("yard_cast.rs", include_str!("yard_cast.rs")),
];

/// Every input hashed into [`cache_key`].
struct KeyInputs<'a> {
    faces_sha256: &'a str,
    source_sha256: &'a str,
    schema_sha256: &'a str,
    header_version: &'a str,
    ir_version: u32,
    sources: &'a [(&'a str, &'a str)],
    kinds: &'a str,
}

fn live_inputs(kinds: &str) -> KeyInputs<'_> {
    KeyInputs {
        faces_sha256: crate::ogram::FACES_SHA256,
        source_sha256: crate::ogram::SOURCE_SHA256,
        schema_sha256: crate::ogram::SCHEMA_SHA256,
        header_version: HEADER_VERSION,
        ir_version: gx_ir::IR_VERSION,
        sources: LOWER_SOURCES,
        kinds,
    }
}

/// Deterministic SHA-256 digest of `(name, text)` pairs sorted by `name`.
fn sources_digest(sources: &[(&str, &str)]) -> String {
    let mut ordered: Vec<(&str, &str)> = sources.to_vec();
    ordered.sort_by_key(|(name, _)| *name);
    let mut joined = String::new();
    for (name, text) in ordered {
        joined.push_str(name);
        joined.push('=');
        joined.push_str(&crate::sha256::hex(text.as_bytes()));
        joined.push('\n');
    }
    crate::sha256::hex(joined.as_bytes())
}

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

/// The 16-hex-character key of the current lowering cache (release hashes,
/// header version, `gx-ir` version, every lowering source file, kind lists and
/// family keys), for sibling derived caches.
pub fn key() -> String {
    let kinds = kinds_key();
    cache_key(&live_inputs(&kinds))[..16].to_owned()
}

/// The run-time variable carrying Bazel's `rlocationpath` of the shared
/// census's `key.txt` (`//crates/gx-front:census_table/key.txt`), resolved under
/// `TEST_SRCDIR` (else `RUNFILES_DIR`).
pub const CENSUS_ENV: &str = "GX_CENSUS_RUNFILE";

/// The directory of the shared census written by `//crates/gx-front:census_table`
/// (`super::census_out`), when [`CENSUS_ENV`] names one made at this
/// lowering's [`key`]: its files are read in place, never written (their
/// directory is read-only runfiles).
pub fn census_dir() -> Option<PathBuf> {
    census_dir_for(&key())
}

/// [`census_dir`] for an already-computed [`key`].
fn census_dir_for(want: &str) -> Option<PathBuf> {
    census_dir_with(
        crate::ogram::env_dir(std::env::var_os(CENSUS_ENV)).as_deref(),
        crate::ogram::env_dir(std::env::var_os("TEST_SRCDIR"))
            .or_else(|| crate::ogram::env_dir(std::env::var_os("RUNFILES_DIR")))
            .as_deref(),
        want,
        crate::ogram::required(std::env::var_os(crate::ogram::REQUIRE_ENV).as_deref()),
    )
}

/// [`census_dir`] with its environment inputs passed in, for unit tests:
/// `runfile` is the `key.txt` rlocationpath, `runfiles_dir` the runfiles root.
///
/// A `key.txt` that does not hold `want` is a stale census: the caches stay
/// beside the release (today's behaviour), or, with `require`, this panics
/// naming both keys, since a stale shared census under the gate is an error,
/// not a silent re-derive.
///
/// # Panics
///
/// When `require` holds and `key.txt` is absent or holds another key.
pub fn census_dir_with(
    runfile: Option<&Path>,
    runfiles_dir: Option<&Path>,
    want: &str,
    require: bool,
) -> Option<PathBuf> {
    let dir = crate::ogram::resolve_runfile_dir(runfile?, runfiles_dir?)?;
    let have = std::fs::read_to_string(dir.join(census_out::KEY_FILE)).ok();
    let have = have.as_deref().map(str::trim);
    if have == Some(want) {
        return Some(dir);
    }
    assert!(
        !require,
        "{} is set to anything but empty or 0 and the shared census at {} holds key {}, not {want}: \
         a stale census is an error, not a silent re-derive",
        crate::ogram::REQUIRE_ENV,
        dir.display(),
        have.unwrap_or("absent")
    );
    None
}

/// The lowerable-faces cache a pass reads: the shared census's `lowered.jsonl`
/// when [`census_dir`] is some, else [`beside_lowered_path`].
pub(super) fn cache_path(dir: &Path) -> PathBuf {
    let key = key();
    match census_dir_for(&key) {
        Some(census) => census.join(census_out::LOWERED_FILE),
        None => beside_lowered(dir, &key),
    }
}

/// The per-card verdicts cache matching [`cache_path`].
pub(super) fn verdicts_cache_path(dir: &Path) -> PathBuf {
    let key = key();
    match census_dir_for(&key) {
        Some(census) => census.join(census_out::VERDICTS_FILE),
        None => beside_verdicts(dir, &key),
    }
}

/// Where a pass writes when the shared census is not its source:
/// `lowered-<key>.jsonl` in [`crate::ogram::cache_dir`] (`TEST_TMPDIR` for a
/// read-only runfiles release). The name carries a hash of the pinned release
/// hashes, [`HEADER_VERSION`], [`gx_ir::IR_VERSION`], every lowering source file
/// ([`LOWER_SOURCES`]), [`LOWERED`], every list `lowered()` reads and every
/// family's name, version and kinds ([`families::key`]), so a changed lowering
/// or IR never reads a stale cache.
pub(super) fn beside_lowered_path(dir: &Path) -> PathBuf {
    beside_lowered(dir, &key())
}

/// The verdicts file matching [`beside_lowered_path`].
pub(super) fn beside_verdicts_path(dir: &Path) -> PathBuf {
    beside_verdicts(dir, &key())
}

fn beside_lowered(dir: &Path, key: &str) -> PathBuf {
    crate::ogram::cache_dir(dir).join(format!("lowered-{key}.jsonl"))
}

fn beside_verdicts(dir: &Path, key: &str) -> PathBuf {
    crate::ogram::cache_dir(dir).join(format!("verdicts-{key}.tsv"))
}

/// The cache key for the given release hashes, header version, IR version,
/// lowering sources and joined kind lists.
fn cache_key(inputs: &KeyInputs<'_>) -> String {
    crate::sha256::hex(
        format!(
            "{}|{}|{}|{}|ir={}|{}|{LOWERED:?}|{LOWERED_PREFIX:?}|{}|{}",
            inputs.faces_sha256,
            inputs.source_sha256,
            inputs.schema_sha256,
            inputs.header_version,
            inputs.ir_version,
            sources_digest(inputs.sources),
            inputs.kinds,
            families::key(),
        )
        .as_bytes(),
    )
}

/// Prepends a `gx-cache 2 <lines> <sha256-hex>\n` header to `body`, where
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
/// `\n` count does not match, or the SHA-256 digest fails.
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
    let actual_lines = body.iter().filter(|&&b| b == b'\n').count();
    if actual_lines != expected_lines || hash.len() != 64 || crate::sha256::hex(body) != hash {
        return None;
    }
    Some(body)
}

/// Writes `bytes` to `path` via an exclusively created sibling temporary file
/// `<file name>.tmp-<pid>-<n>` and an atomic rename, so concurrent writers
/// never truncate an inode another writer already renamed into place. On any
/// error (including a read-only or missing directory) removes any temporary
/// file it created and returns silently. After a successful write it evicts
/// all but the newest keys of the same cache kind ([`super::evict`]).
///
/// Silent by design: the shared census lives in read-only runfiles (`census_out`),
/// where a reader that had to re-derive still writes nowhere and reads on.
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
                } else {
                    super::evict::evict_old_keys(path);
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

pub fn parse_verdicts(bytes: &[u8]) -> Option<Verdicts> {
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
    // A card's face lines are consecutive, in face order (CR 712.1).
    let mut card: Vec<FaceRec> = Vec::new();
    for line in body.split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
        let Ok(v) = crate::json::parse(line) else {
            return Ok(None);
        };
        let f = FaceRec::of(v);
        if card.first().is_some_and(|p| p.oracle_id != f.oracle_id) {
            out.extend(judge_card(&schema, &card.iter().collect::<Vec<_>>()).ok());
            card.clear();
        }
        card.push(f);
    }
    if !card.is_empty() {
        out.extend(judge_card(&schema, &card.iter().collect::<Vec<_>>()).ok());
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
        let base = cache_key(&live_inputs(&k));
        assert_eq!(base, cache_key(&live_inputs(&k)));

        // Reversing LOWER_SOURCES leaves the digest unchanged.
        let mut reversed = LOWER_SOURCES.to_vec();
        reversed.reverse();
        assert_eq!(sources_digest(LOWER_SOURCES), sources_digest(&reversed));

        // Editing lower.rs, readings.toml or any submodule (e.g. mana.rs) changes the key.
        for target in [
            "../lower.rs",
            "../../readings.toml",
            "mana.rs",
            "ability/parts.rs",
        ] {
            let mut mutated = LOWER_SOURCES.to_vec();
            let entry = mutated
                .iter_mut()
                .find(|(name, _)| *name == target)
                .expect("target in LOWER_SOURCES");
            let edited = format!("{}\n// edit", entry.1);
            entry.1 = &edited;
            let mut inputs = live_inputs(&k);
            inputs.sources = &mutated;
            assert_ne!(base, cache_key(&inputs), "editing {target} must change key");
        }
    }

    #[test]
    fn release_hashes_and_header_version_are_in_the_cache_key() {
        let k = kinds_key();
        let base = cache_key(&live_inputs(&k));

        let mut faces = live_inputs(&k);
        faces.faces_sha256 = "0000";
        assert_ne!(base, cache_key(&faces));

        let mut source = live_inputs(&k);
        source.source_sha256 = "0000";
        assert_ne!(base, cache_key(&source));

        let mut schema = live_inputs(&k);
        schema.schema_sha256 = "0000";
        assert_ne!(base, cache_key(&schema));

        let mut header = live_inputs(&k);
        header.header_version = "3";
        assert_ne!(base, cache_key(&header));
    }

    #[test]
    fn ir_version_is_in_the_cache_key() {
        let k = kinds_key();
        let base = cache_key(&live_inputs(&k));

        let mut bumped = live_inputs(&k);
        bumped.ir_version = bumped.ir_version.wrapping_add(1);
        assert_ne!(base, cache_key(&bumped));
    }

    #[test]
    fn each_kind_list_is_in_the_cache_key() {
        let base = ["a"; 5].as_slice();
        let wide = ["b"; 5].as_slice();
        let m: &[&str] = &["m"];
        let ms: &[&str] = &["x"];
        let same_list = lists(base, base, base, m, ms);
        let same = cache_key(&live_inputs(&same_list));
        assert_eq!(same, cache_key(&live_inputs(&same_list)));
        assert_ne!(
            same,
            cache_key(&live_inputs(&lists(wide, base, base, m, ms)))
        );
        assert_ne!(
            same,
            cache_key(&live_inputs(&lists(base, wide, base, m, ms)))
        );
        assert_ne!(
            same,
            cache_key(&live_inputs(&lists(base, base, wide, m, ms)))
        );
        assert_ne!(
            same,
            cache_key(&live_inputs(&lists(base, base, base, &["m", "n"], ms)))
        );
        assert_ne!(
            same,
            cache_key(&live_inputs(&lists(base, base, base, m, &["x", "y"])))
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
