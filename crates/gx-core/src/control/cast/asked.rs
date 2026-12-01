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
    let (pc, o, seat, plan, part, cursor, window) = {
        let r = g.regions();
        let f = super::super::frame_at(r.frames, r.control.used, at)?;
        // An `Activate` frame asks only at its mana window (602.2b, 601.2g).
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
        let seat = *bytes(SEAT, 1)?.first()?;
        let part = *bytes(PART, 1)?.first()?;
        let cursor = *bytes(CURSOR, 1)?.first()?;
        (
            f.pc,
            ObjRef::from_u32(u32::from_le_bytes(ob)),
            seat,
            plan,
            part,
            cursor,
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
            } else {
                match spell_of(g, prog, o.slot).and_then(|s| announcing(&s, part)) {
                    Some(Announce::Mode) => Asked::Mode,
                    Some(Announce::X) => Asked::X,
                    None => Asked::Other,
                }
            }
        }
        _ => Asked::Other,
    })
}
