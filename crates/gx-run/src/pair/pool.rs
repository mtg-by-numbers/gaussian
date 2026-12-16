//! 4-seat Commander deck pool (`pair --deck-pool DIR`): loads a directory of
//! `*.ids.tsv` deck lists once per process, splits deterministically into
//! `all` / `train` / `eval` by FNV-1a stem hash, validates single-commander
//! legality (with optional stand-ins), and links 4-deck pods on demand with a
//! bounded cache (`docs/hld/00-overview.md`).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Names, Resolved};
use gx_bench::real_cmdr::stamp::Stamp;
use gx_bench::real_cmdr::standins::{Stock, StoodIn, stand_in};
use gx_prog::format::{FORMATS, FormatId};

mod cache;

use super::game::{self, N, Source, Tables};
use super::json::PoolMeta;
use super::share;

/// Maximum number of linked 4-deck [`Tables`] cached by [`DeckPool`].
const CACHE_CAP: usize = 64;

/// How 4-deck pods are drawn from a [`DeckPool`] across seeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckSchedule {
    /// Independent deterministic SplitMix64 partial Fisher-Yates draw of 4
    /// distinct decks per pod.
    Random,
    /// Epoch-shuffled round-robin: each epoch shuffles `0..D` with SplitMix64
    /// Fisher-Yates and slices consecutive disjoint 4-deck pods so every deck
    /// plays an equal number of games per epoch.
    RoundRobin,
}

impl DeckSchedule {
    /// Parses `random` or `round-robin`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "random" => Some(Self::Random),
            "round-robin" => Some(Self::RoundRobin),
            _ => None,
        }
    }

    /// Canonical CLI / JSON name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::RoundRobin => "round-robin",
        }
    }
}

/// Deterministic train / eval split over deck stems in a [`DeckPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckSplit {
    /// Use every valid deck in the directory.
    All,
    /// Use the `1 - holdout` training split.
    Train,
    /// Use the `holdout` evaluation split.
    Eval,
}

impl DeckSplit {
    /// Parses `all`, `train`, or `eval`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "all" => Some(Self::All),
            "train" => Some(Self::Train),
            "eval" => Some(Self::Eval),
            _ => None,
        }
    }

    /// Canonical CLI / JSON name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Train => "train",
            Self::Eval => "eval",
        }
    }
}

/// Source of linked 4-deck [`Tables`] for each seed in a `pair` run.
pub trait TableSource: Sync {
    /// Returns the [`Tables`] for `seed`. All rotations of `seed` share the
    /// same [`Tables`].
    fn for_seed(&self, seed: u64) -> Result<Arc<Tables>, String>;
}

/// Fixed 4-deck [`TableSource`] used for `--lists` and default fixed decks.
pub struct FixedTables(pub Arc<Tables>);

impl TableSource for FixedTables {
    fn for_seed(&self, _seed: u64) -> Result<Arc<Tables>, String> {
        Ok(Arc::clone(&self.0))
    }
}

/// Dynamic pod [`TableSource`] backed by a [`DeckPool`].
pub struct PoolTables(pub DeckPool);

impl TableSource for PoolTables {
    fn for_seed(&self, seed: u64) -> Result<Arc<Tables>, String> {
        self.0.for_seed(seed)
    }
}

/// Configuration for loading a [`DeckPool`].
#[derive(Clone, Debug)]
pub struct PoolConfig {
    /// Directory containing `*.ids.tsv` deck files.
    pub dir: PathBuf,
    /// Stand in for cards that do not compile.
    pub standins: bool,
    /// Pod schedule across seeds.
    pub schedule: DeckSchedule,
    /// Stem split (`all`, `train`, or `eval`).
    pub split: DeckSplit,
    /// Fraction of stems routed to `Eval` (`0.0..1.0`).
    pub holdout: f64,
    /// First seed of the run (`seeds.0`), anchoring `pod_id`.
    pub base_seed: u64,
    /// Consecutive seeds sharing one pod (`>= 1`).
    pub seeds_per_pod: u64,
    /// Optional turn cap (`--turns N`).
    pub turns: Option<u32>,
    /// Whether to count engine allocations per apply (`--count-allocs`).
    pub count_allocs: bool,
    /// Seats per pod (`2` or `4`).
    pub seats: usize,
    /// Format used to validate decks and start games (`Commander` or `Pauper`).
    pub format: FormatId,
}

