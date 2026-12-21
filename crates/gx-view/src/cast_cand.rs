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
    assert!(MAX_CODES == 636 && CURSOR_AT < at::N_MANA && STEP_NO_AT < at::CODES);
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

#[inline]
fn get_u16(e: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(e.get(off..off + 2)?.try_into().ok()?))
}

#[inline]
fn put(e: &mut [u8], off: usize, src: &[u8]) {
    if let Some(d) = e.get_mut(off..off + src.len()) {
        d.copy_from_slice(src);
    }
}

/// Returns `(codes_bytes, total_codes)` when `seat`'s memo hits `k`.
#[inline]
pub fn hit<'v>(v: &View<'v>, seat: usize, k: Key) -> Option<(&'v [u8], usize)> {
    let e = (k.stamp != 0).then(|| entry(v, seat))??;
    if u32::from_le_bytes(e.get(at::KEY..at::KEY + 4)?.try_into().ok()?) != k.stamp {
        return None;
    }
    let flags = *e.get(at::FLAGS)?;
    if (flags & MATCH_FLAGS) != (k.flags & MATCH_FLAGS) {
        return None;
    }
    if flags & FLAG_STEP_EXACT != 0
        && (*e.get(CURSOR_AT)? != k.cursor || *e.get(STEP_NO_AT)? != k.step_no)
    {
        return None;
    }
    let total = usize::from(get_u16(e, at::N_MANA)?)
        + usize::from(get_u16(e, at::N_CAST)?)
        + usize::from(get_u16(e, at::N_ACT)?);
    (total <= MAX_CODES)
        .then(|| e.get(at::CODES..at::CODES + 4 * total).map(|b| (b, total)))
        .flatten()
}

/// Emits up to `total` cached action codes from `codes_bytes`, stopping when `push` returns `false`.
#[inline]
pub fn emit_codes(codes_bytes: &[u8], total: usize, mut push: impl FnMut(u32) -> bool) {
    for chunk in codes_bytes.as_chunks::<4>().0.iter().take(total) {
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
    put(e, at::KEY, &k.stamp.to_le_bytes());
    put(e, at::FLAGS, &[flags, k.cursor]);
    put(e, at::N_MANA, &nm.to_le_bytes());
    put(e, at::N_CAST, &nc.to_le_bytes());
    put(e, at::N_ACT, &na.to_le_bytes());
    put(e, STEP_NO_AT, &[k.step_no]);
    if let Some(dst) = e.get_mut(at::CODES..at::CODES + 4 * total) {
        for (chunk, &code) in dst.as_chunks_mut::<4>().0.iter_mut().zip(codes.iter()) {
            *chunk = code.to_le_bytes();
        }
    }
}
