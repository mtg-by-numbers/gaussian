//! `gx-core::mana::rider`: rider mana units (class byte >= 128; CR 106.6,
//! 601.2h, 400.7, 611.2c, 702.10, 205.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! Cost: one class test per spent cell when no rider unit was spent; one
//! links-pool emptiness check per entering permanent when no link row is live;
//! no allocation, no `Program` method.

pub use gx_prog::mana_rider::{INDEFINITE, RIDER, SUB_MASK, class, decode, is_rider};

use gx_prog::filter::Subtypes;
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::{RECORD_WORDS, cast_as, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{ObjRef, d06_layers::CeRecord};
use gx_state::zone::{self, status};
use gx_view::ce::{BUILTIN_RIOT_HASTE_ROUTINE, part::layer};
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};
use crate::marks::{link, used_rows};

/// `MANA_RIDER` link bit 0: grant haste until end of turn.
pub const GRANT_EOT: u16 = 1 << 0;
/// `MANA_RIDER` link bit 1: grant haste while on the battlefield.
pub const GRANT_INDEF: u16 = 1 << 1;

/// Records any rider mana spent on spell `o` from `cells`/`take` (CR 106.6, 601.2h).
#[inline]
pub(crate) fn record_spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    let any = cells
        .iter()
        .zip(take)
        .any(|(&c, &n)| n > 0 && is_rider(mana::class(mana::key_of(c))));
    if any {
        record_spent_slow(cx, o, cells, take)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn record_spent_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    if gx_state::mutant::on("mana-rider-ignored") {
        return Ok(());
    }
    let Some(s) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .filter(|s| s.incarnation == o.incarnation)
            .copied()
    else {
        return Ok(());
    };
    let prog = cx.env.derive.prog;
    let down = s.status & status::FACE_DOWN != 0 || s.cast_as == cast_as::FACE_DOWN;
    let (types, subs) = if down {
        (prog.face_down(s.down).types, Subtypes::default())
    } else {
        (
            prog.face(s.card, s.face).types,
            prog.subtypes(s.card, s.face),
        )
    };
    let is_creature = types & ty::CREATURE != 0;
    let any_spell = gx_state::mutant::on("mana-rider-any-spell");
    let mut all_creature: Option<bool> = None;
    let mut grant = 0u16;
    for (&c, &n) in cells.iter().zip(take) {
        let Some((indef, sub)) = (n > 0)
            .then(|| decode(mana::class(mana::key_of(c))))
            .flatten()
        else {
            continue;
        };
        let mut ok = any_spell || (is_creature && sub == 0);
        if !ok
            && is_creature
            && let Some(&e) = prog.mana_subtypes().get(usize::from(sub - 1))
        {
            let id = crate::control::admit::entry_id(e);
            if id != 0 && subs.contains(&id) {
                ok = true;
            } else if id != 0 && !down && prog.is_creature_subtype(id) {
                if all_creature.is_none() {
                    cx.pull(ViewId::Chars)?;
                    let v = gx_view::chars::get(&cx.d.view(), usize::from(o.slot)).map_or_else(
                        || prog.face(s.card, s.face).keywords & gx_view::chars::kw::CHANGELING != 0,
                        |ch| ch.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
                    );
                    all_creature = Some(v);
                }
                ok = all_creature.unwrap_or(false);
            }
        }
        if ok {
            grant |= if indef { GRANT_INDEF } else { GRANT_EOT };
        }
    }
    if grant == 0 {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(link::MANA_RIDER) | (u32::from(grant) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Emits the haste effect of a spell in `(si, o)` entering `dest` when it
/// carries [`link::MANA_RIDER`] (CR 106.6, 400.7, 611.2c, 702.10, 707.10).
#[inline]
pub(crate) fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    if dest != zone::battlefield(r.n)
        || crate::control::step::none_used(r.links_free, r.links.len())
    {
        return Ok(());
    }
    entering_slow(cx, (si, o))
}

#[cold]
#[inline(never)]
fn entering_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
) -> Result<(), StepError> {
    let (ctl, grant) = {
        let r = cx.g.regions();
        let Some(s) = si.and_then(|i| r.slots.get(i)).filter(|s| {
            s.incarnation == o.incarnation && s.status & (status::TOKEN | status::COPY) == 0
        }) else {
            return Ok(());
        };
        let obj = o.to_u32();
        let grant = used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .find(|rec| rec.owner == obj && rec.link == link::MANA_RIDER)
            .map_or(0, |rec| rec.value);
        (s.controller(), grant)
    };
    if grant & (GRANT_EOT | GRANT_INDEF) != 0 {
        grant_haste(cx, o, ctl, grant & GRANT_INDEF != 0)?;
    }
    Ok(())
}

/// Emits one `CeAdd` granting haste (`BUILTIN_RIOT_HASTE_ROUTINE`) to the
/// permanent spell `o` becomes as it enters (CR 400.7, 611.2c, 702.10), shared
/// with `top_permit::grant`.
pub(crate) fn grant_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    controller: u8,
    indefinite: bool,
) -> Result<(), StepError> {
    let Some(k) = (0..cx.g.regions().ce.len()).find(|&k| {
        cx.g.regions()
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0)
    }) else {
        return Ok(());
    };
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    let (dur_kind, until) = if indefinite {
        (dur::WHILE_ON_BATTLEFIELD, me)
    } else {
        (dur::END_OF_TURN, 0)
    };
    let mut rec = CeRecord {
        src: me,
        until,
        scope: me,
        routine: BUILTIN_RIOT_HASTE_ROUTINE,
        part: 0,
        layer: layer::L6,
        dur_kind,
        ..CeRecord::ZERO
    };
    rec.set_controller(controller);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::CeAdd, b).with_c(k as u32), &words)?;
    Ok(())
}