/// FNV-1a 64-bit hash.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h = OFFSET;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(PRIME);
    }
    h
}

/// Single SplitMix64 avalanche step.
#[inline]
fn splitmix64_mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Deterministic SplitMix64 PRNG for pod shuffling.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        splitmix64_mix(self.0)
    }

    /// Unbiased uniform integer in `0..bound` (`bound > 0`).
    fn range(&mut self, bound: usize) -> usize {
        debug_assert!(bound > 0);
        let b = bound as u64;
        let threshold = b.wrapping_neg() % b;
        loop {
            let v = self.next_u64();
            if v >= threshold {
                return (v % b) as usize;
            }
        }
    }
}

/// Deterministic FNV-1a stem split: returns `true` iff `stem` belongs to
/// `split` for the given `holdout` fraction (`0.0..1.0`).
pub fn in_split(stem: &str, split: DeckSplit, holdout: f64) -> bool {
    match split {
        DeckSplit::All => true,
        DeckSplit::Train | DeckSplit::Eval => {
            // Avalanche FNV-1a so short numeric stems ("001".."117") distribute
            // uniformly across [0, 1).
            let h = splitmix64_mix(fnv1a_64(stem.as_bytes()));
            let u = (h >> 11) as f64 * (1.0 / ((1u64 << 53) as f64));
            let is_eval = u < holdout;
            match split {
                DeckSplit::Eval => is_eval,
                DeckSplit::Train => !is_eval,
                DeckSplit::All => true,
            }
        }
    }
}

/// Deterministic pod selector for `seats` (2 or 4) from `count >= seats` decks.
/// For `seats == 2`, `RoundRobin` shuffles all `count * count` ordered pairs
/// `(a, b)` (including mirrors) once per epoch; `Random` draws `(a, b)` in `0..count`.
pub fn select_pod_for(
    count: usize,
    seats: usize,
    schedule: DeckSchedule,
    base_seed: u64,
    seeds_per_pod: u64,
    seed: u64,
) -> Vec<usize> {
    debug_assert!((seats == 2 || seats == N) && count >= seats);
    if seats != 2 {
        return select_pod(count, schedule, base_seed, seeds_per_pod, seed).to_vec();
    }
    let pod_id = seed.saturating_sub(base_seed) / seeds_per_pod.max(1);
    match schedule {
        DeckSchedule::Random => {
            let mut rng = SplitMix64::new(pod_id ^ 0x517c_c1b7_2722_0a95);
            vec![rng.range(count), rng.range(count)]
        }
        DeckSchedule::RoundRobin => {
            let total = count * count;
            let (epoch, slot) = (pod_id / total as u64, (pod_id % total as u64) as usize);
            let mut rng = SplitMix64::new(epoch ^ 0x94d0_49bb_1331_11eb);
            let mut perm: Vec<usize> = (0..total).collect();
            for i in (1..total).rev() {
                let j = rng.range(i + 1);
                perm.swap(i, j);
            }
            vec![perm[slot] / count, perm[slot] % count]
        }
    }
}

/// Pure deterministic pod index selector for `count >= 4` decks.
pub fn select_pod(
    count: usize,
    schedule: DeckSchedule,
    base_seed: u64,
    seeds_per_pod: u64,
    seed: u64,
) -> [usize; N] {
    debug_assert!(count >= N);
    let pod_id = seed.saturating_sub(base_seed) / seeds_per_pod.max(1);
    match schedule {
        DeckSchedule::Random => {
            let mut rng = SplitMix64::new(pod_id ^ 0x517c_c1b7_2722_0a95);
            let mut perm: Vec<usize> = (0..count).collect();
            for i in 0..N {
                let j = i + rng.range(count - i);
                perm.swap(i, j);
            }
            [perm[0], perm[1], perm[2], perm[3]]
        }
        DeckSchedule::RoundRobin => {
            let pods_per_epoch = (count / N) as u64;
            let epoch = pod_id / pods_per_epoch;
            let slot = (pod_id % pods_per_epoch) as usize;
            let mut rng = SplitMix64::new(epoch ^ 0x94d0_49bb_1331_11eb);
            let mut perm: Vec<usize> = (0..count).collect();
            for i in (1..count).rev() {
                let j = rng.range(i + 1);
                perm.swap(i, j);
            }
            let base = slot * N;
            [perm[base], perm[base + 1], perm[base + 2], perm[base + 3]]
        }
    }
}

