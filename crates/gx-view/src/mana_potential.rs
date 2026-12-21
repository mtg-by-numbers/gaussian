//! `gx-view::mana_potential`: cached per-seat potential `Supply` (05 D-IL2).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("Incremental
//! behaviour", D-IL2); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_state::event::emit::{FRESH_WORD, VIEWS};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::mana as unit;
use gx_state::store::d05_cast_resolve::{SeatSupply, seat_supply_at as at};

use crate::derive::{
    self, Buffer, CHARS_OUT, DYN, DeriveError, Parts, Program, Pull, Source, View, ViewId, Work,
};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::ManaPotential;

pub const CELLS: usize = unit::CELLS;
pub const FLEX: usize = 40;
pub const MULTI: usize = 8;
pub const ALTS: usize = 4;

/// `SeatSupply.flags` bits: exact walk (bit 0) and sorcery timing (bit 1).
pub const FLAG_EXACT: u8 = 1 << 0;
pub const FLAG_SORCERY: u8 = 1 << 1;

/// Store facets folded into the memo stamp: all except `TURN`, `TURN_PLAN`, `CONTROL`.
pub const STAMP_FACETS: FacetSet = facet::ALL & !(facet::TURN | facet::TURN_PLAN | facet::CONTROL);

const TURN_BIT: usize = facet::TURN.trailing_zeros() as usize;
const TURN_PLAN_BIT: usize = facet::TURN_PLAN.trailing_zeros() as usize;
const CONTROL_BIT: usize = facet::CONTROL.trailing_zeros() as usize;
const FACET_COUNT: usize = 64 - facet::ALL.leading_zeros() as usize;

const _: () = {
    assert!(FACET_COUNT < 64 && facet::ALL == (1u64 << FACET_COUNT) - 1);
    assert!(facet::TURN.is_power_of_two() && TURN_BIT < FACET_COUNT);
    assert!(facet::TURN_PLAN.is_power_of_two() && TURN_PLAN_BIT < FACET_COUNT);
    assert!(facet::CONTROL.is_power_of_two() && CONTROL_BIT < FACET_COUNT);
    assert!(at::KEY == 0 && at::FLAGS == 4 && at::FLEX_LEN + 1 == at::MULTI_LEN);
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

/// Whether `ce` recorded an unclassified `OTHER` dynamic static condition (CR 611.3a).
#[inline]
pub fn bypass_dyn(v: &View<'_>) -> bool {
    v.view_generation(FRESH_WORD) & DYN != 0
        && crate::ce::dyn_codes(v.ce_orders) & crate::ce::head::dyn_code::OTHER != 0
}

/// Current memo stamp (`sealed` sum of [`STAMP_FACETS`] + [`CHARS_OUT`]), or `0` on bypass.
#[inline]
pub fn stamp(v: &View<'_>) -> u32 {
    if bypass_dyn(v) {
        return 0;
    }
    let Some(gens) = v.generations.first_chunk::<{ 4 * (64 + VIEWS) }>() else {
        return 0;
    };
    let Some(w) = gens.as_chunks::<4>().0.first_chunk::<{ 64 + VIEWS }>() else {
        return 0;
    };
    let Some(facets) = w.first_chunk::<FACET_COUNT>() else {
        return 0;
    };
    let (quads, tail) = facets.as_chunks::<4>();
    let (mut s0, mut s1, mut s2, mut s3) = (0u32, 0u32, 0u32, 0u32);
    for &[a, b, c, d] in quads {
        s0 = s0.wrapping_add(u32::from_le_bytes(a));
        s1 = s1.wrapping_add(u32::from_le_bytes(b));
        s2 = s2.wrapping_add(u32::from_le_bytes(c));
        s3 = s3.wrapping_add(u32::from_le_bytes(d));
    }
    let mut sum = s0.wrapping_add(s1).wrapping_add(s2.wrapping_add(s3));
    for &b in tail {
        sum = sum.wrapping_add(u32::from_le_bytes(b));
    }
    let at_w = |i: usize| w.get(i).map_or(0, |b| u32::from_le_bytes(*b));
    let raw = sum
        .wrapping_sub(at_w(TURN_BIT))
        .wrapping_sub(at_w(TURN_PLAN_BIT))
        .wrapping_sub(at_w(CONTROL_BIT))
        .wrapping_add(at_w(64 + CHARS_OUT));
    derive::sealed(raw)
}

/// Byte offset of `seat`'s [`SeatSupply`] record inside `mana_potential`.
#[inline]
pub const fn offset(n: usize, s: usize, seat: usize) -> usize {
    crate::act_sets::bytes(n, s) + seat * SeatSupply::SIZE
}

/// Read-only slice of `seat`'s 368-byte [`SeatSupply`] record.
#[inline]
pub fn entry<'v>(v: &View<'v>, seat: usize) -> Option<&'v [u8]> {
    let from = (seat < v.n).then_some(offset(v.n, v.s, seat))?;
    v.mana_potential.get(from..from + SeatSupply::SIZE)
}

