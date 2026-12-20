//! `--cards-dir`, `--cards fixed`, and `--cardlib` loading for `mlp/3`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gx_bench::real_cmdr::{self, link, names::Names};
use gx_encode::facts::{CardFacts, CardLib, card_key};
use gx_simd::Level;

/// Unique card count above which `--cards-dir` compiles in chunks to stay
/// safely under `Program`'s `ID_SPACE` (`1_023`) cap.
const DIR_CHUNK_LIMIT: usize = 512;
/// Cards per chunk when `--cards-dir` exceeds [`DIR_CHUNK_LIMIT`].
const DIR_CHUNK_SIZE: usize = 500;

/// Parses a `GXCL` v1 frozen card-library file from `path`.
pub fn load_cardlib(path: &Path) -> Result<Arc<CardLib>, String> {
    CardLib::load_file(path)
        .map(Arc::new)
        .map_err(|e| format!("--cardlib {e}"))
}

/// Parses a JSON string literal starting just after its opening `"`, returning
/// `(unescaped, next_byte_index)`.
fn parse_json_str(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'"' {
            return Some((out, i));
        }
        if c == b'\\' {
            let esc = *b.get(i)?;
            i += 1;
            match esc {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let hex = std::str::from_utf8(b.get(i..i + 4)?).ok()?;
                    let code = u32::from_str_radix(hex, 16).ok()?;
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                    }
                    i += 4;
                }
                _ => return None,
            }
        } else {
            let s = std::str::from_utf8(&b[i - 1..]).ok()?;
            let ch = s.chars().next()?;
            out.push(ch);
            i += ch.len_utf8() - 1;
        }
    }
    None
}

fn skip_json_ws(b: &[u8], mut p: usize) -> usize {
    while p < b.len() && b[p].is_ascii_whitespace() {
        p += 1;
    }
    p
}

fn read_colon_str(b: &[u8], pos: usize) -> Option<(String, usize)> {
    let p = skip_json_ws(b, pos);
    if b.get(p) != Some(&b':') {
        return None;
    }
    let p2 = skip_json_ws(b, p + 1);
    if b.get(p2) != Some(&b'"') {
        return None;
    }
    parse_json_str(b, p2 + 1)
}

fn scan_json_card_array(b: &[u8], mut i: usize, out: &mut BTreeSet<String>) -> usize {
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            b'"' => {
                let Some((k, next)) = parse_json_str(b, i + 1) else {
                    return b.len();
                };
                i = next;
                if k == "name"
                    && let Some((val, n3)) = read_colon_str(b, i)
                {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        out.insert(trimmed.to_owned());
                    }
                    i = n3;
                }
            }
            _ => i += 1,
        }
    }
    i
}

/// Extracts card `"name"` values from `"cards"`, `"sideboard"`, `"commanders"`,
/// or `"decklist"` arrays in a SpellBench deck or deck-catalog JSON file.
fn extract_json_card_names(text: &str, out: &mut BTreeSet<String>) {
    let b = text.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != b'"' {
            i += 1;
            continue;
        }
        let Some((key, next)) = parse_json_str(b, i + 1) else {
            break;
        };
        i = skip_json_ws(b, next);
        if b.get(i) != Some(&b':') {
            continue;
        }
        i = skip_json_ws(b, i + 1);
        let is_list = matches!(
            key.as_str(),
            "cards" | "sideboard" | "commanders" | "decklist"
        );
        if is_list && b.get(i) == Some(&b'[') {
            i = scan_json_card_array(b, i, out);
        }
    }
}

/// Extracts card names from `.txt` / `.dek` decklist text (stripping `SB:` lines).
fn extract_text_card_names(text: &str, out: &mut BTreeSet<String>) {
    let mut cleaned = String::with_capacity(text.len());
    for line in text.lines() {
        let t = line.trim();
        let body = t
            .strip_prefix("SB:")
            .or_else(|| t.strip_prefix("sb:"))
            .unwrap_or(t)
            .trim();
        cleaned.push_str(body);
        cleaned.push('\n');
    }
    for line in gx_bench::real_cmdr::names::parse(&cleaned) {
        let trimmed = line.name.trim();
        if !trimmed.is_empty() {
            out.insert(trimmed.to_owned());
        }
    }
}

fn collect_dir_card_names(dir: &Path) -> Result<(usize, BTreeSet<String>), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("--cards-dir {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|de| de.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| matches!(ext, "json" | "txt" | "dek"))
        })
        .collect();
    entries.sort();
    if entries.is_empty() {
        return Err(format!(
            "--cards-dir {}: no .json, .txt, or .dek deck files found",
            dir.display()
        ));
    }
    let mut card_names = BTreeSet::new();
    for path in &entries {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("--cards-dir {}: {e}", path.display()))?;
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            extract_json_card_names(&text, &mut card_names);
        } else {
            extract_text_card_names(&text, &mut card_names);
        }
    }
    if card_names.is_empty() {
        return Err(format!(
            "--cards-dir {}: parsed 0 card names from {} files",
            dir.display(),
            entries.len()
        ));
    }
    Ok((entries.len(), card_names))
}