/// One validated, pre-resolved (and optionally pre-stood-in) single-commander deck.
struct DeckEntry {
    stem: String,
    list: List,
    stood: Option<StoodIn>,
}

/// Bounded FIFO cache of linked 4-deck [`Tables`] keyed by ordered pod indices.
#[derive(Default)]
struct PodCache {
    entries: BTreeMap<[usize; N], Arc<Tables>>,
    order: VecDeque<[usize; N]>,
}

impl PodCache {
    fn get(&self, key: &[usize; N]) -> Option<Arc<Tables>> {
        self.entries.get(key).map(Arc::clone)
    }

    fn insert(&mut self, key: [usize; N], val: Arc<Tables>) {
        if self.entries.contains_key(&key) {
            return;
        }
        if self.entries.len() >= CACHE_CAP
            && let Some(old) = self.order.pop_front()
        {
            self.entries.remove(&old);
        }
        self.entries.insert(key, val);
        self.order.push_back(key);
    }
}

/// Shared validated deck entries for a directory + split + stand-in setting,
/// reused across jobs in `pair --batch`.
pub(super) struct LoadedDecks {
    pool: Arc<Pool>,
    decks: Vec<DeckEntry>,
    skipped: usize,
}

/// Pool of validated single-commander decks linked on demand into 4-seat pods.
pub struct DeckPool {
    loaded: Arc<LoadedDecks>,
    cfg: PoolConfig,
    cache: Mutex<PodCache>,
}

// Compile-time proof that `link::Pool` and `DeckPool` are `Sync` (no outer
// mutex needed around `link::Pool`).
const _: () = {
    fn assert_sync<T: Sync>() {}
    fn check() {
        assert_sync::<Pool>();
        assert_sync::<DeckPool>();
    }
    let _ = check;
};

/// Scans `dir` for `*.ids.tsv`, or else `*.tsv` / `*.txt`, sorted by stem.
fn scan_deck_files(dir: &Path) -> Result<Vec<(String, PathBuf, bool)>, String> {
    let (mut ids, mut tsv, mut txt) = (Vec::new(), Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let Some(name) = path
            .is_file()
            .then(|| path.file_name().and_then(|s| s.to_str()))
            .flatten()
        else {
            continue;
        };
        if let Some(s) = name.strip_suffix(".ids.tsv") {
            ids.push((s.to_owned(), path, true));
        } else if let Some(s) = name.strip_suffix(".tsv") {
            tsv.push((s.to_owned(), path, false));
        } else if let Some(s) = name.strip_suffix(".txt") {
            txt.push((s.to_owned(), path, false));
        }
    }
    let mut found = [ids, tsv, txt]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

/// Resolves a `.tsv` or `.txt` deck file via `pool` with lazy `Names` fallback.
fn resolve_text_deck(
    text: &str,
    pool: &Pool,
    names_cache: &mut Option<Names>,
) -> Result<Vec<Resolved>, String> {
    let tsv = names::ids_tsv(text);
    let lines: Vec<Line> = if tsv.is_empty() {
        names::parse(text)
    } else {
        (1u32..)
            .zip(tsv)
            .map(|(at, (count, name, section))| Line {
                count,
                name,
                section,
                at,
            })
            .collect()
    };
    lines
        .into_iter()
        .map(|line| {
            let oracle = match pool.resolve(&line.name) {
                Some(id) => Some(id.to_owned()),
                None => {
                    if names_cache.is_none() {
                        *names_cache = Some(Names::load().map_err(|m| game::missing(&m))?);
                    }
                    names_cache
                        .as_ref()
                        .and_then(|n| n.resolve(&line.name).ok())
                        .map(str::to_owned)
                }
            };
            Ok(Resolved {
                line,
                oracle,
                by_name: true,
                disagree: false,
                nearest: Vec::new(),
            })
        })
        .collect()
}

/// Resolves and optionally stands in a single deck file (returning its content
/// hash so cached validation verdicts avoid re-lowering untouched decks).
fn parse_one_deck(
    stem: String,
    path: &Path,
    is_ids: bool,
    format: FormatId,
    pool: &Pool,
    stock: Option<&Stock>,
    names_cache: &mut Option<Names>,
) -> Result<Option<(DeckEntry, u64)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = fnv1a_64(text.as_bytes());
    let (list, stood) = if is_ids && stock.is_none() {
        (game::list_from_tsv(&text), None)
    } else {
        let res = if is_ids {
            game::resolved(&text)
        } else {
            resolve_text_deck(&text, pool, names_cache)?
        };
        match stock {
            None => (names::list_of(&res), None),
            Some(stock) => {
                let s = stand_in(&res, pool, stock);
                if !s.complete() {
                    return Ok(None);
                }
                (names::list_of(&s.lines), Some(s))
            }
        }
    };
    let want_cmd = usize::from(format == FormatId::Commander);
    if list.commanders.len() != want_cmd {
        return Ok(None);
    }
    Ok(Some((DeckEntry { stem, list, stood }, hash)))
}

