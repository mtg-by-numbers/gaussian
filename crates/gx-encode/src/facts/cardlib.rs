//! Frozen per-card vector library (`GXCL` v1), swapped read-only without
//! retraining a `FRONT_CARDLIB` net.

use std::sync::OnceLock;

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

pub(super) fn global_cardlib() -> Option<&'static CardLib> {
    static LIB: OnceLock<Option<CardLib>> = OnceLock::new();
    LIB.get_or_init(|| {
        let path = std::env::var_os("GX_CARDLIB")?;
        let bytes = std::fs::read(path).ok()?;
        CardLib::parse(&bytes).ok()
    })
    .as_ref()
}

impl super::CardFacts {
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
        self.cardlib_hash = lib.basis_hash();
        self
    }

    /// Card `card`'s frozen 64D library vector, or `None` when absent.
    #[inline]
    pub fn card_vec(&self, card: u16) -> Option<&[u8; CARDLIB_DIM]> {
        self.cardlib.get(usize::from(card))
    }

    /// The loaded frozen card-library basis hash (`0` when absent).
    #[inline]
    pub fn cardlib_hash(&self) -> u64 {
        self.cardlib_hash
    }
}