fn link_oids_chunk(pool: &link::Pool, dir: &Path, oids: &[String]) -> Result<CardFacts, String> {
    let lists: Vec<link::List> = oids
        .chunks(link::MAX_DECK as usize)
        .map(|ch| link::List {
            main: ch.iter().map(|o| (o.clone(), 1)).collect(),
            commanders: Vec::new(),
        })
        .collect();
    let linked = link::link(pool, &lists).map_err(|e| {
        format!(
            "--cards-dir {}: link failed: {:?}",
            dir.display(),
            e.by_reason
        )
    })?;
    let cards = u16::try_from(linked.book.len()).unwrap_or(u16::MAX);
    let keys: Vec<i32> = linked
        .oracle_ids
        .iter()
        .take(usize::from(cards))
        .map(|oid| card_key(oid))
        .collect();
    CardFacts::build(&linked.book, cards)
        .with_keys_sparse(&keys)
        .map_err(|e| format!("--cards-dir: {e}"))
}

fn chunk_oids(oids: &[String]) -> Vec<&[String]> {
    if oids.len() <= DIR_CHUNK_LIMIT {
        vec![oids]
    } else {
        oids.chunks(DIR_CHUNK_SIZE).collect()
    }
}

/// Compiles every deck file (`.json`, `.txt`, `.dek`) in `dir` against the
/// `GX_ORACLE_DIR` release and returns keyed [`CardFacts`], chunking at 500
/// cards whenever more than 512 unique cards resolve.
pub fn load_facts_from_dir(dir: &Path) -> Result<CardFacts, String> {
    let (n_files, card_names) = collect_dir_card_names(dir)?;
    let names_idx =
        Names::load().map_err(|e| format!("--cards-dir: Names::load failed ({e:?})"))?;
    let pool = link::Pool::load().map_err(|e| format!("--cards-dir: Pool::load failed ({e:?})"))?;
    let mut candidate_oids = BTreeSet::new();
    let mut unresolved = 0usize;
    for name in &card_names {
        let oid = names_idx.resolve(name).ok().or_else(|| pool.resolve(name));
        if let Some(oid) = oid {
            candidate_oids.insert(oid.to_owned());
        } else {
            unresolved += 1;
        }
    }
    pool.prefill(candidate_oids.iter().map(String::as_str));
    let mut compiled_oids = Vec::with_capacity(candidate_oids.len());
    let mut skipped = 0usize;
    for oid in candidate_oids {
        if pool.reasons(&oid).is_empty() {
            compiled_oids.push(oid);
        } else {
            skipped += 1;
        }
    }
    if compiled_oids.is_empty() {
        return Err(format!(
            "--cards-dir {}: 0 cards compiled ({unresolved} unresolved, {skipped} skipped)",
            dir.display()
        ));
    }
    let chunks = chunk_oids(&compiled_oids);
    let facts = if chunks.len() == 1 {
        link_oids_chunk(&pool, dir, chunks[0])?
    } else {
        let mut parts = Vec::with_capacity(chunks.len());
        for ch in chunks {
            parts.push(link_oids_chunk(&pool, dir, ch)?);
        }
        CardFacts::merge(&parts).map_err(|e| format!("--cards-dir: {e}"))?
    };
    if unresolved > 0 || skipped > 0 {
        eprintln!(
            "  --cards-dir {}: compiled {} cards from {n_files} decks ({unresolved} unresolved, {skipped} uncompilable skipped)",
            dir.display(),
            facts.cards(),
        );
    }
    Ok(facts)
}

/// Loads [`CardFacts`] from `--cards fixed`, `--cards-dir DIR`, and/or `--cardlib PATH`.
pub fn load_facts_and_cardlib(
    cards_fixed: bool,
    cards_dir: Option<&Path>,
    cardlib_path: Option<&Path>,
) -> Result<Option<CardFacts>, String> {
    if cards_fixed && cards_dir.is_some() {
        return Err("--cards fixed and --cards-dir cannot both be set".to_owned());
    }
    let lib = cardlib_path.map(load_cardlib).transpose()?;
    let base = if cards_fixed {
        let c = real_cmdr::load_fixed().map_err(|e| format!("--cards fixed: {e:?}"))?;
        let cards = u16::try_from(c.book.len()).unwrap_or(u16::MAX);
        let keys: Vec<i32> = c
            .oracle_ids
            .iter()
            .take(usize::from(cards))
            .map(|oid| card_key(oid))
            .collect();
        let f = CardFacts::build(&c.book, cards);
        let f = if keys.len() == usize::from(cards) {
            f.with_keys(&keys).map_err(str::to_owned)?
        } else {
            f
        };
        Some(f)
    } else if let Some(dir) = cards_dir {
        Some(load_facts_from_dir(dir)?)
    } else {
        None
    };
    Ok(match (base, lib) {
        (Some(f), Some(l)) => Some(f.with_cardlib_shared(l)),
        // Strip any GX_CARDLIB auto-loaded by `with_keys` when `--cardlib` was not passed.
        (Some(f), None) => Some(f.without_cardlib()),
        (None, Some(l)) => {
            eprintln!(
                "warning: --cardlib set without --cards-dir / --cards fixed; FaceFacts lanes will be zero"
            );
            Some(CardFacts::from_cardlib(l))
        }
        (None, None) => None,
    })
}

