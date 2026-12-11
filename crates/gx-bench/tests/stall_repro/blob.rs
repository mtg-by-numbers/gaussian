//! A stall repro as a file: the state blob (`gx-blob`, docs/hld/12-state-blob.md)
//! of the store at the decision just before a recorded capacity stall, the
//! decision (its seat, kind and list length) and the answer the game gave
//! it, and the Oracle ids of the
//! program's cards in card-id order. Replaying it is one `apply` over the
//! decoded store with a program linked from those ids alone, so it does not
//! read the deck lists, the stand-ins or the seed: a card change elsewhere in
//! the four decks cannot move it.
//!
//! The file holds no card names: the header, the Oracle ids and the blob,
//! whose all-zero runs are packed (most of a store is empty rows).
//!
//! | bytes | field |
//! |---|---|
//! | 4 | `GXSR` |
//! | 2 | [`FORMAT`] |
//! | 4 | `gx_ir::IR_VERSION` (a hash of gx-ir's sources) at recording: information only (the program is
//! |   | rebuilt from the Oracle ids by this build's compiler) |
//! | 2 | the store blob's schema (`StoreCodec::SCHEMA`) |
//! | 1 | the decision's seat |
//! | 1 | its kind (`DecisionKind` byte) |
//! | 2 | its legal list's length |
//! | 2 | the answer: an index into the decision's legal list |
//! | 2 | card count `n` |
//! | 36 n | each card's Oracle id, card id 1 first |
//! | 4 | the blob's unpacked length |
//! | rest | the blob, packed: (zero run u32, literal length u32, literal)* |

use gx_bench::real_cmdr::Reach;
use gx_bench::real_cmdr::link::{self, List, Pool as CardPool};
use gx_bench::transition::n4::{Dv, St};
use gx_blob::StoreCodec;
use gx_core::control::{Ctx, Env, Outcome, StoreRng, apply};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;

/// The command that records every repro again, from the seeds.
pub const RECORD: &str = "STALL_RECORD=1 cargo test --release -p gx-bench --test tests stall_repro:: \
                          -- --ignored --nocapture";

const MAGIC: [u8; 4] = *b"GXSR";
/// This file layout's version.
const FORMAT: u16 = 1;
/// An Oracle id's bytes.
const ID: usize = 36;

/// A decoded repro file.
pub struct Repro {
    /// The decision's seat, kind byte and list length: the decoded store
    /// must pose the same. Its tag is a `derived` generation, not state, so
    /// the replay reads it from the decoded store.
    pub decision: (u8, u8, u16),
    /// The answer the recorded game gave the decision.
    pub index: u16,
    /// Each card's Oracle id, card id 1 first.
    pub ids: Vec<String>,
    /// `IR_VERSION` at recording: information only, named when an
    /// outcome moves. Writing always stamps this build's.
    pub ir: u32,
    /// The store blob, unpacked.
    pub blob: Vec<u8>,
}

/// The repro file of `r`.
pub fn write(r: &Repro) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT.to_le_bytes());
    out.extend_from_slice(&gx_front::ir::IR_VERSION.to_le_bytes());
    out.extend_from_slice(&<St as StoreCodec>::SCHEMA.to_le_bytes());
    out.push(r.decision.0);
    out.push(r.decision.1);
    out.extend_from_slice(&r.decision.2.to_le_bytes());
    out.extend_from_slice(&r.index.to_le_bytes());
    out.extend_from_slice(&(r.ids.len() as u16).to_le_bytes());
    for id in &r.ids {
        assert_eq!(id.len(), ID, "an Oracle id is {ID} bytes");
        out.extend_from_slice(id.as_bytes());
    }
    out.extend_from_slice(&(r.blob.len() as u32).to_le_bytes());
    pack(&r.blob, &mut out);
    out
}

/// Reads a repro file; `Err` says why it is no longer this build's.
pub fn read(file: &[u8]) -> Result<Repro, String> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let s = file.get(at..at + n).ok_or("the file is truncated")?;
        at += n;
        Ok(s)
    };
    let u16_ = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    let u32_ = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if take(4)? != MAGIC {
        return Err("not a stall repro file".to_owned());
    }
    let format = u16_(take(2)?);
    if format != FORMAT {
        return Err(format!("file format {format}, this build reads {FORMAT}"));
    }
    let ir = u32_(take(4)?);
    let schema = u16_(take(2)?);
    if schema != <St as StoreCodec>::SCHEMA {
        return Err(format!(
            "store blob schema {schema}, this build's store layout is {}",
            <St as StoreCodec>::SCHEMA
        ));
    }
    let dec = take(4)?;
    let decision = (dec[0], dec[1], u16_(&dec[2..]));
    let index = u16_(take(2)?);
    let n = usize::from(u16_(take(2)?));
    let mut ids = Vec::with_capacity(n);
    for _ in 0..n {
        let id = std::str::from_utf8(take(ID)?).map_err(|_| "an Oracle id is not text")?;
        ids.push(id.to_owned());
    }
    let len = u32_(take(4)?) as usize;
    let blob = unpack(&file[at..], len)?;
    Ok(Repro {
        ir,
        decision,
        index,
        ids,
        blob,
    })
}

