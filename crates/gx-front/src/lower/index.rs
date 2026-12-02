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

use super::{Lowered, cache, judge};
use crate::census::Schema;
use crate::json::Value;
use crate::ogram::{Error, FaceRec, Release};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Maximum nesting depth accepted while skipping a JSON value.
const MAX_SKIP_DEPTH: usize = 512;
/// Maximum header line length in a sealed cache file (`gx-cache 1 <n> <sha>`).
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
    schema: Value,
    entries: Vec<Entry>,
    by_id: BTreeMap<String, usize>,
    by_name: BTreeMap<String, usize>,
    fallback: Option<Arc<Vec<Lowered>>>,
}

impl Index {
    /// Opens and indexes the release's lowered-faces cache, falling back to
    /// the census path (and an in-memory index when the release directory is
    /// read-only) if the cache is absent or fails seal validation.
    pub fn open(rel: &Release) -> Result<Self, Error> {
        let _ = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
        let path = cache::cache_path(rel.dir());
        if let Some(idx) = try_load(&path, &rel.schema) {
            return Ok(idx);
        }
        let cards = cached_shared(rel)?;
        if let Some(idx) = try_load(&path, &rel.schema) {
            return Ok(idx);
        }
        Ok(Self::from_cards(cards))
    }

    /// Builds an in-memory index directly from already-lowered cards (in
    /// Oracle-id order) without a backing cache file.
    pub fn from_cards(cards: Arc<Vec<Lowered>>) -> Self {
        let mut entries = Vec::with_capacity(cards.len());
        let mut by_id = BTreeMap::new();
        let mut by_name = BTreeMap::new();
        for (i, c) in cards.iter().enumerate() {
            entries.push(Entry {
                oracle_id: c.oracle_id.clone(),
                name: c.name.clone(),
                offset: 0,
                len: 0,
            });
            by_id.entry(c.oracle_id.clone()).or_insert(i);
            by_name.entry(c.name.clone()).or_insert(i);
        }
        Self {
            path: PathBuf::new(),
            schema: Value::Null,
            entries,
            by_id,
            by_name,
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
    /// Oracle id of the first card with face name `name` in Oracle-id order.
    pub fn id_by_name(&self, name: &str) -> Option<&str> {
        self.by_name
            .get(name)
            .map(|&p| self.entries[p].oracle_id.as_str())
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
        let mut file = File::open(&self.path).map_err(|e| Error::Io(self.path.clone(), e))?;
        let mut buf = Vec::new();
        let mut out = Vec::new();
        for id in iter {
            let &pos = self
                .by_id
                .get(id.as_ref())
                .ok_or(Error::Pin("oracle id not in lowered index"))?;
            out.push(self.read_and_judge(&mut file, &mut buf, &schema, pos)?);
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
        let mut file = File::open(&self.path).map_err(|e| Error::Io(self.path.clone(), e))?;
        let mut buf = Vec::new();
        self.read_and_judge(&mut file, &mut buf, &schema, pos)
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

    fn read_and_judge(
        &self,
        file: &mut File,
        buf: &mut Vec<u8>,
        schema: &Schema<'_>,
        pos: usize,
    ) -> Result<Lowered, Error> {
        let entry = &self.entries[pos];
        file.seek(SeekFrom::Start(entry.offset))
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        buf.resize(entry.len, 0);
        file.read_exact(buf)
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        let v = crate::json::parse(buf).map_err(|e| Error::Json("lowered cache", e))?;
        let f = FaceRec::of(v);
        judge(schema, &f).map_err(|_| Error::Pin("lowered cache entry refused by judge"))
    }
}

/// The lowerable pool cards as a shared [`Arc`], returning the process memo
/// directly without cloning the vector. Reads the memo, else the lowered cache,
/// else runs the census. Cards are in Oracle-id order.
pub fn cached_shared(rel: &Release) -> Result<Arc<Vec<Lowered>>, Error> {
    if let Some(v) = super::memo_get(&super::MEMO_LOWERED, rel.dir()) {
        return Ok(v);
    }
    let _guard = super::MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = super::memo_get(&super::MEMO_LOWERED, rel.dir()) {
        return Ok(v);
    }
    if let Some(out) = cache::read_lowered_cache(rel)? {
        let arc = Arc::new(out);
        super::memo_put(&super::MEMO_LOWERED, rel.dir(), Arc::clone(&arc));
        return Ok(arc);
    }
    let run = super::census_inner(rel, false)?;
    Ok(super::memo_get(&super::MEMO_LOWERED, rel.dir()).unwrap_or_else(|| Arc::new(run.cards)))
}

fn split_header(sealed: &[u8]) -> Option<(&str, usize, &[u8])> {
    let nl = sealed.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&sealed[..nl]).ok()?;
    Some((header, nl + 1, &sealed[nl + 1..]))
}

/// Writes the sealed `lowered-<key>.idx` sidecar beside `lowered-<key>.jsonl`
/// using the just-sealed JSONL bytes and the cards in matching Oracle-id order.
pub(super) fn write_sidecar(dir: &Path, sealed_jsonl: &[u8], cards: &[Lowered]) {
    let Some((header, body_offset, body)) = split_header(sealed_jsonl) else {
        return;
    };
    let mut entries = Vec::with_capacity(cards.len());
    let mut pos = 0usize;
    for card in cards {
        let rest = &body[pos..];
        let line_len = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
        if line_len == 0 {
            return;
        }
        entries.push(Entry {
            oracle_id: card.oracle_id.clone(),
            name: card.name.clone(),
            offset: (body_offset + pos) as u64,
            len: line_len,
        });
        pos += line_len + usize::from(line_len < rest.len());
    }
    if pos == body.len() {
        let raw = format_sidecar(sealed_jsonl.len() as u64, header, &entries);
        cache::write_atomic(&sidecar_path(&cache::cache_path(dir)), &cache::seal(&raw));
    }
}

fn sidecar_path(jsonl_path: &Path) -> PathBuf {
    jsonl_path.with_extension("idx")
}

fn try_load(jsonl_path: &Path, schema: &Value) -> Option<Index> {
    if let Some(idx) = try_load_sidecar(jsonl_path, schema) {
        return Some(idx);
    }
    let bytes = std::fs::read(jsonl_path).ok()?;
    let idx = from_sealed_jsonl(jsonl_path, &bytes, schema)?;
    if let Some((header, _, _)) = split_header(&bytes) {
        let raw = format_sidecar(bytes.len() as u64, header, &idx.entries);
        cache::write_atomic(&sidecar_path(jsonl_path), &cache::seal(&raw));
    }
    Some(idx)
}

fn read_jsonl_stamp(jsonl_path: &Path) -> Option<(u64, String)> {
    let mut file = File::open(jsonl_path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let mut head = [0u8; MAX_HEADER_LEN];
    let n = file.read(&mut head).ok()?;
    let nl = head[..n].iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&head[..nl]).ok()?;
    header
        .starts_with("gx-cache 1 ")
        .then(|| (file_len, header.to_owned()))
}

fn try_load_sidecar(jsonl_path: &Path, schema: &Value) -> Option<Index> {
    let (file_len, header) = read_jsonl_stamp(jsonl_path)?;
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
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < body.len() {
        let rest = &body[pos..];
        let line_len = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
        let line = &rest[..line_len];
        if !line.is_empty() {
            let (oracle_id, name) = scan_line(line)?;
            entries.push(Entry {
                oracle_id,
                name,
                offset: (body_offset + pos) as u64,
                len: line_len,
            });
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
    let mut by_id = BTreeMap::new();
    let mut by_name = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        by_id.entry(e.oracle_id.clone()).or_insert(i);
        by_name.entry(e.name.clone()).or_insert(i);
    }
    Some(Index {
        path: path.to_path_buf(),
        schema: schema.clone(),
        entries,
        by_id,
        by_name,
        fallback: None,
    })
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

/// Scans one JSON object line and extracts `(identity.provider_id, name)`
/// without constructing a [`Value`] tree. Stops as soon as both fields are
/// found.
fn scan_line(line: &[u8]) -> Option<(String, String)> {
    let mut s = Scan { b: line, i: 0 };
    s.ws();
    s.expect(b'{')?;
    s.ws();
    if s.peek() == Some(b'}') {
        return Some((String::new(), String::new()));
    }
    let (mut oracle_id, mut name) = (None, None);
    loop {
        let key = s.next_member_key()?;
        if key == "name" && name.is_none() {
            let val = s.read_string_or_skip()?;
            if let Some(id) = oracle_id {
                return Some((id, val));
            }
            name = Some(val);
        } else if key == "identity" && oracle_id.is_none() {
            let val = s.read_identity_or_skip(name.is_some())?;
            if let Some(n) = name {
                return Some((val, n));
            }
            oracle_id = Some(val);
        } else {
            s.skip_value()?;
        }
        if !s.next_member_sep()? {
            return Some((oracle_id.unwrap_or_default(), name.unwrap_or_default()));
        }
    }
}

struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scan<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.i += 1)
    }

    fn next_member_key(&mut self) -> Option<Cow<'a, str>> {
        self.ws();
        let key = self.next_str()?;
        self.ws();
        self.expect(b':')?;
        self.ws();
        Some(key)
    }

    fn next_member_sep(&mut self) -> Option<bool> {
        self.ws();
        match self.peek()? {
            b',' => {
                self.i += 1;
                Some(true)
            }
            b'}' => {
                self.i += 1;
                Some(false)
            }
            _ => None,
        }
    }

    fn read_string_or_skip(&mut self) -> Option<String> {
        if self.peek() == Some(b'"') {
            self.next_str().map(Cow::into_owned)
        } else {
            self.skip_value()?;
            Some(String::new())
        }
    }

    fn read_identity_or_skip(&mut self, stop_on_found: bool) -> Option<String> {
        if self.peek() != Some(b'{') {
            self.skip_value()?;
            return Some(String::new());
        }
        self.i += 1;
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Some(String::new());
        }
        let mut found = None;
        loop {
            let key = self.next_member_key()?;
            if key == "provider_id" && found.is_none() {
                let val = self.read_string_or_skip()?;
                if stop_on_found {
                    return Some(val);
                }
                found = Some(val);
            } else {
                self.skip_value()?;
            }
            if !self.next_member_sep()? {
                return Some(found.unwrap_or_default());
            }
        }
    }