/// Scans, resolves, and validates all decks in `cfg`, consulting the sealed
/// per-deck verdict cache so warm runs skip re-linking unchanged decks.
fn load_decks_inner(cfg: &PoolConfig) -> Result<LoadedDecks, String> {
    let pool = share::load_pool()?;
    let mut owned_stock = None;
    let stock = if cfg.standins {
        Some(share::stock(&pool, &mut owned_stock)?)
    } else {
        None
    };
    let all_files = scan_deck_files(&cfg.dir)?;
    let mut names_cache = None;
    let mut candidates = Vec::new();
    let mut skipped = 0usize;
    for (stem, path, is_ids) in all_files {
        if !in_split(&stem, cfg.split, cfg.holdout) {
            continue;
        }
        match parse_one_deck(
            stem,
            &path,
            is_ids,
            cfg.format,
            &pool,
            stock,
            &mut names_cache,
        )? {
            Some(entry) => candidates.push(entry),
            None => skipped += 1,
        }
    }
    let mut verdicts = cache::load(cfg.standins, cfg.format);
    let mut dirty = false;
    let fmt = &FORMATS[cfg.format as usize];
    let want_cmd = usize::from(cfg.format == FormatId::Commander);
    let mut decks = Vec::with_capacity(candidates.len());
    for (entry, hash) in candidates {
        let ok = match verdicts.get(&(entry.stem.clone(), hash)).copied() {
            Some(v) => v,
            None => {
                let v = link::link(&pool, core::slice::from_ref(&entry.list)).is_ok_and(|linked| {
                    linked.commanders.first().map_or(0, Vec::len) == want_cmd
                        && linked.check(0, fmt).is_ok()
                });
                verdicts.insert((entry.stem.clone(), hash), v);
                dirty = true;
                v
            }
        };
        if ok {
            decks.push(entry);
        } else {
            skipped += 1;
        }
    }
    if dirty {
        cache::save(cfg.standins, cfg.format, &verdicts);
    }
    Ok(LoadedDecks {
        pool,
        decks,
        skipped,
    })
}

impl DeckPool {
    /// Loads `link::Pool` (and `standins::Stock` if enabled) once, scans `cfg.dir`,
    /// filters by `cfg.split`, validates decks against `cfg.format`, and requires
    /// at least `cfg.seats` valid decks.
    pub fn load(cfg: PoolConfig) -> Result<DeckPool, String> {
        if cfg.seats != 2 && cfg.seats != N {
            return Err(format!(
                "--deck-pool requires 2 or {N} seats (got {})",
                cfg.seats
            ));
        }
        let key = share::DeckPoolKey::new(
            cfg.dir.clone(),
            cfg.standins,
            cfg.split,
            cfg.holdout,
            cfg.seats,
            cfg.format,
        );
        let (loaded, cached) = share::load_decks(key, || load_decks_inner(&cfg))?;
        let fmt_name = FORMATS[cfg.format as usize].name;
        if !cached {
            eprintln!(
                "pair: deck-pool {}: {} valid {fmt_name} decks ({} skipped) [seats={}, split={}, holdout={:.2}, schedule={}, standins={}]",
                cfg.dir.display(),
                loaded.decks.len(),
                loaded.skipped,
                cfg.seats,
                cfg.split.as_str(),
                cfg.holdout,
                cfg.schedule.as_str(),
                cfg.standins,
            );
        }
        if loaded.decks.len() < cfg.seats {
            return Err(format!(
                "--deck-pool {}: at least {} valid {fmt_name} decks are needed, found {} ({} skipped)",
                cfg.dir.display(),
                cfg.seats,
                loaded.decks.len(),
                loaded.skipped
            ));
        }
        Ok(DeckPool {
            loaded,
            cfg,
            cache: Mutex::new(PodCache::default()),
        })
    }

