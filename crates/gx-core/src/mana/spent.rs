//! `gx-core::mana::spent`: mana spent to cast a spell (CR 601.2h, 207.2c,
//! 105.4, 400.7, 608.2h).
//!
//! Design: [01-store-identity-zones.md](../../../../docs/hld/01-store-identity-zones.md#facts-word)
//! and [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! At `stage::PAY` (`control::cast`), when `Program::has_mana_spent()` is
//! true, [`record`] tallies the spent units from `(cells, take)`, writes
//! `facts::SPENT` (W U B R G bits + adamant bit) via `Designate` and writes
//! non-zero `(W,U)`, `(B,R)`, `(G,C)` and snow counts as object-lifetime
//! `links` marks ([`link::SPENT_WU`], [`link::SPENT_BR`], [`link::SPENT_GC`],
//! [`link::SPENT_SNOW`]). When a permanent spell resolves onto the battlefield
//! (`control::resolve::finish`), [`carry`] stages `LinkSet` rows copying those
//! marks onto the entering permanent; `facts::SPENT` carries automatically
//! through `CARRY_MASK`.
//!
//! Cost: one `Program::has_mana_spent()` test per spell cast (and none in
//! `carry`) when no card in the program reads mana spent.

use gx_prog::filter::mana_spent as q;
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::facts::{self, id};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use crate::control::{Ctx, GameStore, StepError};
use crate::marks::{link, used_rows};

/// Records mana spent on spell `o` from `cells`/`take` at `stage::PAY`
/// (CR 601.2h, 207.2c). Caller gates on `prog.has_mana_spent()`.
#[cold]
#[inline(never)]
pub(crate) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    let mut counts = [0u16; mana::TYPES];
    let mut snow = 0u16;
    for (&c, &n) in cells.iter().zip(take) {
        if n == 0 {
            continue;
        }
        let key = mana::key_of(c);
        let ty = usize::from(mana::ty(key));
        if let Some(slot) = counts.get_mut(ty) {
            *slot = slot.saturating_add(n);
        }
        if mana::attr(key) & mana::SNOW != 0 {
            snow = snow.saturating_add(n);
        }
    }
    if counts.iter().all(|&n| n == 0) {
        return Ok(());
    }
    let mut mask = 0u32;
    let mut adamant = false;
    for (i, &n) in counts.iter().take(5).enumerate() {
        if n > 0 {
            mask |= 1u32 << i;
        }
        if n >= 3 {
            adamant = true;
        }
    }
    if adamant {
        mask |= 1u32 << 5;
    }
    let b = cx.batch()?;
    let obj = o.to_u32();
    if mask != 0 {
        let ev = Event::new(K::Designate, b)
            .with_a(obj)
            .with_seat(gx_state::event::SEAT_NONE)
            .with_c(u32::from(id::SPENT) | (mask << 8));
        cx.emit_with(&ev, &[])?;
    }
    let pairs = [
        (link::SPENT_WU, pack_pair(counts[0], counts[1])),
        (link::SPENT_BR, pack_pair(counts[2], counts[3])),
        (link::SPENT_GC, pack_pair(counts[4], counts[5])),
        (link::SPENT_SNOW, snow),
    ];
    for (lid, val) in pairs {
        if val != 0 {
            let ev = Event::new(K::LinkSet, b)
                .with_a(obj)
                .with_b(u32::from(lid) | (u32::from(val) << 16));
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}

#[inline]
fn pack_pair(lo: u16, hi: u16) -> u16 {
    lo.min(255) | (hi.min(255) << 8)
}

/// Whether `ev` is a [`carry`] row: a `LinkSet` of a `SPENT_*` mark on the
/// permanent a move of its batch makes, an object that does not exist until
/// the move folds (CR 400.7).
pub(crate) fn is_carry(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet)
        && matches!(
            ev.b as u16,
            link::SPENT_WU | link::SPENT_BR | link::SPENT_GC | link::SPENT_SNOW
        )
}

