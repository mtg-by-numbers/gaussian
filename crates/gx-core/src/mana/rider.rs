//! `gx-core::mana::rider`: rider mana units (class byte >= 128; CR 106.6,
//! 601.2h, 400.7, 611.2c, 702.10, 205.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! Cost: one class test per spent cell when no rider unit was spent; one
//! links-pool emptiness check per entering permanent when no link row is live;
//! no allocation, no `Program` method.

pub use gx_prog::mana_rider::{
    PERSIST_CLASS, PERSIST_COMBAT_CLASS, RIDER, ROW_MASK, Row, class, is_rider, persists, row_of,
};

use gx_prog::filter::{ObjectSubtypes, object_subtypes};
use gx_prog::mana_rider as table;
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::{CE_ADD_KEEP_TS, RECORD_WORDS, cast_as, ce_flag, dur, record_to_words};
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
    let any = cells.iter().zip(take).any(|(&c, &n)| {
        n > 0 && is_rider(mana::class(mana::key_of(c))) && !persists(mana::class(mana::key_of(c)))
    });
    if any {
        record_spent_slow(cx, o, cells, take)?;
    }
    Ok(())
}

/// Writes link mark `(id, value)` on spell `o` (`LINK_BY_VALUE`: one row for each value).
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    (id, value): (u16, u16),
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(id) | u32::from(value) << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The spell `o` was cast by a permission that gives it haste until end of turn (CR 611.2c): the
/// mark mana that gives the same writes.
#[cold]
#[inline(never)]
pub(crate) fn gains_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    // Engine point (CR 611.2c): wrong, the haste of the permission is forgotten.
    if gx_state::mutant::on("top-haste-ignored") {
        return Ok(());
    }
    mark(cx, o, (link::MANA_RIDER, GRANT_EOT))
}

/// The units spent of each row of the table in `cells` taking `take`.
fn units_by_row(cells: &[u32; mana::CELLS], take: &[u16; mana::CELLS]) -> [u16; table::ROWS] {
    let mut spent = [0u16; table::ROWS];
    for (&c, &n) in cells.iter().zip(take) {
        if let Some(r) = (n > 0)
            .then(|| row_of(mana::class(mana::key_of(c))))
            .flatten()
            && let Some(x) = spent.get_mut(usize::from(r))
        {
            *x = x.saturating_add(n);
        }
    }
    spent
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
    let rows = prog.mana_riders();
    let spent = units_by_row(cells, take);
    let down = s.status & status::FACE_DOWN != 0 || s.cast_as == cast_as::FACE_DOWN;
    cx.pull(ViewId::Chars)?;
    let ch = gx_view::chars::get(&cx.d.view(), usize::from(o.slot));
    // What the spell is on the stack, after every effect on it (CR 613.1).
    let (types, subs) = match &ch {
        Some(e) => (gx_view::chars::types(e), gx_view::chars::subtypes(prog, e)),
        None if down => (prog.face_down(s.down).types, ObjectSubtypes::default()),
        None => (
            prog.face(s.card, s.face).types,
            object_subtypes(prog.subtypes(s.card, s.face)),
        ),
    };
    let creature = types & ty::CREATURE != 0;
    // Every creature type (CR 702.73a): a changeling, or a layer-4 grant.
    let all_types = ch.map_or_else(
        || !down && prog.face(s.card, s.face).keywords & gx_view::chars::kw::CHANGELING != 0,
        |c| c.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
    );
    // The value on the stack, X counted; face down is 0 (CR 202.3e, 708.2).
    let mv = if down {
        0
    } else {
        ch.map_or(prog.face(s.card, s.face).mana_value, |c| c.mana_value)
    };
    let mv_ignored = gx_state::mutant::on("mana-rider-mana-value-ignored");
    let any_spell = gx_state::mutant::on("mana-rider-any-spell");
    let any_triggers = gx_state::mutant::on("mana-rider-any-spell-triggers");
    let mut grant = 0u16;
    for (r, &n) in spent.iter().enumerate().filter(|(_, n)| **n > 0) {
        let Some(row) = rows.get(r) else { continue };
        let ok = (any_spell && row.grant != table::NO_GRANT)
            || (any_triggers && row.routine != 0)
            || match row.test {
                table::ANY_CREATURE => creature,
                table::CREATURE_SUBTYPE => {
                    creature
                        && row.arg != 0
                        && (subs.contains(&row.arg)
                            || (all_types && prog.is_creature_subtype(row.arg)))
                }
                table::SHARES_COMMANDER_TYPE => {
                    creature && shares_commander(cx, s.controller(), &subs, all_types)?
                }
                table::MANA_VALUE_AT_LEAST => {
                    mv >= u8::try_from(row.arg).unwrap_or(u8::MAX) || mv_ignored
                }
                _ => false,
            };
        if !ok {
            continue;
        }
        grant |= match row.grant {
            table::HASTE_EOT => GRANT_EOT,
            table::HASTE_INDEF => GRANT_INDEF,
            _ => 0,
        };
        if row.routine != 0 {
            // Pended as the spell becomes cast ([`triggers`]).
            mark(cx, o, (link::MANA_WHEN_SPENT, r as u16 | n.min(255) << 8))?;
        }
    }
    if grant != 0 {
        mark(cx, o, (link::MANA_RIDER, grant))?;
    }
    Ok(())
}

