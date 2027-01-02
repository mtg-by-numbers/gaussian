//! `gx-front::lower::index`: a byte-range index over the sealed lowered-faces
//! cache (`lowered-<key>.jsonl`) so callers can lower only the cards a game
//! uses instead of parsing and lowering the whole release, plus
//! [`cached_shared`] for callers that do need every card without cloning the
//! process memo.
//!
//! A sealed sidecar `lowered-<key>.idx` is written beside `lowered-<key>.jsonl`
//! so opening the index avoids reading and SHA-256 hashing the ~60 MB cache on
//! every process start. When the sidecar is absent (for example beside an
//! existing `.jsonl`), [`Index::open`] falls back to a one-pass structural JSON
//! field scan over the sealed `.jsonl` and writes the sidecar atomically.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{
    Lowered, cache,
    census::{self, MEMO_INIT, MEMO_LOWERED, memo_get, memo_put},
    faces::judge_card,
};
mod fold;
mod scan;
use crate::census::Schema;
use crate::json::Value;
use crate::ogram::{Error, FaceRec, Release};
use fold::fold_ascii;
use scan::scan_line;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Maximum header line length in a sealed cache file (`gx-cache 2 <n> <sha>`).
const MAX_HEADER_LEN: usize = 256;

#[derive(Clone, Debug)]
struct Entry {
    oracle_id: String,
    name: String,
    offset: u64,
    len: usize,
}

/// A byte-range index over a release's sealed lowered-faces cache
/// (`lowered-<key>.jsonl`), ordered by Oracle id.
///
/// Loads from the sealed sidecar `lowered-<key>.idx` when present and matching
/// the cache's header and byte length; else scans `lowered-<key>.jsonl` in one
/// pass (no JSON tree built) and writes the sidecar atomically.
#[derive(Clone, Debug)]
pub struct Index {
    path: PathBuf,
    /// The cache file, held open since before its first byte was read ([`load_held`]): another
    /// process's eviction (`evict`) may unlink `path` at any time, and an open handle
    /// keeps reading the same bytes (`None` for an in-memory index).
    file: Option<Arc<File>>,
    schema: Value,
    entries: Vec<Entry>,
    by_id: BTreeMap<String, usize>,
    by_name: BTreeMap<String, usize>,
    /// Sparse ASCII diacritic-folded fallback index for non-ASCII face names.
    /// `Some(pos)` is an unambiguous match; `None` marks a folded collision
    /// (two distinct entries folding to the same key, or colliding with an
    /// exact `by_name` entry) and is refused on fallback lookup.
    by_folded: BTreeMap<String, Option<usize>>,
    fallback: Option<Arc<Vec<Lowered>>>,
}

impl Index {
    /// Opens and indexes the release's lowered-faces cache, falling back to
    /// the census path (and an in-memory index when the release directory is
    /// read-only) if the cache is absent or fails seal validation.
    pub fn open(rel: &Release) -> Result<Self, Error> {
        let _ = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
        let path = cache::cache_path(rel);
        let load = || path.as_ref().and_then(|p| try_load(p, &rel.schema));
        if let Some(idx) = load() {
            return Ok(idx);
        }
        let cards = cached_shared(rel)?;
        if let Some(idx) = load() {
            return Ok(idx);
        }
        Ok(Self::from_cards(cards))
    }

    /// Builds an in-memory index directly from already-lowered cards (in
    /// Oracle-id order) without a backing cache file.
    pub fn from_cards(cards: Arc<Vec<Lowered>>) -> Self {
        let entries: Vec<Entry> = cards
            .iter()
            .map(|c| Entry {
                oracle_id: c.oracle_id.clone(),
                name: c.name.clone(),
                offset: 0,
                len: 0,
            })
            .collect();
        let Lookups {
            by_id,
            by_name,
            by_folded,
        } = build_lookups(&entries);
        Self {
            path: PathBuf::new(),
            file: None,
            schema: Value::Null,
            entries,
            by_id,
            by_name,
            by_folded,
            fallback: Some(cards),
        }
    }