/// Stages `LinkSet` rows carrying any `SPENT_*` marks from resolving spell `o`
/// onto the permanent it becomes on the battlefield (CR 400.7, 601.2h).
/// Caller gates on `prog.has_mana_spent()`.
#[cold]
#[inline(never)]
pub(crate) fn carry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    dest: u8,
    staged: &mut usize,
) -> Result<(), StepError> {
    if dest != zone::battlefield(cx.layout_seats()) {
        return Ok(());
    }
    let mut rows = [(0u16, 0u16); 4];
    let mut n = 0usize;
    {
        let r = cx.g.regions();
        if crate::control::step::none_used(r.links_free, r.links.len()) {
            return Ok(());
        }
        let obj = o.to_u32();
        for i in used_rows(r.links_free, r.links.len()) {
            let Some(rec) = r.links.get(i) else {
                continue;
            };
            if rec.owner == obj
                && matches!(
                    rec.link,
                    link::SPENT_WU | link::SPENT_BR | link::SPENT_GC | link::SPENT_SNOW
                )
                && let Some(dst) = rows.get_mut(n)
            {
                *dst = (rec.link, rec.value);
                n += 1;
            }
        }
    }
    if n == 0 {
        return Ok(());
    }
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    for &(lid, val) in rows.iter().take(n) {
        let ev = Event::new(K::LinkSet, 0)
            .with_a(me)
            .with_b(u32::from(lid) | (u32::from(val) << 16));
        crate::control::step::stage(cx, *staged, ev)?;
        *staged += 1;
    }
    Ok(())
}

/// Reads mana spent on object `obj` for query code `arg` (`gx_prog::filter::mana_spent`;
/// CR 601.2h, 207.2c, 105.4, 608.2h). Returns 0 for an object with no spend
/// record (e.g. a copy, a token, or a spell cast without paying mana).
pub(crate) fn read<G: EmitStore + ?Sized>(g: &mut G, group: Option<u16>, obj: u32, arg: u8) -> u32 {
    if obj == 0 || gx_state::mutant::on("mana-spent-reads-zero") {
        return 0;
    }
    if arg == q::COLOURS {
        let w = crate::facts::of(g, group, obj);
        let spent = facts::get(w, facts::SPENT) as u32;
        return (spent & 0x1F).count_ones();
    }
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let mut counts = [0u32; mana::TYPES];
    let mut snow = 0u32;
    for i in used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        if rec.owner != obj {
            continue;
        }
        match rec.link {
            link::SPENT_WU => {
                counts[0] = u32::from(rec.value & 0xFF);
                counts[1] = u32::from(rec.value >> 8);
            }
            link::SPENT_BR => {
                counts[2] = u32::from(rec.value & 0xFF);
                counts[3] = u32::from(rec.value >> 8);
            }
            link::SPENT_GC => {
                counts[4] = u32::from(rec.value & 0xFF);
                counts[5] = u32::from(rec.value >> 8);
            }
            link::SPENT_SNOW => snow = u32::from(rec.value),
            _ => {}
        }
    }
    if arg == q::MAX_COLOUR {
        return counts.iter().take(5).copied().max().unwrap_or(0);
    }
    if arg & q::SNOW != 0 {
        return snow;
    }
    let mut sum = 0u32;
    for (i, &c) in counts.iter().enumerate() {
        if (arg >> i) & 1 != 0 {
            sum += c;
        }
    }
    sum
}

/// Spends `take` from the pool `cells` as one batch; nothing, no batch (#486).
pub(crate) fn spend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cells, take): super::Paid,
) -> Result<super::Paid, StepError> {
    if take.iter().all(|&t| t == 0) {
        return Ok((cells, take));
    }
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
    Ok((cells, take))
}

/// Engine point `pay-takes-whole-cell` (CR 118.3a): wrong, a payment takes the
/// whole cell it draws from, so the excess is not left in the pool.
#[cold]
pub(crate) fn whole_cells(
    mut take: [u16; mana::CELLS],
    cells: &[u32; mana::CELLS],
) -> [u16; mana::CELLS] {
    if gx_state::mutant::on("pay-takes-whole-cell") {
        for (t, c) in take.iter_mut().zip(cells) {
            if *t > 0 {
                *t = mana::count(*c);
            }
        }
    }
    take
}

/// Engine point `generic-cost-unpaid` (CR 118.3): wrong, the generic part of a
/// cost need not be covered.
#[cold]
pub(crate) fn generic_waived() -> bool {
    gx_state::mutant::on("generic-cost-unpaid")
}

/// Whether mana of type `t` counts toward a generic symbol in the pool check.
/// Engine point (CR 107.4b): wrong, mana of a colour pays no generic symbol.
#[inline(always)]
pub(crate) fn colour_pays_generic(t: usize) -> bool {
    t + 1 == gx_state::event::mana::TYPES || !gx_state::mutant::on("colour-not-generic")
}

/// The units that can pay pip `i` of type count `bt`. Engine point (CR
/// 107.4c): wrong, mana of any type pays `{C}`, the last type.
#[inline(always)]
pub(crate) fn colourless_from_any(i: usize, bt: u32, by_type: &[u32]) -> u32 {
    if i + 1 == by_type.len() && gx_state::mutant::on("colour-pays-colourless") {
        return by_type.iter().sum();
    }
    bt
}
