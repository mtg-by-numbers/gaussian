//! `gx-front::lower::census`: one pass over a release's pool faces, lowering
//! every face it can, counting the rest by kind, and writing the lowered
//! faces, their byte-range index and the per-card verdicts to a [`Sink`].
//!
//! The pass and its process memo live here rather than in `lower.rs` (the
//! lowering itself): `lower` runs it for the beside-the-release caches, and
//! `lower::census_out` for the shared census's fixed names, so both come from
//! one implementation.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{CensusRun, Lowered, Refusal, Verdicts, cache, faces::judge_card, index, tokens};
use crate::census::{Census, Schema};
use crate::ogram::{Error, FaceRec, Release};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What a per-directory memo holds a table under: the release directory and
/// the named pool's digest ([`Release::pool_key`]), so a named pool's
/// restricted table is never what a run of the rule's pool reads (#6199).
pub(super) type MemoKey = (PathBuf, Option<String>);

type LoweredMemo = Vec<(MemoKey, Arc<Vec<Lowered>>)>;
type VerdictsMemo = Vec<(MemoKey, Arc<Verdicts>)>;

pub(super) static MEMO_LOWERED: Mutex<LoweredMemo> = Mutex::new(Vec::new());
pub(super) static MEMO_VERDICTS: Mutex<VerdictsMemo> = Mutex::new(Vec::new());
pub(super) static MEMO_INIT: Mutex<()> = Mutex::new(());

fn is_key(k: &MemoKey, rel: &Release) -> bool {
    k.0 == rel.dir() && k.1.as_deref() == rel.pool_key()
}

pub(super) fn memo_get<T>(memo: &Mutex<Vec<(MemoKey, Arc<T>)>>, rel: &Release) -> Option<Arc<T>> {
    memo.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| is_key(k, rel))
        .map(|(_, v)| Arc::clone(v))
}

pub(super) fn memo_put<T>(memo: &Mutex<Vec<(MemoKey, Arc<T>)>>, rel: &Release, val: Arc<T>) {
    let mut m = memo.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, slot)) = m.iter_mut().find(|(k, _)| is_key(k, rel)) {
        *slot = val;
    } else {
        let key = (rel.dir().to_path_buf(), rel.pool_key().map(str::to_owned));
        m.push((key, val));
    }
}

/// Where one census pass writes its three files.
#[derive(Clone, Debug)]
pub(super) struct Sink {
    /// The sealed lowered faces: `lowered-<key>.jsonl` beside the release, or
    /// `lowered.jsonl` in a shared census directory.
    pub lowered: PathBuf,
    /// The sealed byte-range sidecar of [`Sink::lowered`].
    pub idx: PathBuf,
    /// The sealed per-card verdicts: `verdicts-<key>.tsv`, or `verdicts.tsv`.
    pub verdicts: PathBuf,
}

impl Sink {
    /// The names the caches have always had beside the release (routed to
    /// `TEST_TMPDIR` for a read-only runfiles release), never the shared
    /// census's directory: that one is read only, by design. None for a named
    /// pool: those caches hold the rule's pool only (#6199).
    fn beside(rel: &Release) -> Option<Self> {
        if rel.pool_key().is_some() {
            return None;
        }
        let lowered = cache::beside_lowered_path(rel.dir());
        Some(Self {
            idx: lowered.with_extension("idx"),
            lowered,
            verdicts: cache::beside_verdicts_path(rel.dir()),
        })
    }
}

/// One card's face records so far, in file order (CR 712.1).
struct Group {
    oracle_id: String,
    /// The raw lines of the card's pool faces.
    lines: Vec<Vec<u8>>,
    /// The first face judged alone: the card's verdict when it is one face.
    first: Result<Lowered, Vec<Refusal>>,
}

type Entry = (Result<Lowered, Vec<Refusal>>, Vec<u8>);

