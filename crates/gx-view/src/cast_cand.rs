//! `gx-view::cast_cand`: per-seat priority listing memo (05 D-IL1).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("Incremental
//! behaviour", D-IL1); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_state::store::d05_cast_resolve::{ListingMemo, listing_memo_at as at};

use crate::derive::{self, Buffer, DeriveError, Parts, Program, Pull, Source, View, ViewId, Work};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::CastCand;

/// Maximum legal action codes stored in one seat's [`ListingMemo`] (`636`).
pub const MAX_CODES: usize = (ListingMemo::SIZE - at::CODES) / 4;

/// `ListingMemo.flags` bits: sorcery timing, combat attackers active, step-exact guard.
pub const FLAG_SORCERY: u8 = 1 << 0;
pub const FLAG_COMBAT_DECLARED: u8 = 1 << 1;
pub const FLAG_STEP_EXACT: u8 = 1 << 2;

const MATCH_FLAGS: u8 = FLAG_SORCERY | FLAG_COMBAT_DECLARED;
const CURSOR_AT: usize = at::FLAGS + 1;
const STEP_NO_AT: usize = at::N_ACT + 2;

const _: () = {
    assert!(MAX_CODES == 636 && at::KEY == 0 && at::FLAGS == 4 && CURSOR_AT == 5);
    assert!(at::N_MANA == 6 && at::N_CAST == 8 && at::N_ACT == 10 && STEP_NO_AT == 12);
    assert!(at::CODES == 16);
};

/// Pulls the view current; reports [`DeriveError::NotBuilt`] (lazy per-seat cache).
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}

/// Lookup and store key for one seat's priority listing memo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub stamp: u32,
    pub flags: u8,
    pub cursor: u8,
    pub step_no: u8,
}

/// Read-only slice of `seat`'s 2,560-byte [`ListingMemo`] record.
#[inline]
pub fn entry<'v>(v: &View<'v>, seat: usize) -> Option<&'v [u8]> {
    let from = (seat < v.n).then_some(seat * ListingMemo::SIZE)?;
    v.cast_cand.get(from..from + ListingMemo::SIZE)
}

/// Mutable slice of `seat`'s 2,560-byte [`ListingMemo`] record.
#[inline]
pub fn entry_mut<'a>(parts: &'a mut Parts<'_>, seat: usize) -> Option<&'a mut [u8]> {
    let from = (seat < parts.n).then_some(seat * ListingMemo::SIZE)?;
    parts.cast_cand.get_mut(from..from + ListingMemo::SIZE)
}

/// Returns `(codes_bytes, total_codes)` when `seat`'s memo hits `k`.
#[inline]
pub fn hit<'v>(v: &View<'v>, seat: usize, k: Key) -> Option<(&'v [u8], usize)> {
    let e = (k.stamp != 0).then(|| entry(v, seat))??;
    let &[
        k0,
        k1,
        k2,
        k3,
        flags,
        cursor,
        m0,
        m1,
        c0,
        c1,
        a0,
        a1,
        step_no,
        _,
        _,
        _,
    ] = e.first_chunk::<16>()?;
    if u32::from_le_bytes([k0, k1, k2, k3]) != k.stamp {
        return None;
    }
    if (flags & MATCH_FLAGS) != (k.flags & MATCH_FLAGS) {
        return None;
    }
    if flags & FLAG_STEP_EXACT != 0 && (cursor != k.cursor || step_no != k.step_no) {
        return None;
    }
    let total = usize::from(u16::from_le_bytes([m0, m1]))
        + usize::from(u16::from_le_bytes([c0, c1]))
        + usize::from(u16::from_le_bytes([a0, a1]));
    (total <= MAX_CODES)
        .then(|| e.get(at::CODES..at::CODES + 4 * total).map(|b| (b, total)))
        .flatten()
}

/// Emits up to `total` cached action codes from `codes_bytes`, stopping when `push` returns `false`.
#[inline]
pub fn emit_codes(codes_bytes: &[u8], total: usize, mut push: impl FnMut(u32) -> bool) {
    let codes = codes_bytes.as_chunks::<4>().0;
    for chunk in codes.get(..total).unwrap_or(codes) {
        if !push(u32::from_le_bytes(*chunk)) {
            break;
        }
    }
}

/// Stores `codes` and segment counts `(n_mana, n_cast, n_act)` into `seat`'s memo.
#[inline]
pub fn store(
    parts: &mut Parts<'_>,
    seat: usize,
    k: Key,
    step_exact: bool,
    (nm, nc, na): (u16, u16, u16),
    codes: &[u32],
) {
    let total = usize::from(nm) + usize::from(nc) + usize::from(na);
    if k.stamp == 0 || total != codes.len() || total > MAX_CODES {
        return;
    }
    let Some(e) = entry_mut(parts, seat) else {
        return;
    };
    let flags = (k.flags & MATCH_FLAGS) | (u8::from(step_exact) * FLAG_STEP_EXACT);
    if let Some(h) = e.first_chunk_mut::<16>() {
        let [k0, k1, k2, k3] = k.stamp.to_le_bytes();
        let [m0, m1] = nm.to_le_bytes();
        let [c0, c1] = nc.to_le_bytes();
        let [a0, a1] = na.to_le_bytes();
        *h = [
            k0, k1, k2, k3, flags, k.cursor, m0, m1, c0, c1, a0, a1, k.step_no, 0, 0, 0,
        ];
    }
    if let Some(dst) = e.get_mut(at::CODES..at::CODES + 4 * total) {
        for (chunk, &code) in dst.as_chunks_mut::<4>().0.iter_mut().zip(codes.iter()) {
            *chunk = code.to_le_bytes();
        }
    }
}
