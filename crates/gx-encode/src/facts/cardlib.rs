//! Frozen per-card vector library (`GXCL` v1), swapped read-only without
//! retraining a `FRONT_CARDLIB` net.

use std::path::Path;
use std::sync::{Arc, Once, OnceLock};

/// Frozen card-library vector width (`u7` bytes per card face, `0..=127`).
pub const CARDLIB_DIM: usize = 64;

/// Header magic for a frozen card-library table (`GXCL` v1).
const CARDLIB_MAGIC: &[u8; 4] = b"GXCL";
/// Header byte size: magic(4) + ver(4) + dim(4) + count(4) + basis_hash(8).
const CARDLIB_HEADER_LEN: usize = 24;

/// A frozen, sorted table mapping 31-bit [`super::card_key`]s to `u7` card
/// vectors (`GXCL` v1), shared read-only across games and swapped without
/// retraining.
#[derive(Clone, Debug)]
pub struct CardLib {
    basis_hash: u64,
    entries: Vec<(i32, [u8; CARDLIB_DIM])>,
}

impl CardLib {
    /// Parses a `GXCL` v1 binary table. Refuses bad headers, mismatched lengths,
    /// non-increasing keys, or vector lanes outside `0..=127`.
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < CARDLIB_HEADER_LEN || &bytes[0..4] != CARDLIB_MAGIC {
            return Err("cardlib: missing GXCL header");
        }
        let ver = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let dim = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let count = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let basis_hash = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let stride = 4 + CARDLIB_DIM;
        let expected = count
            .checked_mul(stride)
            .and_then(|n| n.checked_add(CARDLIB_HEADER_LEN))
            .ok_or("cardlib: size overflow")?;
        if ver != 1 || dim as usize != CARDLIB_DIM || bytes.len() != expected {
            return Err("cardlib: unsupported version, dim, or length");
        }
        let mut entries = Vec::with_capacity(count);
        let mut prev_key = 0i32;
        for i in 0..count {
            let pos = CARDLIB_HEADER_LEN + i * stride;
            let ck = i32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
            if ck <= prev_key {
                return Err("cardlib: keys must be strictly increasing and positive");
            }
            prev_key = ck;
            let mut v = [0u8; CARDLIB_DIM];
            v.copy_from_slice(&bytes[pos + 4..pos + stride]);
            if v.iter().any(|&b| b > 127) {
                return Err("cardlib: vector lane out of 0..=127");
            }
            entries.push((ck, v));
        }
        Ok(CardLib {
            basis_hash,
            entries,
        })
    }

    /// Loads and validates a `GXCL` v1 binary table from `path`.
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The basis fingerprint stored in the file header.
    #[inline]
    pub fn basis_hash(&self) -> u64 {
        self.basis_hash
    }

    /// Number of cards stored in this library.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the library holds zero cards.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up `key`'s `u7` vector in `O(log N)` time.
    #[inline]
    pub fn lookup(&self, key: i32) -> Option<&[u8; CARDLIB_DIM]> {
        self.entries
            .binary_search_by_key(&key, |&(k, _)| k)
            .ok()
            .map(|i| &self.entries[i].1)
    }
}

#[derive(Clone, Debug)]
pub(super) enum CardLibRef {
    Static(&'static CardLib),
    Shared(Arc<CardLib>),
}

impl CardLibRef {
    #[inline]
    pub(super) fn lookup(&self, key: i32) -> Option<&[u8; CARDLIB_DIM]> {
        match self {
            CardLibRef::Static(lib) => lib.lookup(key),
            CardLibRef::Shared(lib) => lib.lookup(key),
        }
    }
}

/// Loads and caches the frozen `GXCL` v1 library named by `GX_CARDLIB`, if set.
/// Returns `Ok(None)` when `GX_CARDLIB` is unset or empty, and `Err` when set
/// to an unreadable or malformed file.
pub fn global_cardlib_checked() -> Result<Option<&'static CardLib>, String> {
    static LIB: OnceLock<Result<Option<CardLib>, String>> = OnceLock::new();
    match LIB.get_or_init(|| {
        let Some(path) = std::env::var_os("GX_CARDLIB") else {
            return Ok(None);
        };
        if path.is_empty() {
            return Ok(None);
        }
        CardLib::load_file(Path::new(&path))
            .map(Some)
            .map_err(|e| format!("GX_CARDLIB {e}"))
    }) {
        Ok(opt) => Ok(opt.as_ref()),
        Err(e) => Err(e.clone()),
    }
}