impl Group {
    /// The card's verdict and the raw lines the lowered cache keeps for it.
    fn judge(self, schema: &Schema) -> (String, Entry) {
        let id = self.oracle_id;
        let verdict = if self.lines.len() == 1 {
            self.first
        } else {
            // A multi-face card is judged as a whole (CR 712.1); a line that
            // no longer parses is a refusal, never a panic.
            let recs: Result<Vec<FaceRec>, _> = self
                .lines
                .iter()
                .map(|l| crate::json::parse(l).map(FaceRec::of))
                .collect();
            match recs {
                Ok(mut recs) => {
                    recs.sort_by_key(|r| r.face_index);
                    judge_card(schema, &recs.iter().collect::<Vec<_>>())
                }
                Err(_) => Err(vec!["Layout::unreadable".into()]),
            }
        };
        let raw = if verdict.is_ok() {
            let mut raw = Vec::new();
            for l in &self.lines {
                raw.extend_from_slice(l);
                raw.push(b'\n');
            }
            raw
        } else {
            Vec::new()
        };
        (id, (verdict, raw))
    }
}

/// One whole-archive census at a time per process: a pass holds every pool
/// face's raw line and every lowered card at once (hundreds of megabytes), so
/// callers that arrive together queue instead of each holding that.
static ONE_PASS: Mutex<()> = Mutex::new(());

/// Each card's verdict and raw face lines, and the faces' token-making profiles.
type Walked = (BTreeMap<String, Entry>, Vec<(String, Vec<String>)>);

/// Every pool face of `rel`, judged by card: each card's verdict and raw face
/// lines, and (with `collect_tokens`) the faces' token-making profiles.
fn walk(rel: &Release, schema: &Schema, collect_tokens: bool) -> Result<Walked, Error> {
    let mut by_card: BTreeMap<String, Entry> = BTreeMap::new();
    let mut token_faces = Vec::new();
    // Every card of a meld pair by name, and the Oracle id of every card a pair makes.
    let mut halves: BTreeMap<String, Half> = BTreeMap::new();
    let mut made: BTreeMap<String, String> = BTreeMap::new();
    // The release lists a card's faces consecutively, in face order; a group
    // closes when the Oracle id changes.
    let mut group: Option<Group> = None;
    let close = |g: Group, by_card: &mut BTreeMap<String, Entry>| {
        let (id, entry) = g.judge(schema);
        by_card.insert(id, entry);
    };
    rel.faces(|f, line| {
        if !f.pool {
            return;
        }
        if let Some((partner, result)) = &f.meld {
            let (id, partner, result) = (f.oracle_id.clone(), partner.clone(), result.clone());
            let melds = super::meld::instructs(&f.card);
            halves.insert(
                f.name.clone(),
                Half {
                    id,
                    partner,
                    result,
                    melds,
                },
            );
        } else if f.layout == "meld" {
            made.insert(f.name.clone(), f.oracle_id.clone());
        }
        if collect_tokens {
            let profs = tokens::face_profiles(&f.card);
            if !profs.is_empty() {
                token_faces.push((f.oracle_id.clone(), profs));
            }
        }
        match &mut group {
            Some(g) if g.oracle_id == f.oracle_id => g.lines.push(line.to_vec()),
            _ => {
                if let Some(done) = group.take() {
                    close(done, &mut by_card);
                }
                group = Some(Group {
                    oracle_id: f.oracle_id.clone(),
                    lines: vec![line.to_vec()],
                    first: judge_card(schema, &[f]),
                });
            }
        }
    })?;
    if let Some(done) = group.take() {
        close(done, &mut by_card);
    }
    refuse_unmeldable(&halves, &made, &mut by_card);
    Ok((by_card, token_faces))
}

/// One card of a meld pair (CR 701.42b).
struct Half {
    id: String,
    /// The names of the other card and of the card the two make.
    partner: String,
    result: String,
    /// Whether its text has the instruction that melds the two.
    melds: bool,
}

