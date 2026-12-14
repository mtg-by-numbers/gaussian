//! Which player, planeswalker or battle a creature put onto the battlefield
//! attacking attacks (CR 508.4, 508.7), for `CanonSession`.
//!
//! The engine asks it as `RESELECT`'s `OPTION` choice: answer `i` is the
//! `i`-th defender of `gx-core`'s `control::combat::reselect` list (the
//! opponents still in the game in ascending seat order, then the planeswalkers
//! they control and the battles they protect in slot order). The contract
//! names the defender, as an `ATTACK` option does: one `TARGET` each, `b` the
//! seat ref of a player or the permanent's ref, its owner in `flags`, so the
//! options come in canonical ref order whatever the engine's slots are.

use std::mem::offset_of;

use gx_core::control::combat::ty;
use gx_core::control::resolve::effect_of;
use gx_core::control::{Decision, FrameKind, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_prog::op::{Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::event::emit::protector_of;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{Cand, CanonSession};

/// One defender of the engine's list: a seat, or a permanent's slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Defender {
    Seat(u8),
    Slot(u16),
}

impl<P: Program> CanonSession<'_, P> {
    /// Whether choose `d` is `RESELECT`'s defender choice: its answer goes to
    /// a `Resolve` frame whose op at the frame's pc is `RESELECT`.
    pub(super) fn asks_defender(&mut self, d: &Decision) -> bool {
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
            return false;
        };
        let at = usize::from(f.at);
        let dest = r
            .frames
            .get(at + offset_of!(FrameChoose, dest)..at + offset_of!(FrameChoose, dest) + 2);
        let Some(rf) =
            dest.and_then(|b| frame_at(r.frames, r.control.used, u16::from_le_bytes([b[0], b[1]])))
        else {
            return false;
        };
        if f.kind != FrameKind::Choose || rf.kind != FrameKind::Resolve {
            return false;
        }
        let rat = usize::from(rf.at) + offset_of!(FrameResolve, obj);
        let Some(b) = r.frames.get(rat..rat + 4) else {
            return false;
        };
        let o = ObjRef::from_u32(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        store::resolve(r.slots, o)
            .and_then(|sl| r.slots.get(usize::from(sl)))
            .and_then(|slot| effect_of(self.book, slot))
            .and_then(|e| e.ops.get(usize::from(rf.pc)).copied())
            .is_some_and(|w| Instr::decode(w).is_ok_and(|i| i.op == Opcode::Reselect))
    }

    /// The defenders the active seat's creature may attack, in the engine's
    /// list order (module docs).
    pub(super) fn defenders(&mut self) -> Vec<Defender> {
        let r = EmitStore::regions(self.g);
        let bf = zone::battlefield(r.n);
        let v = self.d.view();
        let perms = r.slots.iter().enumerate().filter_map(|(si, s)| {
            if s.zone != bf || s.status & status::PHASED_OUT != 0 {
                return None;
            }
            let e = chars::get(&v, si)?;
            let types = chars::types(&e);
            let seat = if types & ty::BATTLE != 0 {
                protector_of(s.cmdr)
            } else if types & ty::PLANESWALKER != 0 {
                Some(e.controller())
            } else {
                None
            };
            Some((si as u16, seat?))
        });
        let left = r.header.seat_fields[offset_of!(SeatHeader, left)];
        defender_order(self.seats, r.turn_plan.active, left, perms)
    }

    /// Fills the candidate scratch for the defender choice: `TARGET` of the
    /// `i`-th defender for the engine's answer `i`.
    pub(super) fn encode_defenders(&mut self, codes: &[u32]) -> Option<()> {
        let defs = self.defenders();
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let def = match decode(c) {
                Action::Choose { n } => defs.get(n as usize).copied(),
                _ => None,
            };
            let code = match def {
                Some(Defender::Seat(s)) => pack(act::TARGET, 0, seat_ref(s), 0, 0),
                Some(Defender::Slot(sl)) => match self.refs.ref_of(self.g, sl) {
                    Some(r) => pack(act::TARGET, 0, r, 0, owner_flag(self.owner_of(sl))),
                    None => {
                        self.stop_with(ExceptionClass::Unencodable, "defender has no ref");
                        return None;
                    }
                },
                None => {
                    self.stop_with(ExceptionClass::Unencodable, "defender out of range");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }
}

/// The defenders of seat `active`'s attacking creature in the engine's order:
/// the opponents still in the game (`left` a bit per seat that left) in seat
/// order, then the permanents `(slot, seat attacked)` an opponent controls or
/// protects, in slot order.
pub(super) fn defender_order(
    seats: usize,
    active: u8,
    left: u8,
    perms: impl IntoIterator<Item = (u16, u8)>,
) -> Vec<Defender> {
    let opponent = |s: u8| s != active && usize::from(s) < seats && left & (1 << s) == 0;
    let mut out: Vec<Defender> = (0..seats as u8)
        .filter(|&s| opponent(s))
        .map(Defender::Seat)
        .collect();
    out.extend(
        perms
            .into_iter()
            .filter(|p| opponent(p.1))
            .map(|p| Defender::Slot(p.0)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seats first (the active seat and a seat that left are not offered),
    /// then the opponents' planeswalkers and battles in slot order.
    #[test]
    fn defenders_are_the_opponents_then_their_permanents() {
        let perms = [(9, 1), (3, 0), (5, 3), (7, 2)];
        let got = defender_order(4, 0, 1 << 2, perms);
        let want = [
            Defender::Seat(1),
            Defender::Seat(3),
            Defender::Slot(9),
            Defender::Slot(5),
        ];
        assert_eq!(got, want);
    }
}