    /// Number of indexed lowered cards.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Whether the index holds no cards.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Oracle ids of all indexed cards, in Oracle-id order.
    pub fn ids(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|e| e.oracle_id.as_str())
    }
    /// Oracle id at Oracle-id-order position `pos`.
    pub fn id_at(&self, pos: usize) -> Option<&str> {
        self.entries.get(pos).map(|e| e.oracle_id.as_str())
    }
    /// Face name for Oracle id `id`.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(|&p| self.entries[p].name.as_str())
    }
    /// Face name at Oracle-id-order position `pos`.
    pub fn name_at(&self, pos: usize) -> Option<&str> {
        self.entries.get(pos).map(|e| e.name.as_str())
    }
    /// Position (`0..self.len()`) of Oracle id `id` in Oracle-id order.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }
    /// Position of the first card with face name `name` in Oracle-id order.
    pub fn position_by_name(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }
    /// Oracle id of the first card with face name `name` in Oracle-id order,
    /// falling back to an unambiguous ASCII diacritic-folded match on an exact
    /// miss.
    pub fn id_by_name(&self, name: &str) -> Option<&str> {
        if let Some(&p) = self.by_name.get(name) {
            return Some(self.entries[p].oracle_id.as_str());
        }
        let folded = fold_ascii(name);
        match self.by_folded.get(folded.as_ref()) {
            Some(Some(p)) => Some(self.entries[*p].oracle_id.as_str()),
            Some(None) => None,
            None => (folded.as_ref() != name)
                .then(|| self.by_name.get(folded.as_ref()))
                .flatten()
                .map(|&p| self.entries[p].oracle_id.as_str()),
        }
    }
    /// Byte range (`start..end`) of `id`'s JSON line inside the cache file, or
    /// `None` if `id` is absent or the index is in-memory (fallback mode).
    pub fn byte_range(&self, id: &str) -> Option<Range<u64>> {
        if self.fallback.is_some() {
            return None;
        }
        let e = &self.entries[*self.by_id.get(id)?];
        Some(e.offset..e.offset + e.len as u64)
    }

    /// Reads, parses and lowers only the cards named in `ids`, in the exact
    /// order asked. Returns an error if any requested id is not in the index.
    pub fn lower<I, S>(&self, ids: I) -> Result<Vec<Lowered>, Error>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if let Some(cards) = &self.fallback {
            return ids
                .into_iter()
                .map(|id| {
                    let &pos = self
                        .by_id
                        .get(id.as_ref())
                        .ok_or(Error::Pin("oracle id not in lowered index"))?;
                    Ok(cards[pos].clone())
                })
                .collect();
        }
        let schema = Schema::new(&self.schema).ok_or(Error::Pin("schema types"))?;
        let mut iter = ids.into_iter().peekable();
        if iter.peek().is_none() {
            return Ok(Vec::new());
        }
        let file = self.handle()?;
        let mut buf = Vec::new();
        let mut out = Vec::new();
        for id in iter {
            let &pos = self
                .by_id
                .get(id.as_ref())
                .ok_or(Error::Pin("oracle id not in lowered index"))?;
            out.push(self.read_and_judge(file, &mut buf, &schema, pos, |_| {})?);
        }
        Ok(out)
    }

    /// Reads, parses and lowers the single entry at Oracle-id-order position
    /// `pos`, or returns `Ok(None)` when `pos >= self.len()`.
    pub fn lower_at(&self, pos: usize) -> Result<Option<Lowered>, Error> {
        if pos >= self.entries.len() {
            return Ok(None);
        }
        if let Some(cards) = &self.fallback {
            return Ok(Some(cards[pos].clone()));
        }
        let schema = Schema::new(&self.schema).ok_or(Error::Pin("schema types"))?;
        let file = self.handle()?;
        let mut buf = Vec::new();
        self.read_and_judge(file, &mut buf, &schema, pos, |_| {})
            .map(Some)
    }

    /// Reads, parses and lowers a single card by Oracle id, returning
    /// `Ok(None)` if `id` is not in the index.
    pub fn lower_one(&self, id: &str) -> Result<Option<Lowered>, Error> {
        match self.position(id) {
            Some(pos) => self.lower_at(pos),
            None => Ok(None),
        }
    }

    /// Raw [`FaceRec`] records of card `id` in ascending `face_index` order
    /// (front face first, then back face or inset; CR 712.1, 716.1).
    /// Returns `Ok(None)` if `id` is absent or the index is in-memory fallback mode.
    pub fn faces_of(&self, id: &str) -> Result<Option<Vec<FaceRec>>, Error> {
        let Some(pos) = self.position(id) else {
            return Ok(None);
        };
        if self.fallback.is_some() {
            return Ok(None);
        }
        let file = self.handle()?;
        let entry = &self.entries[pos];
        let mut buf = vec![0u8; entry.len];
        file.read_exact_at(&mut buf, entry.offset)
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        let mut out = Vec::new();
        for line in buf.split(|&b| b == b'\n') {
            let v = crate::json::parse(line).map_err(|e| Error::Json("lowered cache", e))?;
            let mut rec = FaceRec::of(v);
            rec.pool = true;
            out.push(rec);
        }
        out.sort_by_key(|r| r.face_index);
        Ok(Some(out))
    }

    /// Face names of card `id` in ascending `face_index` order (front face
    /// first, then back face or inset; CR 712.1, 716.1). Empty if `id` is absent.
    pub fn face_names_of(&self, id: &str) -> Result<Vec<String>, Error> {
        if let Some(recs) = self.faces_of(id)? {
            return Ok(recs.into_iter().map(|r| r.name).collect());
        }
        Ok(self
            .position(id)
            .and_then(|pos| {
                self.fallback
                    .as_ref()
                    .map(|cards| vec![cards[pos].name.clone()])
            })
            .unwrap_or_default())
    }

    fn handle(&self) -> Result<&File, Error> {
        self.file.as_deref().ok_or_else(|| {
            Error::Io(
                self.path.clone(),
                std::io::Error::from(std::io::ErrorKind::NotFound),
            )
        })
    }

    /// Card `id` lowered as if its front face did not print ability `k` (counted from 0): what the
    /// scenario harness takes to switch one printed ability off. `None` for an unknown id, a face
    /// with no ability `k`, or an index that holds no face records.
    pub fn lower_without(&self, id: &str, k: usize) -> Result<Option<Lowered>, Error> {
        let (Some(pos), None) = (self.position(id), &self.fallback) else {
            return Ok(None);
        };
        let schema = Schema::new(&self.schema).ok_or(Error::Pin("schema types"))?;
        let mut had = false;
        let edit = |recs: &mut [FaceRec]| {
            had = recs
                .first_mut()
                .is_some_and(|front| cut(&mut front.card, k));
        };
        let got = self.read_and_judge(self.handle()?, &mut Vec::new(), &schema, pos, edit);
        if !had {
            return Ok(None);
        }
        got.map(Some)
    }

    fn read_and_judge(
        &self,
        file: &File,
        buf: &mut Vec<u8>,
        schema: &Schema<'_>,
        pos: usize,
        edit: impl FnOnce(&mut [FaceRec]),
    ) -> Result<Lowered, Error> {
        let entry = &self.entries[pos];
        buf.resize(entry.len, 0);
        file.read_exact_at(buf, entry.offset)
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        // One entry spans all of a card's consecutive face lines (CR 712.1).
        let mut recs = Vec::new();
        for line in buf.split(|&b| b == b'\n') {
            let v = crate::json::parse(line).map_err(|e| Error::Json("lowered cache", e))?;
            recs.push(FaceRec::of(v));
        }
        edit(&mut recs);
        judge_card(schema, &recs.iter().collect::<Vec<_>>())
            .map_err(|_| Error::Pin("lowered cache entry refused by judge"))
    }
}