/// Mutable slice of `seat`'s 368-byte [`SeatSupply`] record.
#[inline]
pub fn entry_mut<'a>(parts: &'a mut Parts<'_>, seat: usize) -> Option<&'a mut [u8]> {
    let from = (seat < parts.n).then_some(offset(parts.n, parts.dr.s, seat))?;
    parts.mana_potential.get_mut(from..from + SeatSupply::SIZE)
}

/// Decoded header of one seat's cached [`SeatSupply`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub key: u32,
    pub flags: u8,
    pub flex_len: u8,
    pub multi_len: u8,
}

/// Reads the header of `seat`'s cached `SeatSupply`.
#[inline]
pub fn header(v: &View<'_>, seat: usize) -> Option<Header> {
    let e = entry(v, seat)?;
    let &[k0, k1, k2, k3, flags, _, _, _] = e.first_chunk::<8>()?;
    let &[flex_len, multi_len] = e.get(at::FLEX_LEN..at::FLEX_LEN + 2)?.first_chunk::<2>()?;
    if usize::from(flex_len) > FLEX || usize::from(multi_len) > MULTI {
        return None;
    }
    Some(Header {
        key: u32::from_le_bytes([k0, k1, k2, k3]),
        flags,
        flex_len,
        multi_len,
    })
}

/// Reads the 12 pool/fixed mana cells from `e` into `out`.
#[inline]
pub fn read_cells(e: &[u8], out: &mut [u32; CELLS]) {
    if let Some(src) = e.get(at::CELLS..at::CELLS + 4 * CELLS) {
        for (dst, chunk) in out.iter_mut().zip(src.as_chunks::<4>().0) {
            *dst = u32::from_le_bytes(*chunk);
        }
    }
}

/// Reads the first `len` flexible buckets from `e`.
#[inline]
pub fn read_flex(
    e: &[u8],
    len: u8,
    keys: &mut [u16; FLEX],
    masks: &mut [u8; FLEX],
    counts: &mut [u8; FLEX],
) {
    let n = usize::from(len).min(FLEX);
    if n != 0 {
        rd_u16(e, at::FLEX_KEYS, keys.get_mut(..n));
        rd_u8(e, at::FLEX_MASKS, masks.get_mut(..n));
        rd_u8(e, at::FLEX_COUNTS, counts.get_mut(..n));
    }
}

/// Mutable destination slices for [`read_multi`].
pub struct MultiOut<'a> {
    pub count: &'a mut [u8; MULTI],
    pub n_alts: &'a mut [u8; MULTI],
    pub alt_key: &'a mut [[u16; ALTS]; MULTI],
    pub alt_amt: &'a mut [[u8; ALTS]; MULTI],
    pub alt_mask: &'a mut [[u8; ALTS]; MULTI],
}

/// Reads the first `len` multi-unit buckets from `e`.
#[inline]
pub fn read_multi(e: &[u8], len: u8, o: MultiOut<'_>) {
    let n = usize::from(len).min(MULTI);
    if n == 0 {
        return;
    }
    let an = ALTS * n;
    rd_u8(e, at::MULTI_COUNT, o.count.get_mut(..n));
    rd_u8(e, at::MULTI_N_ALTS, o.n_alts.get_mut(..n));
    rd_u16(
        e,
        at::MULTI_ALT_KEY,
        o.alt_key.as_flattened_mut().get_mut(..an),
    );
    rd_u8(
        e,
        at::MULTI_ALT_AMT,
        o.alt_amt.as_flattened_mut().get_mut(..an),
    );
    rd_u8(
        e,
        at::MULTI_ALT_MASK,
        o.alt_mask.as_flattened_mut().get_mut(..an),
    );
}

