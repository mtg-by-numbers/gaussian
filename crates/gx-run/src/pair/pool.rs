//! 4-seat Commander deck pool (`pair --deck-pool DIR`): loads a directory of
//! `*.ids.tsv` deck lists once per process, splits deterministically into
//! `all` / `train` / `eval` by FNV-1a stem hash, validates single-commander
//! legality (with optional stand-ins), and links 4-deck pods on demand with a
//! bounded cache (`docs/hld/00-overview.md`).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names;
use gx_bench::real_cmdr::stamp::Stamp;
use gx_bench::real_cmdr::standins::{Stock, StoodIn, stand_in};
use gx_prog::format::{FORMATS, FormatId};

use super::game::{self, N, Source, Tables};
use super::json::PoolMeta;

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

/// Pool of validated single-commander decks linked on demand into 4-seat pods.
pub struct DeckPool {
    pool: Pool,
    decks: Vec<DeckEntry>,
    skipped: usize,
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

/// Scans `dir` for `*.ids.tsv` files, sorted lexicographically by stem.
fn scan_ids_tsv(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".ids.tsv") else {
            continue;
        };
        found.push((stem.to_owned(), path));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

/// Resolves, optionally stands in, and validates a single deck file.
/// Returns `Ok(Some(entry))` if valid single-commander, `Ok(None)` if skipped.
fn load_one_deck(
    stem: String,
    path: &Path,
    pool: &Pool,
    stock: Option<&Stock>,
) -> Result<Option<DeckEntry>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (list, stood) = match stock {
        None => (game::list_from_tsv(&text), None),
        Some(stock) => {
            let s = stand_in(&game::resolved(&text), pool, stock);
            if !s.complete() {
                return Ok(None);
            }
            (names::list_of(&s.lines), Some(s))
        }
    };
    if list.commanders.len() != 1 {
        return Ok(None);
    }
    let Ok(linked) = link::link(pool, core::slice::from_ref(&list)) else {
        return Ok(None);
    };
    if !linked.commanders.first().is_some_and(|c| c.len() == 1) {
        return Ok(None);
    }
    let format = &FORMATS[FormatId::Commander as usize];
    if linked.check(0, format).is_err() {
        return Ok(None);
    }
    Ok(Some(DeckEntry { stem, list, stood }))
}

impl DeckPool {
    /// Loads `link::Pool` (and `standins::Stock` if enabled) once, scans `cfg.dir`,
    /// filters by `cfg.split`, validates single-commander decks, and requires at
    /// least 4 valid decks.
    pub fn load(cfg: PoolConfig) -> Result<DeckPool, String> {
        let pool = Pool::load().map_err(|m| game::missing(&m))?;
        let stock = if cfg.standins {
            Some(Stock::load(&pool).map_err(|m| game::missing(&m))?)
        } else {
            None
        };
        let all_files = scan_ids_tsv(&cfg.dir)?;
        let mut decks = Vec::new();
        let mut skipped = 0usize;
        for (stem, path) in all_files {
            if !in_split(&stem, cfg.split, cfg.holdout) {
                continue;
            }
            match load_one_deck(stem, &path, &pool, stock.as_ref())? {
                Some(entry) => decks.push(entry),
                None => skipped += 1,
            }
        }
        eprintln!(
            "pair: deck-pool {}: {} valid decks ({} skipped) [split={}, holdout={:.2}, schedule={}, standins={}]",
            cfg.dir.display(),
            decks.len(),
            skipped,
            cfg.split.as_str(),
            cfg.holdout,
            cfg.schedule.as_str(),
            cfg.standins,
        );
        if decks.len() < N {
            return Err(format!(
                "--deck-pool {}: at least {N} valid single-commander decks are needed, found {} ({} skipped)",
                cfg.dir.display(),
                decks.len(),
                skipped
            ));
        }
        Ok(DeckPool {
            pool,
            decks,
            skipped,
            cfg,
            cache: Mutex::new(PodCache::default()),
        })
    }

    /// Number of valid decks in this pool (after split).
    pub fn len(&self) -> usize {
        self.decks.len()
    }

    /// Whether the pool has zero decks (always `false` after `load`).
    pub fn is_empty(&self) -> bool {
        self.decks.is_empty()
    }

    /// Number of files in this split skipped as invalid or multi-commander.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// JSON metadata summary for the result document.
    pub fn meta(&self) -> PoolMeta {
        PoolMeta {
            dir: self.cfg.dir.display().to_string(),
            count: self.decks.len(),
            skipped: self.skipped,
            schedule: self.cfg.schedule.as_str(),
            split: self.cfg.split.as_str(),
        }
    }

    /// Deterministic 4 distinct deck indices for `seed`.
    pub fn pod_indices(&self, seed: u64) -> [usize; N] {
        select_pod(
            self.decks.len(),
            self.cfg.schedule,
            self.cfg.base_seed,
            self.cfg.seeds_per_pod,
            seed,
        )
    }

    /// Returns the linked 4-deck [`Tables`] for `seed`, using the bounded pod cache.
    pub fn for_seed(&self, seed: u64) -> Result<Arc<Tables>, String> {
        let idx = self.pod_indices(seed);
        if let Some(hit) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&idx)
        {
            return Ok(hit);
        }
        let lists: Vec<List> = idx.iter().map(|&i| self.decks[i].list.clone()).collect();
        let linked = link::link(&self.pool, &lists).map_err(|r| game::refused(&r))?;
        if linked.decks.len() != N {
            return Err(format!("{} decks linked, {N} needed", linked.decks.len()));
        }
        let decks: [Vec<u16>; N] = core::array::from_fn(|k| linked.decks[k].clone());
        let commanders: [u16; N] = core::array::from_fn(|k| linked.commanders[k][0]);
        let stems: Vec<String> = idx.iter().map(|&i| self.decks[i].stem.clone()).collect();
        let stood_refs: Vec<Option<&StoodIn>> =
            idx.iter().map(|&i| self.decks[i].stood.as_ref()).collect();
        let tables = Arc::new(
            Tables {
                facts: game::facts_of(&linked.book, &game::oracle_ids(&self.pool, &lists))?,
                book: linked.book,
                decks,
                commanders,
                seats: N,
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
            .insert(idx, Arc::clone(&tables));
        Ok(tables)
    }
}