/// Takes ability `k` out of a face's card IR; `false` when it has none.
fn cut(card: &mut Value, k: usize) -> bool {
    let Value::Obj(members) = card else {
        return false;
    };
    let abilities = members.iter_mut().find(|(name, _)| name == "abilities");
    match abilities {
        Some((_, Value::Arr(a))) if k < a.len() => {
            a.remove(k);
            true
        }
        _ => false,
    }
}

/// The lowerable pool cards as a shared [`Arc`], returning the process memo
/// directly without cloning the vector. Reads the memo, else the lowered cache,
/// else runs the census. Cards are in Oracle-id order.
pub fn cached_shared(rel: &Release) -> Result<Arc<Vec<Lowered>>, Error> {
    if let Some(v) = memo_get(&MEMO_LOWERED, rel) {
        return Ok(v);
    }
    let _guard = MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = memo_get(&MEMO_LOWERED, rel) {
        return Ok(v);
    }
    if let Some(out) = cache::read_lowered_cache(rel)? {
        let arc = Arc::new(out);
        memo_put(&MEMO_LOWERED, rel, Arc::clone(&arc));
        return Ok(arc);
    }
    let run = census::census_beside(rel, false)?;
    Ok(memo_get(&MEMO_LOWERED, rel).unwrap_or_else(|| Arc::new(run.cards)))
}