/// Refuses a card of a meld pair that could never be melded, with nothing said (CR 701.42a): one
/// whose partner does not lower, and the one with the meld instruction when the card the two make
/// does not lower: its cost would be paid for nothing. The other card has no such text, so it plays
/// right without it: both tests read the verdicts as they were.
fn refuse_unmeldable(
    halves: &BTreeMap<String, Half>,
    made: &BTreeMap<String, String>,
    by_card: &mut BTreeMap<String, Entry>,
) {
    let lowers = |id: Option<&String>| {
        id.and_then(|id| by_card.get(id))
            .is_some_and(|(r, _)| r.is_ok())
    };
    let mut refused: Vec<(&String, &str)> = Vec::new();
    for h in halves.values() {
        if !lowers(halves.get(&h.partner).map(|p| &p.id)) {
            refused.push((&h.id, "meld partner"));
        } else if h.melds && !lowers(made.get(&h.result)) {
            refused.push((&h.id, "meld result"));
        }
    }
    for (id, why) in refused {
        if let Some((r @ Ok(_), _)) = by_card.get_mut(id) {
            *r = Err(vec![super::shape(why)]);
        }
    }
}

fn census_inner(
    rel: &Release,
    collect_tokens: bool,
    sink: Option<&Sink>,
) -> Result<CensusRun, Error> {
    let _one = ONE_PASS.lock().unwrap_or_else(|e| e.into_inner());
    let schema = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
    // #3536: the full pass (the census test's) keeps every lowered face's
    // unread members; the cache passes skip the ledger's cost.
    let (walked, tally) = if collect_tokens {
        crate::fields::tallied(|| walk(rel, &schema, true))
    } else {
        (walk(rel, &schema, false), crate::fields::Tally::new())
    };
    let (by_card, token_faces) = walked?;
    let mut c = Census::default();
    let mut cards = Vec::new();
    let mut verdicts = BTreeMap::new();
    let mut unread = BTreeMap::new();
    let mut raw = Vec::new();
    for (id, (r, line)) in by_card {
        match r {
            Ok(l) => {
                c.count(Ok(()));
                if collect_tokens {
                    unread.insert(id.clone(), unread_of(&tally, &id));
                }
                cards.push(l);
                verdicts.insert(id, Vec::new());
                // `line` holds the card's face lines, each ending in a newline.
                raw.extend_from_slice(&line);
            }
            Err(ks) => {
                verdicts.insert(id, ks.clone());
                c.count(Err(ks));
            }
        }
    }
    if let Some(sink) = sink {
        let sealed = cache::seal_owned(raw);
        cache::write_atomic(&sink.lowered, &sealed);
        index::write_sidecar(&sink.idx, &sealed, &cards);
        drop(sealed);
        if let Some(vraw) = cache::format_verdicts(&verdicts) {
            cache::write_atomic(&sink.verdicts, &cache::seal(&vraw));
        }
    }
    // A table already held for this directory and pool is the same data (the
    // pass is deterministic), and holders of it keep it: do not copy a second
    // one in.
    if memo_get(&MEMO_LOWERED, rel).is_none() {
        memo_put(&MEMO_LOWERED, rel, Arc::new(cards.clone()));
    }
    if memo_get(&MEMO_VERDICTS, rel).is_none() {
        memo_put(&MEMO_VERDICTS, rel, Arc::new(verdicts.clone()));
    }
    Ok(CensusRun {
        census: c,
        cards,
        verdicts,
        token_faces,
        unread,
    })
}

/// The unread member paths of card `id`'s faces in `tally`, face 0's as they
/// are and each later face's under `faces[i].` (#3536).
fn unread_of(tally: &crate::fields::Tally, id: &str) -> Vec<String> {
    let lo = (id.to_owned(), i64::MIN);
    tally
        .range(lo..)
        .take_while(|((i, _), _)| i == id)
        .flat_map(|((_, face), paths)| {
            paths.iter().map(move |p| match face {
                0 => p.clone(),
                n => format!("faces[{n}].{p}"),
            })
        })
        .collect()
}

/// One pass writing the beside-the-release caches of `rel` (none for a named
/// pool). The writes are best effort: a release read from a read-only tree
/// (Bazel runfiles) yields the same cards, just without a cache for the next
/// process.
pub(super) fn census_beside(rel: &Release, collect_tokens: bool) -> Result<CensusRun, Error> {
    census_inner(rel, collect_tokens, Sink::beside(rel).as_ref())
}

/// One pass writing the three files of `sink` (the shared census, whose
/// caller checks they landed: [`super::census_out::census_into`]).
pub(super) fn census_into_sink(rel: &Release, sink: &Sink) -> Result<CensusRun, Error> {
    census_inner(rel, false, Some(sink))
}