pub(super) fn global_cardlib() -> Option<&'static CardLib> {
    match global_cardlib_checked() {
        Ok(opt) => opt,
        Err(e) => {
            static WARNED: Once = Once::new();
            WARNED.call_once(|| eprintln!("gx-encode: {e}"));
            None
        }
    }
}

impl super::CardFacts {
    pub(super) fn attach_keys(
        mut self,
        keys: &[i32],
        allow_zero: bool,
    ) -> Result<super::CardFacts, &'static str> {
        if keys.len() != usize::from(self.cards()) {
            return Err("card keys: not one for each card of the program");
        }
        let min_key = if allow_zero { 0 } else { 1 };
        if keys.iter().any(|&k| k < min_key) {
            return Err(if allow_zero {
                "card keys: a negative key"
            } else {
                "card keys: a key below 1"
            });
        }
        self.keys = core::iter::once(0).chain(keys.iter().copied()).collect();
        self.key_index = keys
            .iter()
            .enumerate()
            .filter_map(|(i, &k)| (k > 0).then_some((k, (i + 1) as u16)))
            .collect();
        self.key_index.sort_unstable();
        if self.key_index.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err("card keys: duplicate positive key");
        }
        if let Some(lib) = global_cardlib() {
            self = self.with_cardlib(lib);
            self.cardlib_table = Some(CardLibRef::Static(lib));
        }
        Ok(self)
    }

    /// Like [`Self::with_keys`], allowing `0` for cards with no Oracle id
    /// (tokens, stubs, unknown cards). `0` entries are excluded from the
    /// reverse key index; positive keys must still be unique.
    pub fn with_keys_sparse(self, keys: &[i32]) -> Result<super::CardFacts, &'static str> {
        self.attach_keys(keys, true)
    }

    /// Merges multiple keyed [`super::CardFacts`] tables (for example, chunks
    /// compiled separately under `Program`'s `ID_SPACE` cap) into one table,
    /// deduplicating by positive [`super::card_key`] and skipping key `0`.
    pub fn merge(parts: &[super::CardFacts]) -> Result<super::CardFacts, &'static str> {
        let mut rows = Vec::new();
        let mut index = vec![0u32, 0u32];
        let mut keys = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for part in parts {
            for card in 1..=part.cards() {
                let k = part.key(card);
                if k <= 0 || !seen.insert(k) {
                    continue;
                }
                if keys.len() >= usize::from(u16::MAX) {
                    return Err("card facts: merged table exceeds u16::MAX cards");
                }
                let mut face = 0u8;
                while face < u8::MAX
                    && let Some(f) = part.get(card, face)
                {
                    rows.push(*f);
                    face += 1;
                }
                index.push(rows.len() as u32);
                keys.push(k);
            }
        }
        let base = super::CardFacts {
            rows,
            index,
            // A routine is one program's number: a table of several programs has none.
            given: Vec::new(),
            keys: Vec::new(),
            key_index: Vec::new(),
            cardlib: Vec::new(),
            cardlib_table: None,
            cardlib_hash: 0,
        };
        if keys.is_empty() {
            return Ok(base);
        }
        base.with_keys_sparse(&keys)
    }

    /// Resolves a `rows/4` [`super::card_key`] to its program card id in
    /// `O(log N)` time, or `None` when `key <= 0`, unkeyed, or absent.
    #[inline]
    pub fn card_id_by_key(&self, key: i32) -> Option<u16> {
        if key <= 0 || self.key_index.is_empty() {
            return None;
        }
        self.key_index
            .binary_search_by_key(&key, |&(k, _)| k)
            .ok()
            .map(|i| self.key_index[i].1)
    }

    /// The facts of face `face` of the card identified by `rows/4`
    /// [`super::card_key`] `key` in `O(log N)` time, or `None` when absent.
    #[inline]
    pub fn get_by_key(&self, key: i32, face: u8) -> Option<&super::FaceFacts> {
        self.get(self.card_id_by_key(key)?, face)
    }

    /// Builds a key-only [`super::CardFacts`] backed solely by `lib` (no
    /// compiled [`super::FaceFacts`]), for `rows/4` corpora when only a frozen
    /// `GXCL` library is available.
    pub fn from_cardlib(lib: Arc<CardLib>) -> super::CardFacts {
        let cardlib_hash = lib.basis_hash();
        super::CardFacts {
            rows: Vec::new(),
            index: vec![0, 0],
            given: Vec::new(),
            keys: Vec::new(),
            key_index: Vec::new(),
            cardlib: Vec::new(),
            cardlib_table: Some(CardLibRef::Shared(lib)),
            cardlib_hash,
        }
    }

    /// Populates each keyed card's frozen 64-byte library vector from `lib`.
    /// Cards without a matching entry receive zeros; requires [`super::CardFacts::with_keys`].
    pub fn with_cardlib(mut self, lib: &CardLib) -> super::CardFacts {
        self.cardlib = self
            .keys
            .iter()
            .map(|&k| {
                if k > 0 {
                    lib.lookup(k).copied().unwrap_or([0u8; CARDLIB_DIM])
                } else {
                    [0u8; CARDLIB_DIM]
                }
            })
            .collect();
        self.cardlib_table = None;
        self.cardlib_hash = lib.basis_hash();
        self
    }

    /// Like [`Self::with_cardlib`], also retaining a zero-copy shared reference
    /// to `lib` so [`Self::card_vec_by_key`] resolves keys outside this table's
    /// compiled program.
    pub fn with_cardlib_shared(mut self, lib: Arc<CardLib>) -> super::CardFacts {
        self = self.with_cardlib(&lib);
        self.cardlib_table = Some(CardLibRef::Shared(lib));
        self
    }

    /// Like [`Self::with_cardlib_shared`] for a `'static` [`CardLib`] (such as
    /// [`global_cardlib_checked`]).
    pub fn with_cardlib_static(mut self, lib: &'static CardLib) -> super::CardFacts {
        self = self.with_cardlib(lib);
        self.cardlib_table = Some(CardLibRef::Static(lib));
        self
    }

    /// Strips any attached frozen [`CardLib`] vectors and hash (e.g. for 72D
    /// non-cardlib training runs when `GX_CARDLIB` is set in the environment).
    pub fn without_cardlib(mut self) -> super::CardFacts {
        self.cardlib.clear();
        self.cardlib_table = None;
        self.cardlib_hash = 0;
        self
    }

    /// Card `card`'s frozen 64D library vector, or `None` when absent.
    #[inline]
    pub fn card_vec(&self, card: u16) -> Option<&[u8; CARDLIB_DIM]> {
        self.cardlib.get(usize::from(card))
    }

    /// Resolves a `rows/4` [`super::card_key`]'s frozen 64D library vector in
    /// `O(log N)` time, checking this table's keyed cards first and falling
    /// back to any attached shared/global [`CardLib`].
    #[inline]
    pub fn card_vec_by_key(&self, key: i32) -> Option<&[u8; CARDLIB_DIM]> {
        if key <= 0 {
            return None;
        }
        if let Some(card) = self.card_id_by_key(key)
            && let Some(v) = self.card_vec(card)
        {
            return Some(v);
        }
        self.cardlib_table.as_ref().and_then(|lib| lib.lookup(key))
    }

    /// The loaded frozen card-library basis hash (`0` when absent).
    #[inline]
    pub fn cardlib_hash(&self) -> u64 {
        self.cardlib_hash
    }
}