fn split_header(sealed: &[u8]) -> Option<(&str, usize, &[u8])> {
    let nl = sealed.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&sealed[..nl]).ok()?;
    Some((header, nl + 1, &sealed[nl + 1..]))
}

/// Writes the sealed `lowered-<key>.idx` sidecar beside `lowered-<key>.jsonl`
/// (or the shared census's `lowered.idx` beside its `lowered.jsonl`) using the
/// just-sealed JSONL bytes and the cards in matching Oracle-id order.
pub(super) fn write_sidecar(idx_path: &Path, sealed_jsonl: &[u8], cards: &[Lowered]) {
    let Some((header, body_offset, body)) = split_header(sealed_jsonl) else {
        return;
    };
    let mut entries = Vec::with_capacity(cards.len());
    let mut pos = 0usize;
    for card in cards {
        // The card's face lines are consecutive: one entry spans them all.
        let start = pos;
        let mut end = pos;
        for _ in 0..super::faces::records(card) {
            let rest = &body[pos..];
            let line_len = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            if line_len == 0 {
                return;
            }
            end = pos + line_len;
            pos = end + usize::from(line_len < rest.len());
        }
        entries.push(Entry {
            oracle_id: card.oracle_id.clone(),
            name: card.name.clone(),
            offset: (body_offset + start) as u64,
            len: end - start,
        });
    }
    if pos == body.len() {
        let raw = format_sidecar(sealed_jsonl.len() as u64, header, &entries);
        cache::write_atomic(idx_path, &cache::seal(&raw));
    }
}

fn sidecar_path(jsonl_path: &Path) -> PathBuf {
    jsonl_path.with_extension("idx")
}

/// The index of the cache at `jsonl_path`; `None` when it is absent or not valid, and the caller builds it.
fn try_load(jsonl_path: &Path, schema: &Value) -> Option<Index> {
    load_held(File::open(jsonl_path).ok()?, jsonl_path, schema)
}

/// The index of the cache file `held`, opened from `jsonl_path`. The file is opened once, before anything is
/// read: another process's eviction (`evict`) may unlink the path at any later moment, and the index keeps
/// this handle.
fn load_held(held: File, jsonl_path: &Path, schema: &Value) -> Option<Index> {
    let held = Arc::new(held);
    if let Some(mut idx) = try_load_sidecar(&held, jsonl_path, schema) {
        idx.file = Some(held);
        return Some(idx);
    }
    let mut bytes = Vec::new();
    (&*held).seek(SeekFrom::Start(0)).ok()?;
    (&*held).read_to_end(&mut bytes).ok()?;
    let mut idx = from_sealed_jsonl(jsonl_path, &bytes, schema)?;
    idx.file = Some(held);
    if let Some((header, _, _)) = split_header(&bytes) {
        let raw = format_sidecar(bytes.len() as u64, header, &idx.entries);
        cache::write_atomic(&sidecar_path(jsonl_path), &cache::seal(&raw));
    }
    Some(idx)
}

fn read_jsonl_stamp(mut file: &File) -> Option<(u64, String)> {
    let file_len = file.metadata().ok()?.len();
    let mut head = [0u8; MAX_HEADER_LEN];
    let n = file.read(&mut head).ok()?;
    let nl = head[..n].iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&head[..nl]).ok()?;
    header
        .starts_with(cache::HEADER_PREFIX)
        .then(|| (file_len, header.to_owned()))
}