/// Writes a cells-only supply (`flex_len = 0`, `multi_len = 0`) for `seat`.
#[inline]
pub fn write_cells(parts: &mut Parts<'_>, seat: usize, key: u32, flags: u8, cells: &[u32; CELLS]) {
    if key != 0
        && let Some(e) = entry_mut(parts, seat)
    {
        write_head(e, key, flags, (0, 0), cells);
    }
}

/// Read-only view of a `Flex` payload for [`write_full`].
pub struct FlexIn<'a> {
    pub len: u8,
    pub keys: &'a [u16; FLEX],
    pub masks: &'a [u8; FLEX],
    pub counts: &'a [u8; FLEX],
}

/// Read-only view of a `Multi` payload for [`write_full`].
pub struct MultiIn<'a> {
    pub len: u8,
    pub count: &'a [u8; MULTI],
    pub n_alts: &'a [u8; MULTI],
    pub alt_key: &'a [[u16; ALTS]; MULTI],
    pub alt_amt: &'a [[u8; ALTS]; MULTI],
    pub alt_mask: &'a [[u8; ALTS]; MULTI],
}

/// Writes a full supply (`cells`, `flex`, `multi`) for `seat`.
#[inline]
pub fn write_full(
    parts: &mut Parts<'_>,
    seat: usize,
    key: u32,
    flags: u8,
    cells: &[u32; CELLS],
    f: FlexIn<'_>,
    m: MultiIn<'_>,
) {
    let (nf, nm) = (usize::from(f.len), usize::from(m.len));
    if key == 0 || nf > FLEX || nm > MULTI {
        return;
    }
    let Some(e) = entry_mut(parts, seat) else {
        return;
    };
    write_head(e, key, flags, (f.len, m.len), cells);
    if nf != 0 {
        wr_u16(e, at::FLEX_KEYS, f.keys.get(..nf));
        wr_u8(e, at::FLEX_MASKS, f.masks.get(..nf));
        wr_u8(e, at::FLEX_COUNTS, f.counts.get(..nf));
    }
    if nm != 0 {
        let an = ALTS * nm;
        wr_u8(e, at::MULTI_COUNT, m.count.get(..nm));
        wr_u8(e, at::MULTI_N_ALTS, m.n_alts.get(..nm));
        wr_u16(e, at::MULTI_ALT_KEY, m.alt_key.as_flattened().get(..an));
        wr_u8(e, at::MULTI_ALT_AMT, m.alt_amt.as_flattened().get(..an));
        wr_u8(e, at::MULTI_ALT_MASK, m.alt_mask.as_flattened().get(..an));
    }
}

fn write_head(e: &mut [u8], key: u32, flags: u8, (fl, ml): (u8, u8), cells: &[u32; CELLS]) {
    if let Some(h) = e.first_chunk_mut::<8>() {
        let [k0, k1, k2, k3] = key.to_le_bytes();
        *h = [k0, k1, k2, k3, flags, 0, 0, 0];
    }
    wr_u8(e, at::FLEX_LEN, Some(&[fl, ml]));
    if let Some(dst) = e.get_mut(at::CELLS..at::CELLS + 4 * CELLS) {
        for (c, &v) in dst.as_chunks_mut::<4>().0.iter_mut().zip(cells.iter()) {
            *c = v.to_le_bytes();
        }
    }
}

#[inline]
fn rd_u8(src: &[u8], off: usize, dst: Option<&mut [u8]>) {
    if let Some(d) = dst
        && let Some(s) = src.get(off..off + d.len())
    {
        d.copy_from_slice(s);
    }
}

#[inline]
fn wr_u8(dst: &mut [u8], off: usize, src: Option<&[u8]>) {
    if let Some(s) = src
        && let Some(d) = dst.get_mut(off..off + s.len())
    {
        d.copy_from_slice(s);
    }
}

#[inline]
fn rd_u16(src: &[u8], off: usize, dst: Option<&mut [u16]>) {
    if let Some(d) = dst
        && let Some(s) = src.get(off..off + 2 * d.len())
    {
        for (out, c) in d.iter_mut().zip(s.as_chunks::<2>().0) {
            *out = u16::from_le_bytes(*c);
        }
    }
}

#[inline]
fn wr_u16(dst: &mut [u8], off: usize, src: Option<&[u16]>) {
    if let Some(s) = src
        && let Some(d) = dst.get_mut(off..off + 2 * s.len())
    {
        for (c, &v) in d.as_chunks_mut::<2>().0.iter_mut().zip(s.iter()) {
            *c = v.to_le_bytes();
        }
    }
}
