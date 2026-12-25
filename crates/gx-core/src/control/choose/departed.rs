//! `gx-core::control::choose::departed`: a source of damage that has ceased to
//! exist, chosen through its ability on the stack (CR 609.7a, 111.7, 113.7a).
//!
//! A token sacrificed for its own ability is a legal choice of a source of damage: an
//! object on the stack refers to it. It has no slot any more, and a choice is a set
//! of slots. The ability has one, is never a source of damage itself (CR 120.7), and
//! names its source, so the slot of the ability stands for the source that is gone.
//! Nothing new is stored: [`mark`] adds that slot to the candidates, and the shield
//! made from the pick reads the source back from the ability ([`named`]).
//!
//! A source that several abilities on the stack name is offered once, by the first
//! slot. A player is shown the source, not the ability ([`shown`]). A filter reads the last-known characteristics the ability holds (CR 608.2h).
//!
//! Cost: one read per object on the stack when the choice is posed.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::emit::RegionsRef;
use gx_state::event::{EmitStore, push_ability};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::copy_val;
use gx_view::chars;

use crate::control::{Ctx, GameStore, StepError};

/// The source of the ability `a` on the stack when it is in no zone any more: a token, a
/// copy or an ability that has ceased to exist, or an object that left the game. A card
/// that only changed zones keeps its slot and is offered as itself (`mixed::referred`).
fn gone(slots: &[Slot], n: usize, a: &Slot) -> Option<u32> {
    let raw = a.stack_source;
    if a.zone != zone::stack(n)
        || raw < crate::exec::SEAT_LIMIT
        || raw == gx_state::event::emit::SOURCELESS
    {
        return None;
    }
    let o = ObjRef::from_u32(raw);
    let s = slots.get(usize::from(o.slot))?;
    let reused = s.incarnation != o.incarnation
        && (s.stack_source != 0 || s.status & (status::TOKEN | status::COPY) != 0);
    (s.zone == zone::NONE || reused).then_some(raw)
}

/// Marks the candidates of the source-of-damage choice at `at` that stand for a source that
/// is gone and passes `f`; nothing at a choice of anything else (`sources` false).
#[inline]
pub(super) fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    sources: bool,
    f: (&pf::Filter, &FilterCx),
) -> Result<(), StepError> {
    if sources {
        mark_gone(cx, at, f)
    } else {
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn mark_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (f, fcx): (&pf::Filter, &FilterCx),
) -> Result<(), StepError> {
    // Engine point (CR 609.7a): wrong, a source that is gone is not offered.
    if gx_state::mutant::on("source-pick-forgets-a-departed-token") {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let mut k = 0;
    loop {
        let (slot, src) = {
            let r = cx.g.regions();
            let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
            let Some(&slot) = stack.get(k) else {
                return Ok(());
            };
            k += 1;
            let source = |i: u16| gone(r.slots, r.n, r.slots.get(usize::from(i))?);
            let Some(src) = source(slot) else {
                continue;
            };
            let before = stack.get(..k - 1).unwrap_or(&[]);
            if before.iter().any(|&i| source(i) == Some(src)) {
                continue;
            }
            (slot, src)
        };
        // Engine point (CR 609.7a, 608.2h): wrong, the filter of the choice is not asked.
        let any = gx_state::mutant::on("source-pick-asks-nothing-of-a-departed-token");
        let passes = crate::act::ability_source_lki(cx.g, usize::from(slot), src)
            .is_some_and(|e| any || pf::test(f, &chars::candidate(prog, &e, src, f, None), fcx));
        if passes {
            super::object::mark(cx, at, slot)?;
        }
    }
}

/// The source of damage that the picked object `obj` stands for: the departed source of an
/// ability on the stack, else none, and the pick is the object itself.
pub(crate) fn named<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u32> {
    // Engine point (CR 609.7a, 113.7a): wrong, the shield names the ability itself.
    if gx_state::mutant::on("departed-token-shield-names-the-ability") {
        return None;
    }
    let r = g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(obj))?;
    gone(r.slots, r.n, r.slots.get(usize::from(si))?)
}

/// A source of damage that has ceased to exist, as a player is shown it: its last known
/// information (CR 608.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Departed {
    /// The object it was.
    pub obj: ObjRef,
    /// The card its characteristics were those of (CR 707.2), 0 for one that was face down.
    pub card: u16,
    /// The face of that card.
    pub face: u8,
    /// Its owner.
    pub owner: u8,
    /// Its last controller.
    pub controller: u8,
}

/// What [`shown`] reads of a store.
#[derive(Clone, Copy)]
pub struct Read<'a> {
    /// The control frames, the bytes in use, and the top frame if there is one.
    pub frames: (&'a [u8], u16, Option<u16>),
    /// Seat count N of the layout.
    pub n: usize,
    /// The slots.
    pub slots: &'a [Slot],
    /// The last-known-information rows.
    pub lki: &'a [Lki],
}

impl<'a> From<RegionsRef<'a>> for Read<'a> {
    fn from(r: RegionsRef<'a>) -> Self {
        let top = (r.control.depth != 0).then_some(r.control.top);
        Read {
            frames: (r.frames, r.control.used, top),
            n: r.n,
            slots: r.slots,
            lki: r.lki,
        }
    }
}

/// What the option that names the object in `slot` means at the open decision: the departed
/// source it stands for, when the decision is a choice of a source of damage and the
/// object an ability on the stack whose source is gone. Else the option is the object.
///
/// Cost: one frame read; at such a choice, one slot and one last-known-information row.
pub fn shown(r: &Read<'_>, slot: u16) -> Option<Departed> {
    let (frames, used, top) = r.frames;
    let top = crate::control::frame_at(frames, used, top?)?;
    if top.kind != crate::control::FrameKind::Choose {
        return None;
    }
    let at = usize::from(top.at);
    let mixed = frames.get(at + super::CKIND)? & super::MIXED != 0;
    let flag = at + super::SET + 2 * super::set_bytes(r.slots.len()) + 2;
    if !mixed || *frames.get(flag)? != super::mixed::SOURCE_FLAG {
        return None;
    }
    let a = r.slots.get(usize::from(slot))?;
    let src = gone(r.slots, r.n, a)?;
    let row = usize::from((a.cast_flags & push_ability::LKI_MASK).checked_sub(1)?);
    let l = r.lki.get(row).filter(|l| l.old == src)?;
    let copy = chars::from_bytes(&l.chars_copy).copy;
    let up = copy_val::face(copy) & copy_val::PROFILE == 0;
    Some(Departed {
        obj: ObjRef::from_u32(src),
        card: if up { copy_val::card(copy) } else { 0 },
        face: if up { copy_val::face(copy) } else { 0 },
        owner: l.owner(),
        controller: l.controller(),
    })
}
