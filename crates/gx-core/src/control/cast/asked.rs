//! A session's readout of what a cast frame asks (17).

use super::*;

/// What a `Choose` decision posed by a cast frame asks (17, "Adapter to the
/// reference web client": a session's readout of the decision).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Asked {
    /// The mana window (CR 601.2g): the spell, its caster and the locked
    /// total (601.2f) the window pays.
    Mana(ObjRef, u8, Pips),
    /// An optional kicker or multikicker cost (CR 702.33a-c): the cost pips
    /// and whether it is multikicker (a count) rather than yes/no.
    Kick(Pips, bool),
    /// The gift decision (CR 601.2b, 702.174a): no promise or a seat + 1.
    Gift,
    /// A mode (CR 700.2a).
    Mode,
    /// The value of X (CR 107.3a).
    X,
    /// A share of a divided amount (CR 601.2d).
    Share,
    /// A target or anything else the decision's topic names.
    Other,
}

/// What the cast frame at byte `at` of the control stack asks, read from
/// the store alone (no write, no listing). `None` when no cast frame is
/// there. Cost: a header read and, for a stage 1 ask, the spell's program
/// entry; a session calls it once per decision line it writes, never per
/// event, and a game with no session never calls it.
pub fn asked<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    at: u16,
) -> Option<Asked> {
    let (pc, o, seat, plan, part, cursor, flags, window) = {
        let r = g.regions();
        let f = super::super::frame_at(r.frames, r.control.used, at)?;
        // An `Activate` or `TriggerOrder` frame asks a share as a divided spell
        // does (CR 601.2d, 602.2b, 603.3d); `Activate` also asks at its mana
        // window (601.2g).
        if (f.kind == FrameKind::Activate && f.pc == super::super::activate::stage::DIVIDE)
            || (f.kind == FrameKind::TriggerOrder
                && f.pc >= super::super::trigger::targets::DIVIDE_BASE)
        {
            return Some(Asked::Share);
        }
        let window = f.kind == FrameKind::Activate && f.pc == super::super::activate::stage::MANA;
        if f.kind != FrameKind::Cast && !window {
            return None;
        }
        let bytes = |off: usize, n: usize| {
            r.frames
                .get(usize::from(at) + off..usize::from(at) + off + n)
        };
        let mut ob = [0u8; 4];
        ob.copy_from_slice(bytes(OBJ, 4)?);
        let mut plan = [0u8; 8];
        plan.copy_from_slice(bytes(PLAN, 8)?);
        if *bytes(PLAN + 8, 1)?.first()? != 0 {
            plan[gx_prog::spell::GENERIC] = u8::MAX;
        }
        let seat = *bytes(SEAT, 1)?.first()?;
        let part = *bytes(PART, 1)?.first()?;
        let cursor = *bytes(CURSOR, 1)?.first()?;
        let flags = *bytes(FLAGS, 1)?.first()?;
        (
            f.pc,
            ObjRef::from_u32(u32::from_le_bytes(ob)),
            seat,
            plan,
            part,
            cursor,
            flags,
            window,
        )
    };
    if window {
        return Some(Asked::Mana(o, seat, plan));
    }
    Some(match pc {
        stage::MANA => Asked::Mana(o, seat, plan),
        stage::DIVIDE => Asked::Share,
        stage::ANNOUNCE => {
            if part == 0
                && let Some(rec) = kick::at(g, prog, o.slot, usize::from(cursor))
            {
                Asked::Kick(rec.pips, rec.multikicker())
            } else if super::gift::asks(g, prog, o.slot, flags) {
                Asked::Gift
            } else {
                let lx = super::x_leg::announces_for(g, prog, o.slot, flags & flag::ALT != 0);
                let mut s = spell_of(g, prog, o.slot);
                if let Some(s) = &mut s {
                    super::origin::own_x(g, prog, o.slot, s);
                }
                match s.and_then(|s| announcing(&s, part, lx)) {
                    Some(Announce::Mode) => Asked::Mode,
                    Some(Announce::X) => Asked::X,
                    None => Asked::Other,
                }
            }
        }
        _ => Asked::Other,
    })
}

