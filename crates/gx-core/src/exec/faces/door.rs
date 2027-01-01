//! The test of a door change (CR 709.5c, 709.5f, 709.5g), for `SET_FACE` with
//! the change `UNLOCK` or `LOCK`: it asks only the layout and the facts word.
//! A door operand of [`PICK`] is chosen by the controller among the doors the
//! change fits.

use gx_prog::op::Arg;
use gx_state::event::emit::face_change::{FLIP_DOOR, LOCK, UNLOCK};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::facts::{self, DOOR_0, DOOR_1};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};

/// The door operand that leaves the door to the effect's controller.
const PICK: u8 = 2;

/// The object and door `want` (0 the left half, 1 the right) when that door of
/// slot `si`, a Room of layout `lay`, is in the state `code` changes: locked for
/// `UNLOCK`, unlocked for `LOCK`.
pub(super) fn target(
    lay: u8,
    si: usize,
    s: &Slot,
    facts: &[u64],
    (code, want): (u8, u8),
) -> Option<(ObjRef, u8)> {
    let door = match want {
        0 => DOOR_0,
        1 => DOOR_1,
        _ => return None,
    };
    let w = facts.get(si).copied().unwrap_or(0);
    (lay == gx_view::ce::part::layout::ROOM && (facts::get(w, door) == 0) == (code == UNLOCK))
        .then_some((
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            },
            want,
        ))
}

/// Engine point (CR 708.2a): a face-down Room is offered the doors of its card.
#[inline]
pub(crate) fn face_down_reads_card() -> bool {
    gx_state::mutant::on("unlock-offered-face-down")
}

/// CR 709.5b: the card whose halves the permanent in slot `si` has: the card
/// of its copiable values (a copy of a Room has the Room's), else `own`.
#[inline]
pub(crate) fn card_of(v: &gx_view::derive::View<'_>, si: usize, own: u16) -> u16 {
    // Engine points: the permanent's own card, of a copy (CR 709.5b) or face down (CR 708.2a).
    if gx_state::mutant::on("room-copy-reads-own-card") || face_down_reads_card() {
        return own;
    }
    gx_view::chars::get(v, si).map_or(own, |e| gx_view::ce::part::copy_val::card(e.copy))
}