/// Whether a creature spell with the creature types `subs` (every one when `all`,
/// CR 702.73a) shares a creature type with a commander `seat` owns, wherever each is
/// (CR 903.3, 205.3m), with the types it has there (CR 613.1), a face-down one with none of
/// its own (CR 708.2). Any one commander is enough.
fn shares_commander<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    subs: &[u16],
    all: bool,
) -> Result<bool, StepError> {
    use gx_state::event::emit::commander;
    let prog = cx.env.derive.prog;
    // (slot, card and face unless face down, on the battlefield) of each commander index.
    let mut found = [None; 2];
    {
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let hi = usize::from(r.header.slot_high);
        for (i, s) in r.slots.iter().enumerate().take(hi) {
            let down = s.status & status::FACE_DOWN != 0 || s.cast_as == cast_as::FACE_DOWN;
            if s.owner() == seat
                && s.status & (status::TOKEN | status::COPY) == 0
                && let Some(k) = commander::index_of(s.cmdr)
                && let Some(slot) = found.get_mut(k)
            {
                *slot = Some((i, (!down).then_some((s.card, s.face)), s.zone == bf));
            }
        }
    }
    // Engine points (CR 903.3): only a commander on the battlefield; only the first.
    let (bf_only, first_only) = (
        gx_state::mutant::on("mana-rider-reads-battlefield-commander-only"),
        gx_state::mutant::on("mana-rider-reads-first-commander-only"),
    );
    cx.pull(ViewId::Chars)?;
    let mine = |id: u16| id != 0 && prog.is_creature_subtype(id);
    for (i, up, on) in found
        .into_iter()
        .take(if first_only { 1 } else { 2 })
        .flatten()
    {
        if bf_only && !on {
            continue;
        }
        let entry = gx_view::chars::get(&cx.d.view(), i);
        let (all_c, has) = match &entry {
            Some(e) => (
                e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
                gx_view::chars::subtypes(prog, e),
            ),
            None => (
                up.is_some_and(|(c, f)| {
                    prog.face(c, f).keywords & gx_view::chars::kw::CHANGELING != 0
                }),
                up.map_or_else(ObjectSubtypes::default, |(c, f)| {
                    object_subtypes(prog.subtypes(c, f))
                }),
            ),
        };
        let types = |t: &[u16]| t.iter().any(|&id| mine(id));
        let common = subs
            .iter()
            .any(|&id| mine(id) && (all_c || has.contains(&id)));
        if common || (all && (all_c || types(&has))) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Pends the triggers of the rider mana spent on spell `o`, cast by `seat`, as it
/// becomes cast (CR 603.7a, 601.2i): one for each unit, above the spell (CR 603.3).
/// Cost: one links-pool emptiness check per cast.
#[inline]
pub(crate) fn triggers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return Ok(());
    }
    triggers_slow(cx, o, seat)
}

#[cold]
#[inline(never)]
fn triggers_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<(), StepError> {
    let mut marks = [0u16; 16];
    let mut n = 0;
    {
        let r = cx.g.regions();
        let obj = o.to_u32();
        for rec in used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.owner == obj && rec.link == link::MANA_WHEN_SPENT)
        {
            if let Some(m) = marks.get_mut(n) {
                *m = rec.value;
                n += 1;
            }
        }
    }
    let rows = cx.env.derive.prog.mana_riders();
    for &v in marks.get(..n).unwrap_or(&[]) {
        let Some(routine) = rows.get(usize::from(v & 0xFF)).map(|r| r.routine) else {
            continue;
        };
        for _ in 0..v >> 8 {
            crate::trigger::reflexive::<J, L, G>(cx.g, cx.d, cx.log, o.to_u32(), routine, seat)
                .map_err(crate::trigger::step_error)?;
        }
    }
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
        // Every row counts: a permission's haste until end of turn beside mana's for good.
        let rows = used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.owner == obj && rec.link == link::MANA_RIDER);
        // Engine point (CR 611.2c): wrong, only the first row counts.
        let n = if gx_state::mutant::on("mana-rider-first-row") {
            1
        } else {
            usize::MAX
        };
        let grant = rows.take(n).fold(0, |all, rec| all | rec.value);
        (s.controller(), grant)
    };
    // Engine point (CR 400.7h): wrong, the haste is dropped when no granting permission remains on the
    // battlefield as the spell resolves.
    if gx_state::mutant::on("top-grant-needs-source-live")
        && !crate::control::cast::origin::top_permit::live_source(cx, ctl)?
    {
        return Ok(());
    }
    if grant & (GRANT_EOT | GRANT_INDEF) != 0 {
        grant_haste(cx, o, ctl, grant & GRANT_INDEF != 0)?;
    }
    Ok(())
}

/// Emits one `CeAdd` granting haste (`BUILTIN_RIOT_HASTE_ROUTINE`) to the
/// permanent spell `o` becomes as it enters (CR 400.7, 611.2c, 702.10).
pub(crate) fn grant_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    controller: u8,
    indefinite: bool,
) -> Result<(), StepError> {
    let lasts = if indefinite {
        dur::WHILE_ON_BATTLEFIELD
    } else {
        dur::END_OF_TURN
    };
    haste_for(cx, o, controller, (lasts, None))
}

/// [`grant_haste`] for the duration `dur_kind`, with the timestamp `ts` when the effect is older than now
/// (CR 613.7b).
pub(crate) fn haste_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    controller: u8,
    (dur_kind, ts): (u8, Option<u32>),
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
    let until = if dur_kind == dur::END_OF_TURN { 0 } else { me };
    let mut rec = CeRecord {
        src: me,
        until,
        scope: me,
        routine: BUILTIN_RIOT_HASTE_ROUTINE,
        part: 0,
        layer: layer::L6,
        dur_kind,
        ts: ts.unwrap_or(0),
        ..CeRecord::ZERO
    };
    rec.set_controller(controller);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let b = cx.batch()?;
    let ev = Event::new(K::CeAdd, b)
        .with_c(k as u32)
        .with_flags(if ts.is_some() { CE_ADD_KEEP_TS } else { 0 });
    cx.emit_with(&ev, &words)?;
    Ok(())
}