/// The stack object whose amount is divided and the index of the target whose
/// share the frame at byte `at` asks (CR 601.2d, 602.2b, 603.3d): a `Cast` frame
/// at `stage::DIVIDE`, an `Activate` frame at `activate::stage::DIVIDE`, or a
/// `TriggerOrder` frame at `trigger::targets::DIVIDE_BASE` and up. `None` for
/// any other frame. Read-only; a session calls it once per share ask.
pub fn divide_at<G: EmitStore>(g: &mut G, at: u16) -> Option<(ObjRef, usize)> {
    use super::super::{activate, trigger::targets::DIVIDE_BASE};
    let r = g.regions();
    let f = super::super::frame_at(r.frames, r.control.used, at)?;
    let word = |off: usize| {
        let b: [u8; 4] = r
            .frames
            .get(usize::from(at) + off..usize::from(at) + off + 4)?
            .try_into()
            .ok()?;
        Some(ObjRef::from_u32(u32::from_le_bytes(b)))
    };
    match f.kind {
        FrameKind::Cast if f.pc == stage::DIVIDE => {
            let cursor = *r.frames.get(usize::from(at) + CURSOR)?;
            Some((word(OBJ)?, usize::from(cursor)))
        }
        FrameKind::Activate if f.pc == activate::stage::DIVIDE => {
            let cursor = *r.frames.get(usize::from(at) + CURSOR)?;
            Some((word(MODES)?, usize::from(cursor)))
        }
        FrameKind::TriggerOrder if f.pc >= DIVIDE_BASE => {
            // The trigger being put on the stack is the top object (603.3b).
            let slot =
                *gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::stack(r.n))
                    .first()?;
            let s = r.slots.get(usize::from(slot))?;
            let o = ObjRef {
                slot,
                incarnation: s.incarnation,
            };
            Some((o, usize::from(f.pc - DIVIDE_BASE)))
        }
        _ => None,
    }
}

/// The object the decision posed by the frame at byte `at` is asked for: the
/// spell being cast (CR 601.2), the source of the ability being activated
/// (602.2) or of the cost being paid (118.12), the triggered ability being put
/// on the stack (603.3c, 603.3d), or the object that is resolving (608.2), read
/// from the nearest such frame at or below `at`. `None` for a decision no
/// object asks (priority, combat, a state-based choice, the order of
/// triggers). Read-only: one header read per frame walked; a session calls it
/// once per decision line it writes.
pub fn asker<G: EmitStore>(g: &mut G, at: u16) -> Option<ObjRef> {
    use super::super::{resolve, trigger::targets};
    let r = g.regions();
    let used = r.control.used;
    let mut f = super::super::frame_at(r.frames, used, at)?;
    loop {
        let off = match f.kind {
            FrameKind::Cast | FrameKind::Activate => OBJ,
            FrameKind::Resolve => resolve::OBJ,
            FrameKind::TriggerOrder => {
                if f.pc < targets::MODE_PC {
                    return None;
                }
                // The trigger being put on the stack is the top object (603.3b).
                let slot =
                    *gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::stack(r.n))
                        .first()?;
                let incarnation = r.slots.get(usize::from(slot))?.incarnation;
                return Some(ObjRef { slot, incarnation });
            }
            FrameKind::Choose | FrameKind::Replace => {
                // A frame below starts at a lower byte: the walk ends.
                f = super::super::frame_at(r.frames, used, f.below).filter(|b| b.at < f.at)?;
                continue;
            }
            _ => return None,
        };
        let i = usize::from(f.at) + off;
        let b: [u8; 4] = r.frames.get(i..i + 4)?.try_into().ok()?;
        return Some(ObjRef::from_u32(u32::from_le_bytes(b))).filter(|o| o.to_u32() != 0);
    }
}

/// Full 16-bit-generic locked cost plan for the `Cast` or `Activate` frame at `at`.
pub fn asked_plan<G: EmitStore>(g: &mut G, at: u16) -> Option<crate::cost::WidePips> {
    let r = g.regions();
    let f = super::super::frame_at(r.frames, r.control.used, at)?;
    matches!(f.kind, FrameKind::Cast | FrameKind::Activate).then_some(())?;
    let i = usize::from(at) + PLAN;
    crate::cost::WidePips::from_slice(r.frames.get(i..i + 9))
}