impl Exec<'_> {
    /// `SET_FACE a, b, c` on the live object in slot `si`: `b` the change code,
    /// `c` the face, a door operand (module docs), or a `face_can` probe.
    pub(super) fn set_face<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
        (b, c): (Arg, Arg),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if let Some(dst) = gx_prog::op::face_can::unpack_turn_up(Self::imm(c)) {
            let card = gx_prog::op::face_can::asks_card(Self::imm(c));
            return self.turn_up_probe(g, d, si, (dst, card), pc);
        }
        let probe = gx_prog::op::face_can::unpack(Self::imm(c));
        let (mut code, mut want) = (Self::imm(b) as u8, Self::imm(c) as u8);
        let door = probe.is_none() && matches!(code, UNLOCK | LOCK | FLIP_DOOR);
        if door {
            let Some(x) = self.door_pick(g, &d.view(), si, (code, want), pc)? else {
                return Ok(());
            };
            (code, want) = x;
        }
        let to = if door {
            let v = d.view();
            let r = g.regions();
            r.slots
                .get(si)
                .and_then(|s| {
                    target(
                        self.work.derive.prog.layout(card_of(&v, si, s.card)),
                        si,
                        s,
                        r.facts,
                        (code, want),
                    )
                })
                .map(|(o, face)| (o, face, 0, 0))
        } else {
            self.face_target(g, &d.view(), si, code)
        };
        if let Some(dst) = probe {
            let can = to.is_some_and(|(o, face, flags, parts)| {
                let ev = Event::new(K::SetFace, 0)
                    .with_a(o.to_u32())
                    .with_b(parts)
                    .with_c(u32::from(face))
                    .with_cause(code)
                    .with_flags(flags);
                !self.barred(g, d, &ev)
            });
            // Engine point (CR 608.2c, 701.27g, 701.28f): wrong, a permanent on
            // the battlefield counts as able to turn even when face_target or a
            // "can't" rule refuses it.
            let can = can
                || (gx_state::mutant::on("face-can-ignores-rules") && {
                    let r = g.regions();
                    r.slots
                        .get(si)
                        .is_some_and(|s| s.zone == zone::battlefield(r.n))
                });
            self.set(Arg::Reg(dst), u32::from(can));
            return Ok(());
        }
        match to {
            Some((o, face, flags, parts)) => self.stage(
                Event::new(K::SetFace, 0)
                    .with_a(o.to_u32())
                    .with_b(parts)
                    .with_c(u32::from(face))
                    .with_cause(code)
                    .with_flags(flags),
                pc,
            ),
            None => Ok(()),
        }
    }

    /// The change and door a door operand of [`PICK`] comes to: an unlock fits
    /// each locked door, a flip each door; two to choose from are asked of the
    /// controller (CR 709.5f, 709.5g), one is taken, none is nothing.
    fn door_pick<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        v: &gx_view::derive::View<'_>,
        si: usize,
        (code, want): (u8, u8),
        pc: u16,
    ) -> Result<Option<(u8, u8)>, ExecError> {
        if want != PICK || code == LOCK {
            return Ok(Some((code, want)));
        }
        let pick = self.take_pick();
        let (room, w) = {
            let r = g.regions();
            let s = r.slots.get(si);
            let room = s.is_some_and(|s| {
                s.zone == zone::battlefield(r.n)
                    && self.work.derive.prog.layout(card_of(v, si, s.card))
                        == gx_view::ce::part::layout::ROOM
            });
            (room, r.facts.get(si).copied().unwrap_or(0))
        };
        let open = |d: u8| facts::get(w, if d == 0 { DOOR_0 } else { DOOR_1 }) != 0;
        // Engine point (CR 709.5f): an unlock fits an unlocked door as well.
        let any = code == FLIP_DOOR || gx_state::mutant::on("door-unlock-fits-open-door");
        let fits = |d: &u8| room && (any || !open(*d));
        let n = [0u8, 1].iter().filter(|d| fits(d)).count();
        // Engine point (CR 709.5f, 709.5g): the first door, unasked.
        let i = if n < 2 || gx_state::mutant::on("door-effect-first-door") {
            0
        } else {
            let seat = self.ctx_of(gx_prog::op::Ctx::Controller) as u8;
            self.pick_of(pick, n, seat, pc)?
        };
        let Some(d) = [0u8, 1].into_iter().filter(fits).nth(i) else {
            return Ok(None);
        };
        let change = if code == FLIP_DOOR && open(d) {
            LOCK
        } else {
            UNLOCK
        };
        Ok(Some((change, d)))
    }
}

/// The copiable value of a copy of `v`: a status or a designation is not copied (CR 707.2).
/// A copy of a Room has both halves whichever doors the Room has unlocked, and no door
/// unlocked itself: it names the shared type line (face 3, CR 709.5b). A copy of a flip
/// card is not flipped: it names the upper half (CR 110.5b, 710.2). Anything else is `v`.
#[inline]
pub(crate) fn copy(prog: &dyn gx_view::derive::Program, v: u32) -> u32 {
    use gx_view::ce::part::{copy_val, layout};
    // Engine point (CR 707.2, 702.140e): wrong, the copy of a merged permanent is its top card alone.
    if copy_val::patch(v) != 0 && gx_state::mutant::on("copy-of-a-merged-has-its-top-alone") {
        return copy_val::pack(copy_val::card(v), copy_val::face(v), 0);
    }
    if copy_val::face(v) == 1
        && prog.layout(copy_val::card(v)) == layout::FLIP
        // Engine point (CR 707.2): the copy of a flipped permanent is flipped.
        && !gx_state::mutant::on("copy-of-a-flipped-is-flipped")
    {
        return copy_val::pack(copy_val::card(v), 0, copy_val::patch(v));
    }
    if !prog.has_rooms()
        || prog.layout(copy_val::card(v)) != layout::ROOM
        // Engine point (CR 709.5b): the copy keeps the doors the Room had.
        || gx_state::mutant::on("room-copy-keeps-doors")
    {
        return v;
    }
    copy_val::pack(copy_val::card(v), 3, copy_val::patch(v))
}
