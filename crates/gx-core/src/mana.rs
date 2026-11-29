//! `gx-core::mana`: mana pool, payment, restrictions.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A pool is 12 unit cells per seat (gx-state `event::mana`). Payment is an
//! exact matching ([`plan`]): coloured pips take units of their type, `{S}`
//! pips snow units, generic pips any unit with the generic attribute (CR
//! 601.2h, 107.4h, 106.6). A unit of restriction class c pays only when bit
//! c of the cost's admitted mask is set (class 0, unrestricted, always).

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

/// Demand groups of a payment: one per mana type (coloured and colourless
/// pips), then `{S}`, then generic.
const GROUPS: usize = mana::TYPES + 2;
const G_SNOW: usize = mana::TYPES;
const G_GENERIC: usize = mana::TYPES + 1;
/// No cell (a path's start).
const START: u8 = u8::MAX;

/// Whether a unit of `key` can pay a pip of group `g`.
fn accepts(g: usize, key: u16) -> bool {
    match g {
        G_SNOW => mana::attr(key) & mana::SNOW != 0,
        G_GENERIC => mana::attr(key) & mana::GENERIC != 0,
        _ => mana::ty(key) as usize == g,
    }
}

/// A payment being built: units left per cell and units each group takes
/// from each cell. Fixed arrays, no allocation (D2).
struct Match {
    keys: [u16; mana::CELLS],
    left: [u16; mana::CELLS],
    take: [[u16; mana::CELLS]; GROUPS],
}

/// A breadth-first search's state over the cells (one augmenting path).
struct Search {
    prev: [(u8, u8); mana::CELLS],
    seen: [bool; mana::CELLS],
    queue: [u8; mana::CELLS],
    tail: usize,
}

impl Search {
    /// Marks cell `c`, reached by group `h` from cell `p`, and queues it.
    fn visit(&mut self, c: usize, p: u8, h: usize) {
        if let (Some(s), Some(v)) = (self.seen.get_mut(c), self.prev.get_mut(c)) {
            *s = true;
            *v = (p, h as u8);
        }
        if let Some(q) = self.queue.get_mut(self.tail) {
            *q = c as u8;
            self.tail += 1;
        }
    }

    fn seen(&self, c: usize) -> bool {
        self.seen.get(c).copied().unwrap_or(true)
    }
}

impl Match {
    fn key(&self, c: usize) -> u16 {
        self.keys.get(c).copied().unwrap_or(0)
    }

    fn free(&self, c: usize) -> u16 {
        self.left.get(c).copied().unwrap_or(0)
    }

    fn taken(&self, g: usize, c: usize) -> u16 {
        self.take
            .get(g)
            .and_then(|t| t.get(c))
            .copied()
            .unwrap_or(0)
    }

    /// Moves one unit of cell `c` into (`up`) or out of group `g`'s take.
    fn give(&mut self, g: usize, c: usize, up: bool) {
        if let Some(t) = self.take.get_mut(g).and_then(|t| t.get_mut(c)) {
            *t = if up { *t + 1 } else { t.saturating_sub(1) };
        }
    }

    /// Whether cell `c` holds any admitted unit (free or taken).
    fn holds(&self, c: usize) -> bool {
        self.free(c) > 0 || (0..GROUPS).any(|g| self.taken(g, c) > 0)
    }

    /// A free cell group `g` can take, colourless first for generic pips
    /// (a canonical payment keeps coloured mana a later cost may need).
    fn direct(&self, g: usize) -> Option<usize> {
        let colourless = (mana::TYPES - 1) as u8;
        let free = |c: &usize| self.free(*c) > 0 && accepts(g, self.key(*c));
        if g == G_GENERIC
            && let Some(c) = (0..mana::CELLS)
                .filter(free)
                .find(|&c| mana::ty(self.key(c)) == colourless)
        {
            return Some(c);
        }
        (0..mana::CELLS).find(free)
    }

    /// One more unit for group `g`: a free cell, else an augmenting path
    /// that moves other groups' units along to a free cell (Hall's
    /// condition holds iff every unit finds one; 05 "Payable").
    fn augment(&mut self, g: usize) -> bool {
        if let Some(c) = self.direct(g) {
            self.take_free(c);
            self.give(g, c, true);
            return true;
        }
        let mut s = Search {
            prev: [(START, 0); mana::CELLS],
            seen: [false; mana::CELLS],
            queue: [0; mana::CELLS],
            tail: 0,
        };
        for c in (0..mana::CELLS).filter(|&c| accepts(g, self.key(c)) && self.holds(c)) {
            s.visit(c, START, g);
        }
        let mut head = 0;
        while let Some(&c) = s.queue.get(head).filter(|_| head < s.tail) {
            head += 1;
            if let Some(end) = self.expand(&mut s, c as usize) {
                self.shift(&s.prev, end);
                return true;
            }
        }
        false
    }

