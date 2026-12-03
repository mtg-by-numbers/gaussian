//! Static ability removal (`CeOp::RemoveAll`) on entering permanents
//! (07 "Algorithms", CR 614.12, 613.1f).
//!
//! When a permanent enters the battlefield with its own entry modifiers
//! (`CHOOSE_TYPE`, `CHOOSE_COLOUR`, `TAPPED`, own entry counters), CR 614.12
//! checks its characteristics as it would exist on the battlefield under
//! existing continuous effects. If an active battlefield layer-6 `RemoveAll`
//! static ability applies to that prospective permanent, it enters without its
//! own entry modifiers (while entry grants from other permanents still apply).
//!
//! Cost: [`check`] pulls `ViewId::Ce` and tests `ce::has_remove_all`; the
//! common path with no `RemoveAll` effect never enters the `#[cold]` scan in
//! [`loses_abilities`].

use gx_prog::filter::{self as pf, Candidate, FilterCx, Subtypes};
use gx_state::event::emit::{CREATE_COPY, CREATE_TOKEN, ce_scope, enter_face};
use gx_state::event::{EmitStore, Event, Regions, designation};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, status};
use gx_view::ce;
use gx_view::ce::part::{Op, Program, Rel, copy_val, layer, static_cond, zone_bit};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use crate::replace::ReplError;

/// Prospective battlefield characteristics of an entering face-up permanent
/// (CR 614.12).
struct Prospective {
    types: u16,
    subtypes: Subtypes,
    changeling: bool,
    ctl: u8,
    commander: bool,
    sig: u128,
    power: i16,
    toughness: i16,
    mana_value: u8,
    obj: u32,
}

#[inline]
const fn seat_bit(seat: u8) -> u8 {
    if seat < 8 { 1u8 << seat } else { 0 }
}

/// Builds the entering permanent's prospective battlefield characteristics for
/// normal moves and `Cause::Create` token copies (CR 614.12, 707.2, 110.2a,
/// 608.3). Returns `None` for face-down profiles or an out-of-range slot.
fn prospective<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    si: usize,
    ev: &Event,
) -> Option<Prospective> {
    let r = g.regions();
    let (card, face, ctl, owner, is_token, is_copy, transformed, commander, prev_inc) =
        if ev.cause == Cause::Create as u8 {
            let (card, face, ctl) = (ev.b as u16, (ev.b >> 16) as u8, (ev.b >> 24) as u8);
            if face & copy_val::PROFILE != 0 {
                return None;
            }
            let prev_inc = r.slots.get(si).map_or(0, |s| s.incarnation);
            (
                card,
                face,
                ctl,
                ctl,
                ev.flags() & CREATE_TOKEN != 0,
                ev.flags() & CREATE_COPY != 0,
                false,
                false,
                prev_inc,
            )
        } else {
            let slot = r.slots.get(si)?;
            let owner = slot.owner();
            let ctl = if slot.zone == zone::stack(r.n) {
                slot.controller()
            } else {
                owner
            };
            (
                slot.card,
                super::enter_face_of(ev, slot),
                ctl,
                owner,
                slot.status & status::TOKEN != 0,
                slot.status & status::COPY != 0,
                ev.b & enter_face::TRANSFORMED != 0,
                chars::is_commander(slot),
                ObjRef::from_u32(ev.a).incarnation,
            )
        };
    let printed = prog.face(card, face);
    let subtypes = prog.subtypes(card, face);
    let mut st = 1u64 << pf::status::PERMANENT;
    if is_token {
        st |= 1u64 << pf::status::TOKEN;
    }
    if is_copy {
        st |= 1u64 << 5; // 02-signature status bit 5: copy
    }
    if transformed {
        st |= 1u64 << 6;
    }
    if !is_token && !is_copy {
        st |= 1u64 << pf::status::CARD;
    }
    let sig = u128::from(printed.types) << pf::sig::TYPES
        | u128::from(printed.supertypes) << pf::sig::SUPER
        | u128::from(chars::colour_byte(u64::from(printed.colours))) << pf::sig::COLOURS
        | u128::from(seat_bit(ctl)) << pf::sig::CTL
        | u128::from(seat_bit(owner)) << pf::sig::OWNER
        | u128::from(zone_bit::BATTLEFIELD) << pf::sig::ZONE
        | u128::from(st) << pf::sig::STATUS
        | u128::from(printed.keywords & ((1u64 << 48) - 1)) << pf::sig::KEYWORDS;
    let obj = ObjRef {
        slot: si as u16,
        incarnation: zone::next_incarnation(prev_inc),
    }
    .to_u32();
    Some(Prospective {
        types: printed.types,
        subtypes,
        changeling: printed.keywords & kw::CHANGELING != 0,
        ctl,
        commander,
        sig,
        power: printed.power,
        toughness: printed.toughness,
        mana_value: printed.mana_value,
        obj,
    })
}

