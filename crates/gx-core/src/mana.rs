//! `gx-core::mana`: mana pool, payment, restrictions.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A pool is 12 unit cells per seat (gx-state `event::mana`). Payment here
//! is exact for pools whose units each have one type: coloured pips take
//! units of their type, `{S}` pips snow units, generic pips any unit with
//! the generic attribute, in that order (CR 601.2h, 107.4h, 106.6). A unit
//! of restriction class c pays only when bit c of the cost's admitted mask
//! is set (class 0, unrestricted, always). `mana_potential` and Hall's test
//! (05 "Payable") replace this direct scan once the view is built.

use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};

/// A seat's pool cells (zero for a seat past the layout).
pub fn pool<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> [u32; mana::CELLS] {
    let mut out = [0u32; mana::CELLS];
    if let Some(s) = g.regions().seats.get(seat as usize) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = mana::cell(&s.mana_pool, i);
        }
    }
    out
}

fn admits(admit: u64, key: u16) -> bool {
    let c = mana::class(key);
    c == 0 || (c < 64 && admit & (1 << c) != 0)
}

/// Units to spend from each cell to pay `pips`, or None when the pool
/// cannot pay them (CR 601.2g, 601.2h).
pub fn plan(cells: &[u32; mana::CELLS], pips: &Pips, admit: u64) -> Option<[u16; mana::CELLS]> {
    let mut left = [0u16; mana::CELLS];
    for (l, c) in left.iter_mut().zip(cells) {
        if admits(admit, mana::key_of(*c)) {
            *l = mana::count(*c);
        }
    }
    let mut take = [0u16; mana::CELLS];
    // Spends up to `need` units that `ok` accepts; returns the units unmet.
    let mut draw = |need: u16, ok: &dyn Fn(u16) -> bool, take: &mut [u16; mana::CELLS]| {
        let mut need = need;
        for ((l, t), c) in left.iter_mut().zip(take.iter_mut()).zip(cells) {
            if need == 0 {
                break;
            }
            if ok(mana::key_of(*c)) {
                let n = need.min(*l);
                *l -= n;
                *t += n;
                need -= n;
            }
        }
        need
    };
    for (ty, &n) in pips.iter().enumerate().take(mana::TYPES) {
        if draw(n.into(), &|k| mana::ty(k) as usize == ty, &mut take) != 0 {
            return None;
        }
    }
    let snow = pips.get(SNOW).copied().unwrap_or(0);
    if draw(snow.into(), &|k| mana::attr(k) & mana::SNOW != 0, &mut take) != 0 {
        return None;
    }
    // Generic pips spend colourless units first, then coloured ones, so a
    // canonical payment keeps the coloured mana a later cost may need
    // (CR 601.2h; a stand-in until `mana_potential` and Hall's test exist).
    let generic = pips.get(GENERIC).copied().unwrap_or(0);
    let pays = |k: u16| mana::attr(k) & mana::GENERIC != 0;
    let colourless = (mana::TYPES - 1) as u8;
    let rest = draw(
        generic.into(),
        &|k| pays(k) && mana::ty(k) == colourless,
        &mut take,
    );
    if draw(rest, &pays, &mut take) != 0 {
        return None;
    }
    Some(take)
}

/// Adds `n` units of `key` to `seat`'s pool (CR 106.4): one `AddMana`.
pub fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    key: u16,
    n: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::AddMana, b)
        .with_seat(seat)
        .with_c(mana::word(key, n));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Pays `pips` from `seat`'s pool: one `SpendMana` per cell used, in one
/// batch (CR 601.2h). `Ok(false)` and nothing written when it cannot pay.
pub fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
    admit: u64,
) -> Result<bool, StepError> {
    let cells = pool(cx.g, seat);
    let Some(take) = plan(&cells, pips, admit) else {
        return Ok(false);
    };
    let b = cx.batch()?;
    for (c, &t) in cells.iter().zip(&take) {
        let mut t = t;
        while t > 0 {
            let n = t.min(255);
            let ev = Event::new(K::SpendMana, b)
                .with_seat(seat)
                .with_c(mana::word(mana::key_of(*c), n as u8));
            cx.emit_with(&ev, &[])?;
            t -= n;
        }
    }
    Ok(true)
}

/// Adds mana word `w` to a copy of a pool's cells (the `AddMana` fold's
/// rule: the cell of its key, else the first empty cell; a 13th key or a
/// word of no type is dropped, as a listing must not stall).
pub fn merge(cells: &mut [u32; mana::CELLS], w: u32) {
    let key = mana::key_of(w);
    let n = (w >> 16) & 0xff;
    if n == 0 || mana::ty(key) == mana::NO_TYPE {
        return;
    }
    let at = cells
        .iter()
        .position(|&c| mana::count(c) > 0 && mana::key_of(c) == key)
        .or_else(|| cells.iter().position(|&c| mana::count(c) == 0));
    if let Some(c) = at.and_then(|i| cells.get_mut(i)) {
        let total = u32::from(mana::count(*c)).saturating_add(n).min(0xffff);
        *c = u32::from(key) | total << 16;
    }
}