    /// Visits every cell a group using cell `c` could move to; returns the
    /// first free one.
    fn expand(&self, s: &mut Search, c: usize) -> Option<usize> {
        for h in (0..GROUPS).filter(|&h| self.taken(h, c) > 0) {
            for c2 in 0..mana::CELLS {
                if s.seen(c2) || !accepts(h, self.key(c2)) || !self.holds(c2) {
                    continue;
                }
                s.visit(c2, c as u8, h);
                if self.free(c2) > 0 {
                    return Some(c2);
                }
            }
        }
        None
    }

    fn take_free(&mut self, c: usize) {
        if let Some(l) = self.left.get_mut(c) {
            *l = l.saturating_sub(1);
        }
    }

    /// Applies the path ending at free cell `end`.
    fn shift(&mut self, prev: &[(u8, u8); mana::CELLS], end: usize) {
        self.take_free(end);
        let mut cur = end;
        for _ in 0..mana::CELLS {
            let Some(&(p, h)) = prev.get(cur) else {
                return;
            };
            self.give(h as usize, cur, true);
            if p == START {
                return;
            }
            self.give(h as usize, p as usize, false);
            cur = p as usize;
        }
    }
}

/// The pip index of demand group `g` (coloured and colourless types, then
/// `{S}`, then generic).
const fn pip_of(g: usize) -> usize {
    match g {
        G_SNOW => SNOW,
        G_GENERIC => GENERIC,
        _ => g,
    }
}

impl Match {
    /// The pool `cells` with only the units `admit` lets pay, nothing taken.
    fn of(cells: &[u32; mana::CELLS], admit: u64) -> Self {
        let mut m = Match {
            keys: [0; mana::CELLS],
            left: [0; mana::CELLS],
            take: [[0; mana::CELLS]; GROUPS],
        };
        for ((k, l), c) in m.keys.iter_mut().zip(m.left.iter_mut()).zip(cells) {
            *k = mana::key_of(*c);
            if admits(admit, *k) {
                *l = mana::count(*c);
            }
        }
        m
    }
}

/// What `pips` still owes after the pool `cells` pays all it can: per pip,
/// the units no payment from the pool covers (the CR 601.2g window's
/// readout; zero everywhere iff [`plan`] pays). The same matching as
/// [`plan`], which is maximum (a pip that finds no augmenting path finds
/// none later), so the total owed is the least any payment leaves; coloured
/// pips are matched first, so what stays owed leans generic. Read only; a
/// session calls it once per mana window it writes, never per event.
pub fn owed(cells: &[u32; mana::CELLS], pips: &Pips, admit: u64) -> Pips {
    let mut m = Match::of(cells, admit);
    let mut out = [0u8; 8];
    for g in 0..GROUPS {
        let i = pip_of(g);
        for _ in 0..pips.get(i).copied().unwrap_or(0) {
            if !m.augment(g)
                && let Some(o) = out.get_mut(i)
            {
                *o = o.saturating_add(1);
            }
        }
    }
    out
}

/// Units to spend from each cell to pay `pips`, or None when the pool
/// cannot pay them (CR 601.2g, 601.2h, 107.4h). Exact: coloured pips take
/// units of their type, `{S}` pips snow units, generic pips generic-able
/// units, matched by augmenting paths, so no cell order makes a payable
/// cost look unpayable (REVIEW-main-1b83484 F12).
pub fn plan(cells: &[u32; mana::CELLS], pips: &Pips, admit: u64) -> Option<[u16; mana::CELLS]> {
    let mut m = Match::of(cells, admit);
    for g in 0..GROUPS {
        for _ in 0..pips.get(pip_of(g)).copied().unwrap_or(0) {
            if !m.augment(g) {
                return None;
            }
        }
    }
    let mut out = [0u16; mana::CELLS];
    for t in &m.take {
        for (o, x) in out.iter_mut().zip(t) {
            *o += x;
        }
    }
    Some(out)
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
