//! The card names `xengine` resolves deck lines with, kept in a small sealed
//! file beside the release (`names-<key>.tsv`), so a process does not unpack
//! and parse the whole release for them (about 2 CPU seconds, around a game
//! of milliseconds).
//!
//! The file holds every face the release has as `(Oracle id, face index,
//! in pool, name)`: [`Names::of`] builds the same names from it as
//! [`Names::load`] does from the release. It is sealed like the other
//! caches there (`gx_front::lower::cache`), keyed by the release's pinned
//! hashes and [`VERSION`], and evicted with them (`lower::evict`). A damaged,
//! old or foreign file is never read: the release is, and the file is written
//! again; a read-only release writes nothing and still works.

use std::path::{Path, PathBuf};

use gx_bench::real::Missing;
use gx_bench::real_cmdr::names::Names;
use gx_front::lower::cache::{seal, unseal, write_atomic};
use gx_front::{ogram, sha256};

/// The file's layout: change it with the format.
const VERSION: u32 = 1;

type Face = (String, i64, String, bool);

/// The 16-hex-character key: the release's pinned hashes and [`VERSION`].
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
    let mut out = String::new();
    for (id, k, name, pool) in faces {
        if id.contains(['\t', '\n']) || name.contains(['\t', '\n']) {
            return None;
        }
        out += &format!("{id}\t{k}\t{}\t{name}\n", u8::from(*pool));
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

/// The release's names: from the sealed file when it is whole and current,
/// else from the release (and the file is written for the next process).
pub fn load() -> Result<Names, Missing> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn faces() -> Vec<Face> {
        vec![
            ("id-1".into(), 0, "Front".into(), true),
            ("id-1".into(), 1, "Back".into(), true),
            ("id-2".into(), 0, "Other".into(), false),
        ]
    }

    #[test]
    fn faces_round_trip_through_the_sealed_file() {
        let sealed = seal(&format_faces(&faces()).expect("format"));
        assert_eq!(parse_faces(&sealed), Some(faces()));
        let n = Names::of(parse_faces(&sealed).expect("parse"));
        assert_eq!(n.resolve("Front // Back"), Ok("id-1"));
        assert_eq!(n.resolve("other"), Ok("id-2"));
    }

    #[test]
    fn an_unsealed_cut_or_flipped_file_is_never_read() {
        let raw = format_faces(&faces()).expect("format");
        assert_eq!(parse_faces(&raw), None, "no seal");
        let sealed = seal(&raw);
        assert_eq!(parse_faces(&sealed[..sealed.len() - 5]), None, "cut");
        let mut flipped = sealed.clone();
        let last = flipped.len() - 3;
        flipped[last] ^= 1;
        assert_eq!(parse_faces(&flipped), None, "flipped");
        // Sealed but not this format (a pool flag of 2, a short line).
        assert_eq!(parse_faces(&seal(b"id\t0\t2\tn\n")), None);
        assert_eq!(parse_faces(&seal(b"id\t0\n")), None);
        assert_eq!(parse_faces(&seal(b"")), None);
    }

    #[test]
    fn a_tab_in_a_name_is_not_written() {
        let mut f = faces();
        f[0].2 = "A\tB".into();
        assert_eq!(format_faces(&f), None);
    }

    #[test]
    fn the_key_follows_the_release_pins_and_names_the_file() {
        let k = key();
        assert_eq!(k.len(), 16);
        let p = path_in(Path::new("/nonexistent-release"));
        assert!(p.to_string_lossy().ends_with(&format!("names-{k}.tsv")));
    }
}