fn try_load_sidecar(held: &File, jsonl_path: &Path, schema: &Value) -> Option<Index> {
    let (file_len, header) = read_jsonl_stamp(held)?;
    let idx_bytes = std::fs::read(sidecar_path(jsonl_path)).ok()?;
    from_sealed_sidecar(jsonl_path, file_len, &header, &idx_bytes, schema)
}

fn format_sidecar(jsonl_len: u64, jsonl_header: &str, entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 72 + 128);
    out.extend_from_slice(format!("{jsonl_len}\t{jsonl_header}\n").as_bytes());
    for e in entries {
        out.extend_from_slice(format!("{}\t{}\t", e.offset, e.len).as_bytes());
        escape_tsv(&e.oracle_id, &mut out);
        out.push(b'\t');
        escape_tsv(&e.name, &mut out);
        out.push(b'\n');
    }
    out
}

fn from_sealed_sidecar(
    jsonl_path: &Path,
    jsonl_len: u64,
    jsonl_header: &str,
    idx_bytes: &[u8],
    schema: &Value,
) -> Option<Index> {
    let body = cache::unseal(idx_bytes)?;
    let mut lines = std::str::from_utf8(body).ok()?.lines();
    let (recorded_len, recorded_header) = lines.next()?.split_once('\t')?;
    if recorded_len.parse::<u64>().ok()? != jsonl_len || recorded_header != jsonl_header {
        return None;
    }
    let mut entries = Vec::new();
    for line in lines.filter(|l| !l.is_empty()) {
        entries.push(parse_sidecar_line(line, jsonl_len)?);
    }
    build_index(jsonl_path, entries, schema)
}

fn parse_sidecar_line(line: &str, jsonl_len: u64) -> Option<Entry> {
    let mut parts = line.split('\t');
    let offset: u64 = parts.next()?.parse().ok()?;
    let len: usize = parts.next()?.parse().ok()?;
    let oracle_id = unescape_tsv(parts.next()?)?;
    let name = unescape_tsv(parts.next()?)?;
    if parts.next().is_some() || offset.checked_add(len as u64)? > jsonl_len {
        return None;
    }
    Some(Entry {
        oracle_id,
        name,
        offset,
        len,
    })
}

fn from_sealed_jsonl(path: &Path, bytes: &[u8], schema: &Value) -> Option<Index> {
    let body = cache::unseal(bytes)?;
    let body_offset = bytes.len().checked_sub(body.len())?;
    let mut entries = Vec::<Entry>::new();
    let mut pos = 0usize;
    while pos < body.len() {
        let rest = &body[pos..];
        let line_len = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
        let line = &rest[..line_len];
        if !line.is_empty() {
            let (oracle_id, name) = scan_line(line)?;
            // A card's further face lines extend its entry (CR 712.1).
            match entries.last_mut() {
                Some(e) if e.oracle_id == oracle_id => {
                    e.len = body_offset + pos + line_len - e.offset as usize;
                }
                _ => entries.push(Entry {
                    oracle_id,
                    name,
                    offset: (body_offset + pos) as u64,
                    len: line_len,
                }),
            }
        }
        pos += line_len + usize::from(line_len < rest.len());
    }
    build_index(path, entries, schema)
}

fn build_index(path: &Path, mut entries: Vec<Entry>, schema: &Value) -> Option<Index> {
    if entries.is_empty() {
        return None;
    }
    if !entries.windows(2).all(|w| w[0].oracle_id <= w[1].oracle_id) {
        entries.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    }
    let Lookups {
        by_id,
        by_name,
        by_folded,
    } = build_lookups(&entries);
    Some(Index {
        path: path.to_path_buf(),
        file: None,
        schema: schema.clone(),
        entries,
        by_id,
        by_name,
        by_folded,
        fallback: None,
    })
}

struct Lookups {
    by_id: BTreeMap<String, usize>,
    by_name: BTreeMap<String, usize>,
    by_folded: BTreeMap<String, Option<usize>>,
}