    /// Scans one JSON string literal, returning `(quote_start, end, escaped)`.
    fn scan_string_span(&mut self) -> Option<(usize, usize, bool)> {
        let quote_start = self.i;
        self.expect(b'"')?;
        let mut escaped = false;
        while let Some(&c) = self.b.get(self.i) {
            if c == b'"' {
                self.i += 1;
                return Some((quote_start, self.i, escaped));
            }
            if c == b'\\' {
                escaped = true;
                self.i += 1;
                self.peek()?;
                self.i += 1;
                continue;
            }
            if c < 0x20 {
                return None;
            }
            self.i += 1;
        }
        None
    }

    fn next_str(&mut self) -> Option<Cow<'a, str>> {
        let (start, end, escaped) = self.scan_string_span()?;
        if !escaped {
            return std::str::from_utf8(&self.b[start + 1..end - 1])
                .ok()
                .map(Cow::Borrowed);
        }
        match crate::json::parse(&self.b[start..end]).ok()? {
            Value::Str(s) => Some(Cow::Owned(s)),
            _ => None,
        }
    }

    fn skip_value(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => self.scan_string_span().map(|_| ()),
            b'{' | b'[' => self.skip_compound(),
            b't' | b'f' | b'n' | b'-' | b'0'..=b'9' => {
                while let Some(&c) = self.b.get(self.i) {
                    if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b',' | b'}' | b']') {
                        break;
                    }
                    self.i += 1;
                }
                Some(())
            }
            _ => None,
        }
    }

    fn skip_compound(&mut self) -> Option<()> {
        let mut stack = [0u8; MAX_SKIP_DEPTH];
        let mut depth = 0usize;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b'"' => {
                    self.scan_string_span()?;
                }
                b'{' | b'[' => {
                    if depth >= MAX_SKIP_DEPTH {
                        return None;
                    }
                    stack[depth] = if c == b'{' { b'}' } else { b']' };
                    depth += 1;
                    self.i += 1;
                }
                b'}' | b']' => {
                    if depth == 0 || stack[depth - 1] != c {
                        return None;
                    }
                    depth -= 1;
                    self.i += 1;
                    if depth == 0 {
                        return Some(());
                    }
                }
                _ => self.i += 1,
            }
        }
        None
    }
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

        assert_eq!(from_idx.len(), 3);
        assert_eq!(
            from_idx.ids().collect::<Vec<_>>(),
            vec!["id-a", "id-b", "id-c"]
        );
        assert_eq!(from_idx.position_by_name("Shared\tName"), Some(0));
        assert_eq!(from_idx.id_by_name("Shared\tName"), Some("id-a"));
        assert_eq!(from_idx.name_of("id-c"), Some("Unique\\One"));

        assert!(load(jlen + 1, header, &sealed_idx).is_none());
        assert!(load(jlen, "gx-cache 1 3 0000", &sealed_idx).is_none());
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
