//! A chosen creature type for `CanonSession` (split out of
//! `canon_decisions.rs`, which is at its line budget): `MODE` over the
//! contract's creature-type list (`docs/hld/26-policies.md#canonical-decisions`, G1).

use std::mem::offset_of;

use gx_core::control::{Ctx, Decision, Env, FrameKind, choose, combat, frame_at};
use gx_core::legal::operand::{Action, OBJECT_BASE, Ref, decode, target};
use gx_oracle::canon::{act, owner_flag, pack, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// The bit of an `OPTION` frame's upper `filter` byte that marks a payment of one or more (`gx-core`
/// `control::choose::option`, `SOME_FLAG`).
const PAY_SOME: u8 = 0x04;

impl<P: Program> CanonSession<'_, P> {
    /// A chosen creature type (CR 205.3m, 614.1c) as `MODE` over its place in
    /// the contract's creature-type list (`creature_types.tsv`: the names in
    /// byte order), the printed name read off the program.
    pub(super) fn encode_types(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let Action::Choose { n } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-choose in creature type");
                return None;
            };
            let rank = u16::try_from(n)
                .ok()
                .and_then(|id| self.book.subtype_name(id))
                .and_then(creature_type_rank);
            let Some(rank) = rank else {
                self.stop_with(
                    ExceptionClass::Unencodable,
                    "creature type outside the list",
                );
                return None;
            };
            self.cands.push(Cand {
                code: pack(act::MODE, 0, 0, rank, 0),
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    fn asks_host(&mut self, d: &Decision) -> bool {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        cx.frame(d.frame)
            .is_some_and(|f| choose::asks_host(&mut cx, f))
    }

    /// The permanents one may enter as a copy of (CR 614.1c, 707.2) as the contract's optional pick: one
    /// `PICK` each, and `DONE` for entering as itself.
    fn encode_copy(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::DONE, 0, 0, 0, 0),
                Action::Choose { n } if let Ref::Object(sl) = target(n) => {
                    let Some(r) = self.refs.ref_of(self.g, sl) else {
                        self.stop_with(ExceptionClass::Unencodable, "pick object has no ref");
                        return None;
                    };
                    pack(act::PICK, r, 0, 0, owner_flag(self.owner_of(sl)))
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected copy code");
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

    /// Renumbers the `MODE` candidates of a spell whose modes may be chosen
    /// more than once (CR 700.2d): the engine writes such a mode as copies next
    /// to each other (bit `v` of `same` set when mode `v` repeats the one
    /// before), the contract names the printed mode, so copy `v` is the count
    /// of first copies before it.
    pub(super) fn printed_modes(&mut self, same: u32) {
        for c in self.cands.iter_mut() {
            let u = unpack(c.code);
            if u.act == act::MODE {
                c.code = pack(act::MODE, 0, 0, printed_mode(u.x, same), 0);
            }
        }
    }

    /// The band choice at the declaration of attackers (CR 508.1e, 702.22c,
    /// 702.22d): `CHOOSE 0` is `DONE` and `CHOOSE n` names combatant row
    /// `n - 1` as `PICK` (ref, owner flag).
    fn encode_band(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::DONE, 0, 0, 0, 0),
                Action::Choose { n } => {
                    let Some(sl) = self.attacker_slot_of_row(n - 1) else {
                        self.stop_with(ExceptionClass::Unencodable, "bandmate row unresolved");
                        return None;
                    };
                    let Some(r) = self.refs.ref_of(self.g, sl) else {
                        self.stop_with(ExceptionClass::Unencodable, "bandmate has no ref");
                        return None;
                    };
                    pack(act::PICK, r, 0, 0, owner_flag(self.owner_of(sl)))
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected band code");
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

    /// A plain choose (CR 608.2d) by its kind: a damage or object count, an
    /// object pick, a colour, a creature type or an attacking band choice.
    pub(super) fn encode_plain_choose(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let (fkind, fpc, ckind, some) = {
            let r = EmitStore::regions(self.g);
            let f = frame_at(r.frames, r.control.used, d.frame)?;
            let ckind = (f.kind == FrameKind::Choose)
                .then(|| {
                    r.frames
                        .get(usize::from(f.at) + offset_of!(FrameChoose, ckind))
                        .map(|&c| c & 0x0f)
                })
                .flatten();
            let some = r
                .frames
                .get(usize::from(f.at) + offset_of!(FrameChoose, filter) + 1)
                .is_some_and(|b| b & PAY_SOME != 0);
            (f.kind, f.pc, ckind, some)
        };
        if fkind == FrameKind::DeclareAttackers && fpc == combat::attack::pc::BAND {
            return self.encode_band(codes);
        }
        match ckind {
            Some(choose::kind::DAMAGE) => self.encode_numbers(codes, act::NUMBER),
            Some(choose::kind::OBJECT) => self.encode_picks(codes, OBJECT_BASE),
            // A colour, one of a resolving instruction's numbered options
            // (CR 608.2d, 700.2) or a word (CR 614.1c): the follower's
            // enumerated ask, its ordinal as a mode.
            // Which defender a creature put onto the battlefield attacking attacks (CR 508.4, 508.7).
            Some(choose::kind::OPTION) if self.asks_defender(d) => self.encode_defenders(codes),
            // A payment of one or more (CR 107.14, 118.12): paying nothing is the number 0, as the contract
            // writes a payment of any amount.
            Some(choose::kind::OPTION) if some => {
                self.encode_modes(codes)?;
                for c in self
                    .cands
                    .iter_mut()
                    .filter(|c| unpack(c.code).act == act::DONE)
                {
                    c.code = pack(act::MODE, 0, 0, 0, 0);
                }
                Some(())
            }
            // One or more of the numbered options (CR 608.2d, 105.1) is one pick list: the unchosen
            // options as modes, then done once enough are picked.
            Some(choose::kind::OPTION) if codes.iter().any(|&c| decode(c) == Action::Done) => {
                self.encode_modes(codes)
            }
            Some(choose::kind::COLOUR | choose::kind::OPTION | choose::kind::WORD) => {
                self.encode_numbers(codes, act::MODE)
            }
            // What a permanent enters as a copy of (CR 614.1c, 707.2): no target, an optional pick.
            Some(choose::kind::TYPE) if copy_list(codes) && self.asks_host(d) => {
                self.encode_copy(codes)
            }
            // What an Aura put onto the battlefield enchants (CR 303.4f) is
            // asked in the same frame: a permanent, as a cast Aura's target is.
            Some(choose::kind::TYPE) if self.asks_host(d) => self.encode_targets(codes),
            Some(choose::kind::TYPE) => self.encode_types(codes),
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported plain choose");
                None
            }
        }
    }
}

/// Whether a listing of the creature-type kind's frame that asks for a permanent is the "may enter as
/// a copy" choice: answer 0 is none and the rest are objects. An Aura's host list holds objects or
/// seats, never one seat beside objects (CR 303.4f).
pub(super) fn copy_list(codes: &[u32]) -> bool {
    let picks = |c: &u32| match decode(*c) {
        Action::Choose { n } => Some(n),
        _ => None,
    };
    codes.iter().any(|c| picks(c) == Some(0))
        && codes
            .iter()
            .all(|c| picks(c).is_some_and(|n| n == 0 || matches!(target(n), Ref::Object(_))))
}

/// The place of creature type `name` in the contract's list: the count of
/// listed names that sort before it (the list is the program's creature names
/// in byte order, so no table is built), or `None` for a name off the list.
pub(super) fn creature_type_rank(name: &str) -> Option<u16> {
    let (mut before, mut found) = (0u16, false);
    for n in gx_prog::subtype_kinds::names("creature") {
        found |= n == name;
        before += u16::from(n < name);
    }
    found.then_some(before)
}

/// The printed mode of copy `v` of a modal spell whose modes may repeat (bit
/// `i` of `same` set when copy `i` repeats copy `i - 1`, CR 700.2d): the count
/// of first copies after copy 0 up to `v`.
pub(super) fn printed_mode(v: u16, same: u32) -> u16 {
    (1..=u32::from(v).min(31))
        .filter(|&i| same & 1 << i == 0)
        .count() as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_core::legal::{class, code};

    /// CR 614.1c, 707.2: "you may have this enter as a copy of" lists none (0) beside objects, which is an optional pick; what
    /// an Aura enchants (CR 303.4f) lists objects alone, or seats.
    #[test]
    fn only_a_copy_choice_lists_none_beside_objects() {
        let list = |ns: &[u32]| {
            let codes: Vec<u32> = ns.iter().map(|&n| code(class::CHOOSE, n)).collect();
            copy_list(&codes)
        };
        assert!(list(&[0, OBJECT_BASE + 4, OBJECT_BASE + 9]));
        assert!(!list(&[OBJECT_BASE + 4, OBJECT_BASE + 9]));
        assert!(!list(&[0, 1]));
    }

    /// Five copies of a one-pawprint mode, two of a two-pawprint mode and one
    /// of a three-pawprint mode are modes 0, 1 and 2 as printed.
    #[test]
    fn a_repeated_mode_copy_is_its_printed_mode() {
        let same = 0b0101_1110;
        let got: Vec<u16> = (0..8).map(|v| printed_mode(v, same)).collect();
        assert_eq!(got, [0, 0, 0, 0, 0, 1, 1, 2]);
        assert_eq!(
            printed_mode(3, 0),
            3,
            "modes that never repeat keep their place"
        );
    }
}