/// Whether `ent` passes a static `RemoveAll` entry's optional program filter
/// `f` (CR 613.6, 614.12).
fn part_filter_ok(
    prog: &dyn Program,
    slots: &[Slot],
    (e, src_slot, you): (&CeEntry, &Slot, u8),
    ent: &Prospective,
    f: &pf::Filter,
) -> bool {
    let cand = Candidate {
        sig: ent.sig,
        power: ent.power,
        toughness: ent.toughness,
        mana_value: ent.mana_value,
        subtypes: if f.reads_subtypes() {
            chars::filter_subtypes(prog, ent.subtypes, ent.changeling, f)
        } else {
            [0; 4]
        },
        obj: ent.obj,
        commander: f.reads_commander() && ent.commander,
    };
    let attached = if f.reads_attached()
        && src_slot.attached != 0
        && store::resolve(slots, ObjRef::from_u32(src_slot.attached)).is_some()
    {
        src_slot.attached
    } else {
        0
    };
    let cx = FilterCx {
        controller: you,
        source: e.src,
        attached,
    };
    pf::test(f, &cand, &cx)
}

/// Resolves a static `CeEntry`'s source on battlefield `bf` when it is live,
/// phased in, face up, not slot `si`, and still has its abilities; returns
/// `(src_slot, controller)`.
fn active_source<'a, B: ?Sized>(
    r: &'a Regions<'_, B>,
    ch: &View<'_>,
    bf: u8,
    si: usize,
    e: &CeEntry,
) -> Option<(&'a Slot, u8)> {
    let src_si = usize::from(store::resolve(r.slots, ObjRef::from_u32(e.src))?);
    if src_si == si {
        return None;
    }
    let src_slot = r.slots.get(src_si)?;
    if src_slot.zone != bf || src_slot.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
        return None;
    }
    let src_ch = chars::get(ch, src_si)?;
    if src_ch.flags & ch_flag::LOST_ALL != 0 {
        return None;
    }
    let you = src_ch.controller();
    if e.reserve == u16::from(static_cond::CITYS_BLESSING) {
        let bit = 1u8 << designation::CITYS_BLESSING;
        if r.seats
            .get(usize::from(you))
            .is_none_or(|s| s.designations & bit == 0)
        {
            return None;
        }
    }
    Some((src_slot, you))
}

/// Whether a single live `ce` entry `e` is an active battlefield layer-6
/// `RemoveAll` static ability whose scope matches `ent` (CR 614.12, 613.1f).
fn entry_removes<B: ?Sized>(
    prog: &dyn Program,
    r: &Regions<'_, B>,
    ch: &View<'_>,
    (bf, pfs): (u8, bool),
    (si, ent): (usize, &Prospective),
    e: &CeEntry,
) -> bool {
    if e.record != ce::NO_RECORD || e.layer != layer::L6 || e.scope != ce_scope::NONE {
        return false;
    }
    let Some(part) = ce::part_of(prog, e.routine, e.part) else {
        return false;
    };
    if part.op != Op::RemoveAll || part.filter.self_only || part.filter.attached {
        return false;
    }
    let Some((src_slot, you)) = active_source(r, ch, bf, si, e) else {
        return false;
    };
    if part.filter.types_any != 0 && ent.types & part.filter.types_any == 0 {
        return false;
    }
    let ctl_ok = match part.filter.ctl {
        Rel::Any => true,
        Rel::You => ent.ctl == you,
        Rel::Opponent => ent.ctl != you,
    };
    ctl_ok
        && (!pfs
            || prog
                .part_filter(e.routine, e.part)
                .is_none_or(|f| part_filter_ok(prog, r.slots, (e, src_slot, you), ent, f)))
}

/// Fast gate: pulls `ce` and calls [`loses_abilities`] only when
/// `head::special::REMOVE_ALL` is set (CR 614.12).
#[inline]
pub(super) fn check<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    si: usize,
    ev: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Ce).map_err(ReplError::Derive)?;
    if ce::has_remove_all(&d.view()) {
        loses_abilities(g, d, pcx, si, ev)
    } else {
        Ok(false)
    }
}

/// Whether an active battlefield layer-6 `Op::RemoveAll` static ability would
/// remove all abilities from the entering permanent in slot `si` as it enters
/// under `ZoneMove` `ev` (CR 614.12).
#[cold]
#[inline(never)]
pub(super) fn loses_abilities<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    si: usize,
    ev: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let ch = d.view();
    if !ce::has_remove_all(&ch) {
        return Ok(false);
    }
    let prog = pcx.prog;
    let Some(ent) = prospective(g, prog, si, ev) else {
        return Ok(false);
    };
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let pfs = prog.has_part_filters();
    for i in 0..ce::count(&ch) {
        if let Some(e) = ce::entry(&ch, i)
            && entry_removes(prog, &r, &ch, (bf, pfs), (si, &ent), &e)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
