//! `gx-core::control::activate::potential::cache`: per-seat cached `Supply` (05 D-IL2).

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, View};
use gx_view::mana_potential::{self as mp, FLAG_EXACT, FLAG_SORCERY, FlexIn, MultiIn, MultiOut};

use super::{Ctx, GameStore, Met};
use crate::mana::Supply;

/// Returns `(stamp, sorcery_flag)` for `seat`, reusing `Env::listing_memo`
/// when inside a `priority::enumerate` pass for the same seat.
#[inline]
pub(super) fn key_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<(u32, u8)> {
    if cx.env.forage_off {
        return None;
    }
    let (ms, mk, mf) = cx.env.listing_memo;
    if mk != 0 && ms == seat {
        return Some((mk, mf));
    }
    let stamp = mp::stamp(&cx.d.view());
    (stamp != 0).then(|| {
        (
            stamp,
            u8::from(super::super::targets::sorcery_now(cx.g, seat)) * FLAG_SORCERY,
        )
    })
}

#[inline]
fn lookup<'v>(v: &View<'v>, (key, sflag): (u32, u8), seat: u8) -> Option<(mp::Header, &'v [u8])> {
    let h = mp::header(v, usize::from(seat))?;
    (h.key == key && (h.flags & FLAG_SORCERY) == sflag)
        .then(|| mp::entry(v, usize::from(seat)).map(|e| (h, e)))
        .flatten()
}

/// Cells-only cache probe: `Some(true)` on exact cells-only hit, `Some(false)` when
/// cached entry needs the full path, `None` on miss/bypass.
#[inline]
pub(super) fn try_load_cells<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    k: (u32, u8),
    cells: &mut [u32; unit::CELLS],
) -> Option<bool> {
    let v = cx.d.view();
    let (h, e) = lookup(&v, k, seat)?;
    if h.flex_len != 0 || h.multi_len != 0 || h.flags & FLAG_EXACT == 0 {
        return Some(false);
    }
    mp::read_cells(e, cells);
    Some(true)
}

/// Stores an exact plain cells-only walk result for `seat`.
#[inline]
pub(super) fn store_cells<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (key, sflag): (u32, u8),
    cells: &[u32; unit::CELLS],
) {
    let exact = cells.iter().any(|&c| unit::count(c) == 0);
    let flags = sflag | (u8::from(exact) * FLAG_EXACT);
    mp::write_cells(&mut cx.d.parts(), usize::from(seat), key, flags, cells);
}

/// Loads `seat`'s cached `SeatSupply` into `s`, returning `Some(exact)` on hit.
#[inline]
pub(super) fn try_load_supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    k: (u32, u8),
    s: &mut Supply,
    met: Option<&mut Met>,
) -> Option<bool> {
    let v = cx.d.view();
    let (h, e) = lookup(&v, k, seat)?;
    mp::read_cells(e, &mut s.cells);
    s.flex.len = h.flex_len;
    if h.flex_len != 0 {
        let f = &mut s.flex;
        mp::read_flex(e, h.flex_len, &mut f.keys, &mut f.masks, &mut f.counts);
    }
    s.multi.len = h.multi_len;
    if h.multi_len != 0 {
        let m = &mut s.multi;
        let out = MultiOut {
            count: &mut m.count,
            n_alts: &mut m.n_alts,
            alt_key: &mut m.alt_key,
            alt_amt: &mut m.alt_amt,
            alt_mask: &mut m.alt_mask,
        };
        mp::read_multi(e, h.multi_len, out);
    }
    s.coupled.len = 0;
    if let Some(m) = met {
        m.note_plain();
    }
    Some(h.flags & FLAG_EXACT != 0)
}

/// Stores `s` when lossless (`coupled.len == 0`) and `met` is plain.
#[inline]
pub(super) fn store_supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (key, sflag): (u32, u8),
    s: &Supply,
    met: &Met,
    exact: bool,
) {
    if s.coupled.len != 0 || !met.is_plain() {
        return;
    }
    let flags = sflag | (u8::from(exact) * FLAG_EXACT);
    let mut parts = cx.d.parts();
    if s.flex.len == 0 && s.multi.len == 0 {
        mp::write_cells(&mut parts, usize::from(seat), key, flags, &s.cells);
        return;
    }
    let (f, m) = (&s.flex, &s.multi);
    let fi = FlexIn {
        len: f.len,
        keys: &f.keys,
        masks: &f.masks,
        counts: &f.counts,
    };
    let mi = MultiIn {
        len: m.len,
        count: &m.count,
        n_alts: &m.n_alts,
        alt_key: &m.alt_key,
        alt_amt: &m.alt_amt,
        alt_mask: &m.alt_mask,
    };
    mp::write_full(&mut parts, usize::from(seat), key, flags, &s.cells, fi, mi);
}