/// Appends `b` as (zero run, literal length, literal) records.
fn pack(b: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < b.len() {
        let z = b[i..].iter().take_while(|&&x| x == 0).count();
        i += z;
        // A literal ends at the next run of eight zeros (or the end).
        let start = i;
        while i < b.len() && !b[i..].starts_with(&[0; 8]) {
            i += 1;
        }
        out.extend_from_slice(&(z as u32).to_le_bytes());
        out.extend_from_slice(&((i - start) as u32).to_le_bytes());
        out.extend_from_slice(&b[start..i]);
    }
}

/// The `len` bytes [`pack`] wrote into `p`.
fn unpack(mut p: &[u8], len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(len);
    let word = |p: &[u8]| -> Result<usize, String> {
        let b = p.get(..4).ok_or("the packed blob is truncated")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    while !p.is_empty() {
        let (z, n) = (word(p)?, word(&p[4..])?);
        let lit = p.get(8..8 + n).ok_or("the packed blob is truncated")?;
        out.resize(out.len() + z, 0);
        out.extend_from_slice(lit);
        p = &p[8 + n..];
    }
    if out.len() != len {
        return Err(format!(
            "the blob unpacks to {} bytes, not {len}",
            out.len()
        ));
    }
    Ok(out)
}

/// The Oracle ids of `lists`' cards in card-id order: `link`'s ids, dense
/// from 1 in the pool's Oracle-id order.
pub fn card_ids(pool: &CardPool, lists: &[List]) -> Vec<String> {
    let mut ids: Vec<&str> = lists
        .iter()
        .flat_map(|l| l.main.iter().map(|(c, _)| c).chain(&l.commanders))
        .filter_map(|line| pool.resolve(line))
        .collect();
    let order: std::collections::BTreeMap<&str, usize> = pool
        .lowered_ids()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    ids.sort_by_key(|id| order.get(id).copied().unwrap_or(usize::MAX));
    ids.dedup();
    ids.into_iter().map(str::to_owned).collect()
}

/// The program of `ids` alone (card id `k + 1` is `ids[k]`) and the cards'
/// names, for the test's own report only.
pub fn program(pool: &CardPool, ids: &[String]) -> Result<link::Linked, String> {
    // `link` holds a list to one deck's size; the ids go in deck-sized lists.
    let lists: Vec<List> = ids
        .chunks(90)
        .map(|c| List {
            main: c.iter().map(|id| (id.clone(), 1)).collect(),
            commanders: Vec::new(),
        })
        .collect();
    let l = link::link(pool, &lists).map_err(|r| format!("its cards no longer link: {r:?}"))?;
    if card_ids(pool, &lists) != ids || l.names.len() != ids.len() {
        return Err("its cards no longer take the recorded card ids".to_owned());
    }
    Ok(l)
}

/// The state and outcome of [`replay_derived`].
pub struct Replayed {
    pub store: Box<St>,
    pub derived: Box<Dv>,
    pub outcome: Result<String, String>,
}

/// Decodes `r`'s store and answers its decision: the stall's debug text, or
/// `Ok` text for an outcome that is no stall. `Err` when the blob no longer
/// decodes.
pub fn replay(r: &Repro, l: &link::Linked) -> Result<(Box<St>, Result<String, String>), String> {
    let out = replay_derived(r, l)?;
    Ok((out.store, out.outcome))
}

/// Like [`replay`], returning `derived` alongside the store so a caller can
/// inspect views that refreshed before a downstream view stalled.
pub fn replay_derived(r: &Repro, l: &link::Linked) -> Result<Replayed, String> {
    let mut g = Box::new(St::EMPTY);
    g.decode(&r.blob)
        .map_err(|e| format!("the store blob does not decode: {e:?}"))?;
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = Reach::new(l.book.len());
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &l.book, &mut *x);
    let posed =
        Ctx::<Full, Reach, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env).decision();
    let dec = match posed {
        Ok(Some(dec)) => dec,
        other => return Err(format!("the decoded store poses no decision: {other:?}")),
    };
    if (dec.seat, dec.kind as u8, dec.count) != r.decision {
        return Err(format!(
            "the decoded store poses {:?}, not the recorded (seat, kind, count) {:?}",
            (dec.seat, dec.kind as u8, dec.count),
            r.decision
        ));
    }
    let o =
        apply::<Full, Reach, St, StoreRng>(&mut g, &mut d, &mut log, &mut env, dec.tag, r.index);
    let outcome = match o {
        Err(e) => Ok(format!("{e:?}")),
        Ok(Outcome::Decision(_)) => Err("it posed the next decision".to_owned()),
        Ok(other) => Err(format!("{other:?}")),
    };
    Ok(Replayed {
        store: g,
        derived: d,
        outcome,
    })
}