    /// Number of valid decks in this pool (after split).
    pub fn len(&self) -> usize {
        self.loaded.decks.len()
    }

    /// Whether the pool has zero decks (always `false` after `load`).
    pub fn is_empty(&self) -> bool {
        self.loaded.decks.is_empty()
    }

    /// Number of files in this split skipped as invalid or multi-commander.
    pub fn skipped(&self) -> usize {
        self.loaded.skipped
    }

    /// JSON metadata summary for the result document.
    pub fn meta(&self) -> PoolMeta {
        PoolMeta {
            dir: self.cfg.dir.display().to_string(),
            count: self.loaded.decks.len(),
            skipped: self.loaded.skipped,
            schedule: self.cfg.schedule.as_str(),
            split: self.cfg.split.as_str(),
        }
    }

    /// Deterministic 4 distinct deck indices for `seed`.
    pub fn pod_indices(&self, seed: u64) -> [usize; N] {
        select_pod(
            self.loaded.decks.len(),
            self.cfg.schedule,
            self.cfg.base_seed,
            self.cfg.seeds_per_pod,
            seed,
        )
    }

    /// Deterministic deck indices for `seed` (`self.cfg.seats` entries).
    pub fn pod_indices_for(&self, seed: u64) -> Vec<usize> {
        select_pod_for(
            self.loaded.decks.len(),
            self.cfg.seats,
            self.cfg.schedule,
            self.cfg.base_seed,
            self.cfg.seeds_per_pod,
            seed,
        )
    }

    /// Returns the linked [`Tables`] for `seed`, using the bounded pod cache.
    pub fn for_seed(&self, seed: u64) -> Result<Arc<Tables>, String> {
        let idx = self.pod_indices_for(seed);
        let key: [usize; N] = core::array::from_fn(|k| idx.get(k).copied().unwrap_or(usize::MAX));
        if let Some(hit) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(hit);
        }
        let seats = self.cfg.seats;
        let lists: Vec<List> = idx
            .iter()
            .map(|&i| self.loaded.decks[i].list.clone())
            .collect();
        let linked = link::link(&self.loaded.pool, &lists).map_err(|r| game::refused(&r))?;
        if linked.decks.len() != seats {
            return Err(format!(
                "{} decks linked, {seats} needed",
                linked.decks.len()
            ));
        }
        let decks: [Vec<u16>; N] = core::array::from_fn(|k| linked.decks[k.min(seats - 1)].clone());
        let commanders: [u16; N] = if self.cfg.format == FormatId::Commander {
            core::array::from_fn(|k| linked.commanders[k.min(seats - 1)][0])
        } else {
            [0; N]
        };
        let stems: Vec<String> = idx
            .iter()
            .map(|&i| self.loaded.decks[i].stem.clone())
            .collect();
        let stood_refs: Vec<Option<&StoodIn>> = idx
            .iter()
            .map(|&i| self.loaded.decks[i].stood.as_ref())
            .collect();
        let tables = Arc::new(
            Tables {
                facts: game::facts_of(&linked.book, &game::oracle_ids(&self.loaded.pool, &lists))?,
                book: linked.book,
                decks,
                commanders,
                seats,
                format: self.cfg.format,
                source: Source::Lists(stems),
                standins: Stamp::of(&stood_refs),
                max_turns: u32::MAX,
                count_allocs: false,
            }
            .with_counts(self.cfg.turns, self.cfg.count_allocs),
        );
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::clone(&tables));
        Ok(tables)
    }
}