fn build_lookups(entries: &[Entry]) -> Lookups {
    let mut by_id = BTreeMap::new();
    let mut by_name = BTreeMap::new();
    let mut by_folded: BTreeMap<String, Option<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        by_id.entry(e.oracle_id.clone()).or_insert(i);
        by_name.entry(e.name.clone()).or_insert(i);
        if let Cow::Owned(folded) = fold_ascii(&e.name) {
            by_folded
                .entry(folded)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(i));
        }
    }
    for (folded, slot) in &mut by_folded {
        if by_name.contains_key(folded) {
            *slot = None;
        }
    }
    Lookups {
        by_id,
        by_name,
        by_folded,
    }
}

fn escape_tsv(s: &str, out: &mut Vec<u8>) {
    for &b in s.as_bytes() {
        match b {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(b),
        }
    }
}

fn unescape_tsv(raw: &str) -> Option<String> {
    if !raw.as_bytes().contains(&b'\\') {
        return Some(raw.to_owned());
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 1;
            let esc = match *bytes.get(i)? {
                b'\\' => b'\\',
                b't' => b'\t',
                b'n' => b'\n',
                b'r' => b'\r',
                _ => return None,
            };
            out.push(esc);
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed_lines(lines: &[&[u8]]) -> Vec<u8> {
        let body: Vec<u8> = lines.iter().flat_map(|l| [*l, b"\n"].concat()).collect();
        cache::seal(&body)
    }

    #[test]
    fn scan_line_handles_order_escapes_and_errors() {
        let a = br#"{"context":{"name":"ignored"},"identity":{"face_index":0,"provider_id":"id-001"},"name":"Card A","readings":[{"name":"also-ignored"}]}"#;
        assert_eq!(
            scan_line(a),
            Some(("id-001".to_owned(), "Card A".to_owned()))
        );
        let b = br#"{"name":"Card B","readings":[{"identity":{"provider_id":"nested"}}],"identity":{"provider_id":"id-002"}}"#;
        assert_eq!(
            scan_line(b),
            Some(("id-002".to_owned(), "Card B".to_owned()))
        );
        let esc = br#"{"identity":{"provider_id":"id-esc"},"name":"Alpha \"Beta\" \\ \u00e9 \uD83D\uDE00"}"#;
        assert_eq!(
            scan_line(esc),
            Some((
                "id-esc".to_owned(),
                "Alpha \"Beta\" \\ \u{e9} \u{1f600}".to_owned()
            ))
        );
        assert_eq!(scan_line(b"not-json"), None);
        assert_eq!(scan_line(br#"{"identity":{"provider_id":"id-1""#), None);
        assert_eq!(
            scan_line(br#"{"context":[}],"identity":{"provider_id":"id-1"},"name":"x"}"#),
            None
        );
    }

    #[test]
    fn sidecar_round_trip_and_stamp_validation() {
        let sealed_jsonl = sealed_lines(&[
            br#"{"identity":{"provider_id":"id-b"},"name":"Shared\tName"}"#,
            br#"{"identity":{"provider_id":"id-a"},"name":"Shared\tName"}"#,
            br#"{"identity":{"provider_id":"id-c"},"name":"Unique\\One"}"#,
            br#"{"identity":{"provider_id":"id-d"},"name":"C\u00e9lestia"}"#,
        ]);
        let (header, _, _) = split_header(&sealed_jsonl).expect("hdr");
        let jlen = sealed_jsonl.len() as u64;
        let load = |len, hdr, bytes: &[u8]| {
            from_sealed_sidecar(Path::new("dummy.jsonl"), len, hdr, bytes, &Value::Null)
        };

        let scanned =
            from_sealed_jsonl(Path::new("dummy.jsonl"), &sealed_jsonl, &Value::Null).expect("scan");
        let sealed_idx = cache::seal(&format_sidecar(jlen, header, &scanned.entries));
        let from_idx = load(jlen, header, &sealed_idx).expect("sidecar");

        assert_eq!(from_idx.len(), 4);
        assert_eq!(
            from_idx.ids().collect::<Vec<_>>(),
            vec!["id-a", "id-b", "id-c", "id-d"]
        );
        assert_eq!(from_idx.position_by_name("Shared\tName"), Some(0));
        assert_eq!(from_idx.id_by_name("Shared\tName"), Some("id-a"));
        assert_eq!(from_idx.id_by_name("Celestia"), Some("id-d"));
        assert_eq!(scanned.id_by_name("Celestia"), Some("id-d"));
        assert_eq!(from_idx.name_of("id-c"), Some("Unique\\One"));

        assert!(load(jlen + 1, header, &sealed_idx).is_none());
        assert!(load(jlen, "gx-cache 2 3 0000", &sealed_idx).is_none());
        let mut tampered = sealed_idx;
        let last = tampered.len() - 2;
        tampered[last] ^= 1;
        assert!(load(jlen, header, &tampered).is_none());
    }

    #[test]
    fn from_sealed_jsonl_orders_by_id_and_matches_byte_ranges() {
        let sealed = sealed_lines(&[
            br#"{"identity":{"provider_id":"id-b"},"name":"Shared"}"#,
            br#"{"identity":{"provider_id":"id-a"},"name":"Shared"}"#,
        ]);
        let idx = from_sealed_jsonl(Path::new("dummy"), &sealed, &Value::Null).expect("index");
        assert_eq!(idx.len(), 2);
        assert_eq!(idx.id_by_name("Shared"), Some("id-a"));
        for id in ["id-a", "id-b"] {
            let r = idx.byte_range(id).expect("range");
            let parsed =
                crate::json::parse(&sealed[r.start as usize..r.end as usize]).expect("json");
            assert_eq!(FaceRec::of(parsed).oracle_id, id);
        }
    }
}

#[cfg(test)]
mod evict_tests {
    use super::*;

    /// A clean scratch folder of one test.
    fn scratch(name: &str) -> PathBuf {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("gx-index-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    /// A sealed cache of one card in `dir`, and that card's line.
    fn one_card(dir: &Path) -> (PathBuf, &'static [u8]) {
        let line = br#"{"identity":{"provider_id":"a"},"name":"A"}"#;
        let path = dir.join("lowered-k.jsonl");
        std::fs::write(&path, cache::seal(&[&line[..], b"\n"].concat())).expect("write");
        (path, line)
    }

    /// The bytes of card "a", read as a lookup reads them.
    fn read_a(idx: &Index) -> Vec<u8> {
        let r = idx.byte_range("a").expect("card");
        let mut buf = vec![0u8; (r.end - r.start) as usize];
        let file = idx.handle().expect("the index holds its file");
        file.read_exact_at(&mut buf, r.start).expect("read");
        buf
    }

    /// Another process's eviction unlinks the cache file mid-run (#2459): an opened index keeps reading its
    /// bytes, whether the file went after the index was made or between its opening and its first read,
    /// with the sidecar and without it.
    #[test]
    fn an_index_survives_its_file_being_unlinked_at_any_moment() {
        let dir = scratch("unlinked");
        let (path, line) = one_card(&dir);
        let after = try_load(&path, &Value::Null).expect("index");
        assert!(sidecar_path(&path).exists());
        let held = File::open(&path).expect("open");
        std::fs::remove_file(&path).expect("evict");
        assert_eq!(read_a(&after), line);
        let by_sidecar = load_held(held.try_clone().expect("handle"), &path, &Value::Null);
        assert_eq!(read_a(&by_sidecar.expect("by the sidecar")), line);
        std::fs::remove_file(sidecar_path(&path)).expect("evict the sidecar");
        let by_scan = load_held(held, &path, &Value::Null);
        assert_eq!(read_a(&by_scan.expect("by a scan")), line);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A sidecar left behind without its cache file gives no index, so [`Index::open`] builds the cache again.
    #[test]
    fn a_sidecar_without_its_file_gives_no_index() {
        let dir = scratch("sidecar");
        let (path, _) = one_card(&dir);
        try_load(&path, &Value::Null).expect("index");
        std::fs::remove_file(&path).expect("evict");
        assert!(sidecar_path(&path).exists());
        assert!(try_load(&path, &Value::Null).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