/// The `admit` mask for the `Cast` or `Activate` frame at byte `at` of the control
/// stack (read-only, for a session's `"owed"` readout): how a cast lets mana be
/// spent (CR 609.4b), and the restricted mana it admits (CR 106.6, 106.6a). No
/// restricted mana when `!prog.has_restricted_mana()`, when no `Cast` or `Activate`
/// frame sits at `at`, and for a cost-only `Activate` frame (Ward, a `PAY_COST`, a
/// turn-face-up): those pay a cost an instruction makes, which is no activated
/// ability (CR 116.2b, 708.7, 118.12).
pub fn asked_admit<G: EmitStore>(
    g: &mut G,
    ch: Option<&gx_view::derive::View<'_>>,
    prog: &dyn gx_view::derive::Program,
    at: u16,
) -> u128 {
    let r = g.regions();
    let how = match super::super::frame_at(r.frames, r.control.used, at) {
        Some(f) if f.kind == FrameKind::Cast && f.pc >= super::stage::MANA => {
            super::total::locked_as(r.frames, f)
        }
        _ => 0,
    };
    if !prog.has_restricted_mana() {
        return how;
    }
    how | restricted(g, ch, prog, at)
}

/// The restricted mana in [`asked_admit`].
fn restricted<G: EmitStore>(
    g: &mut G,
    ch: Option<&gx_view::derive::View<'_>>,
    prog: &dyn gx_view::derive::Program,
    at: u16,
) -> u128 {
    let (kind, slot, s, flags, on_bf) = {
        let r = g.regions();
        let Some(f) = super::super::frame_at(r.frames, r.control.used, at) else {
            return 0;
        };
        let Some(ob) = r
            .frames
            .get(usize::from(at) + OBJ..usize::from(at) + OBJ + 4)
        else {
            return 0;
        };
        let mut buf = [0u8; 4];
        buf.copy_from_slice(ob);
        let o = ObjRef::from_u32(u32::from_le_bytes(buf));
        let Some(s) = r.slots.get(usize::from(o.slot)).copied() else {
            return 0;
        };
        let flags = r.frames.get(usize::from(at) + FLAGS).copied().unwrap_or(0);
        let on_bf = s.zone == gx_state::zone::battlefield(r.n);
        (f.kind, o.slot, s, flags, on_bf)
    };
    let list = prog.mana_subtypes();
    match kind {
        FrameKind::Cast => {
            let face_down = s.status & gx_state::zone::status::FACE_DOWN != 0
                || s.cast_as == gx_state::event::emit::cast_as::FACE_DOWN;
            if face_down {
                let types = prog.face_down(s.down).types;
                return crate::control::admit::mask(Some(types), None, &[], list)
                    | crate::control::admit::prop::bits(
                        list,
                        crate::control::admit::prop::Props::DOWN,
                    );
            }
            let face = prog.face(s.card, s.face);
            let subs = prog.subtypes(s.card, s.face);
            let mut m = crate::control::admit::mask(Some(face.types), None, &subs, list);
            m |= crate::control::admit::prop::spell_bits(
                list,
                ch.and_then(|v| gx_view::chars::get(v, usize::from(slot)))
                    .as_ref(),
                &face,
            );
            let changeling = match ch.and_then(|v| gx_view::chars::get(v, usize::from(slot))) {
                Some(e) => e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
                None => face.keywords & gx_view::chars::kw::CHANGELING != 0,
            };
            // A printed face has at most four types: never a stall.
            m |= crate::control::admit::typed_bits(prog, face.types, &subs, changeling, false)
                .unwrap_or(0);
            if changeling {
                for (k, &e) in list.iter().take(64).enumerate() {
                    let id = crate::control::admit::entry_id(e);
                    if id != 0
                        && prog.is_creature_subtype(id)
                        && crate::control::admit::entry_admits(e, face.types)
                    {
                        m |= 1u128 << (64 + k as u32);
                    }
                }
            }
            m
        }
        FrameKind::Activate => {
            if flags & super::super::activate::flag::COST_ONLY != 0 {
                return crate::control::admit::cost_only_mask(list);
            }
            let e = ch.and_then(|v| gx_view::chars::get(v, usize::from(slot)));
            let t = e
                .as_ref()
                .map_or_else(|| prog.face(s.card, s.face).types, gx_view::chars::types);
            let typed = crate::control::admit::typed_ability(prog, e.as_ref(), on_bf);
            typed | crate::control::admit::mask_ability(t, on_bf, &[], list)
        }
        _ => 0,
    }
}

/// A `Choose`-class decision for the caster, posed by this frame.
pub(in crate::control) fn ask(seat: u8) -> Flow {
    Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    })
}