fn resolve_cardlib_facts(
    info: &gx_infer::ModelInfo,
    facts: Option<Arc<CardFacts>>,
) -> Result<Option<Arc<CardFacts>>, String> {
    if !info.needs_cardlib() {
        return Ok(facts);
    }
    if let Some(ref f) = facts
        && f.cardlib_hash() != 0
    {
        if f.is_empty() {
            eprintln!(
                "warning: evaluating {} ({}/{} front {}) without compiled FaceFacts (pass --cards-dir DIR to populate FaceFacts)",
                info.name, info.arch, info.major, info.front
            );
        }
        return Ok(facts);
    } else if let Some(p) = std::env::var_os("GX_CARDLIB").filter(|s| !s.is_empty()) {
        let lib = CardLib::load_file(Path::new(&p))
            .map(Arc::new)
            .map_err(|e| format!("GX_CARDLIB {e}"))?;
        let attached = match facts {
            Some(f) => Arc::new((*f).clone().with_cardlib_shared(lib)),
            None => {
                eprintln!(
                    "warning: evaluating {} ({}/{} front {}) from GX_CARDLIB without compiled FaceFacts (pass --cards-dir DIR to populate FaceFacts)",
                    info.name, info.arch, info.major, info.front
                );
                Arc::new(CardFacts::from_cardlib(lib))
            }
        };
        return Ok(Some(attached));
    }
    Err(format!(
        "net {} ({}/{} front {}) requires a frozen 64D CardLib (pass --cardlib PATH or set GX_CARDLIB)",
        info.name, info.arch, info.major, info.front
    ))
}

/// Loads a `gxnet/2` model at `level`, attaching `facts` (falling back to
/// `GX_CARDLIB` when needed, and failing loudly if a `CardLib` net lacks one).
pub fn load_model_with_facts(
    bytes: &[u8],
    level: Level,
    facts: Option<Arc<CardFacts>>,
) -> Result<gx_infer::Loaded, String> {
    let reg = gx_encode::Registry::builtin();
    let (net, schema) =
        gx_infer::file::read(bytes, &reg).map_err(|e| format!("load failed: {e:?}"))?;
    let resolved = resolve_cardlib_facts(&net.info, facts)?;
    let is_mlp3 = net.info.arch == gx_infer::mlp3::NAME && net.info.major == gx_infer::mlp3::MAJOR;
    if is_mlp3 && let Some(f) = resolved {
        let (l, val, pol) =
            gx_infer::mlp3::read_layers(&net, schema).map_err(|e| format!("load failed: {e:?}"))?;
        return Ok(Box::new(
            gx_infer::mlp3::Mlp3::new(net.info, l, val, pol, level).with_facts(f),
        ));
    }
    gx_infer::load(bytes, &reg, &gx_infer::file::Archs::for_level(level))
        .map_err(|e| format!("load failed: {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_oids_splits_above_512_in_chunks_of_500_and_merge_dedups() {
        let small: Vec<String> = (0..512).map(|i| format!("id-{i}")).collect();
        assert_eq!(chunk_oids(&small).len(), 1);
        let large: Vec<String> = (0..1_205).map(|i| format!("id-{i}")).collect();
        let parts = chunk_oids(&large);
        let lens: Vec<usize> = parts.iter().map(|c| c.len()).collect();
        assert_eq!(lens, vec![500, 500, 205]);

        // Merge two CardFacts built from gx_bench's Book with overlapping and zero keys.
        let p1 = gx_bench::prog::Book::new().expect("book");
        let f1 = CardFacts::build(&p1, 2)
            .with_keys_sparse(&[101, 0])
            .expect("f1");
        let f2 = CardFacts::build(&p1, 2)
            .with_keys_sparse(&[101, 202])
            .expect("f2");
        let merged = CardFacts::merge(&[f1, f2]).expect("merge");
        assert_eq!(merged.cards(), 2);
        assert!(merged.get_by_key(101, 0).is_some());
        assert!(merged.get_by_key(202, 0).is_some());
        assert!(merged.get_by_key(0, 0).is_none());
    }
}
