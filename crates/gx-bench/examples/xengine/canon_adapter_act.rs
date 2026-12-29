//! Priority and mulligan action encoding for `CanonSession` (`canon_adapter.rs`).

use gx_core::control::{Decision, Outcome, StepError};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{FLAG_KICKED, act, kind, owner_flag, pack, special, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;
use gx_view::chars;

use super::{Cand, CanonSession};

/// `gx_core::control::cast::origin::EXILE_PERMIT` (that module is crate-private).
const EXILE_PERMIT: u8 = 12;
/// `gx_core::control::cast::origin::foretell::FACE`: face-nibble marker on
/// `EXILE_PERMIT` for casting a foretold card from exile (CR 702.143a).
const FORETELL_FACE: u8 = 1;
/// `gx_core::control::cast::origin::plot::FACE`: face-nibble marker on
/// `EXILE_PERMIT` for casting a plotted card from exile (CR 702.170d).
const PLOT_FACE: u8 = 2;
/// `gx_core::control::cast::origin::exile_permit::HELD_FACE_TWO`: the face nibble
/// under `EXILE_PERMIT` of an airbent card's cast for {2} (CR 701.65a).
const AIRBENT_FACE: u8 = 6;
/// `gx_core::control::cast::origin::FREE_HAND` (that module is crate-private).
const FREE_HAND: u8 = 14;
/// `gx_state` `cast_as::FACE_DOWN`: a face-down cast (morph, disguise; CR
/// 702.37c, 702.168a), the card's one alternative cost, ordinal 1.
const FACE_DOWN: u8 = 6;
/// `cast::origin::FLASHBACK`: a cast with flashback, or with a way the card was given.
const FLASHBACK: u8 = 8;
/// `gx_core::control::cast::origin::YARD`, `TURN` and `TOP` (crate-private).
const YARD: u8 = 9;
const TURN: u8 = 10;
const TOP: u8 = 13;

/// The contract's `x` of a `CAST` from the operand's face nibble and cast-as
/// mode. Casts permitted from another zone are not alternative costs (CR
/// 601.3, 702.34a): their `x` is the face (`0` for a front face).
/// `cast::origin`: FLASHBACK 8, YARD 9, TURN 10 (a graveyard permission until
/// the turn ends), AFTERMATH 11, EXILE_PERMIT 12 (impulse draw), TOP 13 (the
/// library's top). A nibble that marks how the front face is cast is face
/// `0`: foretold 1, plotted 2, held 3 and 4 and airbent 6 (its {2}, CR
/// 701.65a) under `EXILE_PERMIT` (CR 702.143a, 702.170d); retrace 1, jump-start 2 and escape 3 under `YARD`
/// (CR 702.81a, 702.133a, 702.138a, cast from a graveyard like flashback);
/// 4 to 6 there are a given flashback of the whole card or of a split card's left
/// or right half (CR 702.34a, 709.3a), so the half stays, as do faces 1 and 2 with retrace, 7 and 8,
/// and with jump-start, 9 and 10; an escape, harmonize or mayhem the card was given is 1 to 12 under
/// `FLASHBACK`, three faces for each way (CR 702.138a, 702.180a, 702.187b);
/// the granting top cast 1 under `TOP`; a face-down cast from a graveyard, 7 to
/// 13 for the rule it uses and 14 with retrace, under `FACE_DOWN` (CR 708.4). FREE_HAND 14 and MADNESS 16 are
/// alternative costs; GRAVE_TYPE 15 keeps its mode, its face nibble is a
/// type. FREE_HAND is a static permission's alternative cost (CR 118.9): the
/// contract's ordinal for the card's first (here only) alternative cost is 1.
const fn cast_x(face: u8, mode: u8) -> u16 {
    let marker = matches!(
        (mode, face),
        (
            EXILE_PERMIT,
            FORETELL_FACE | PLOT_FACE | 3 | 4 | AIRBENT_FACE
        ) | (YARD, 1..=3)
            | (TOP, 1)
            | (FACE_DOWN, 7..=14)
    );
    let eff_face = match (mode, face) {
        (FLASHBACK, 1..=12) => (face - 1) % 3,
        (YARD, 4..=6) => face - 4,
        (YARD, 7 | 8) => face - 6,
        (YARD, 9 | 10) => face - 8,
        _ if marker => 0,
        _ => face,
    };
    let eff_mode = match mode {
        8..=13 => 0,
        FREE_HAND | FACE_DOWN => 1,
        m => m,
    };
    match (eff_face, eff_mode) {
        (f, 0) => f as u16,
        (0, m) => m as u16,
        (f, m) => ((m as u16) << 4) | f as u16,
    }
}

/// Whether cast `b` adds nothing to cast `a` of the same card: one is allowed
/// by the card's own permission and one by an ability until the turn ends (CR
/// 601.3). Both cost the card's mana cost, neither is used up by the other
/// nor changes where the spell goes, so the contract's one option stands for
/// both. Every other pair of permissions is two choices.
pub(super) fn same_yard_cast(a: u32, b: u32) -> bool {
    let of = |c| match decode(c) {
        Action::Cast {
            slot,
            face: 0,
            mode,
        } => Some((slot, mode)),
        _ => None,
    };
    matches!((of(a), of(b)), (Some((s, YARD)), Some((t, TURN))) if s == t)
}

impl<P: Program> CanonSession<'_, P> {
    /// The contract's `x` of an `ACTIVATE`: how many activated, non-mana
    /// abilities the object has before this one, its own in printed order,
    /// then the granted ones in the order the engine numbers them (CR 113.10a).
    pub(super) fn ability_ordinal(&mut self, slot: u16, ab_idx: u8) -> u16 {
        let pulled = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).is_ok();
        (0..ab_idx)
            .filter(|&i| {
                let ab = if pulled {
                    self.slot_ability(slot, i)
                } else {
                    EmitStore::regions(self.g)
                        .slots
                        .get(usize::from(slot))
                        .and_then(|s| self.book.ability(s.card, s.face, i))
                };
                ab.is_some_and(|a| !a.mana)
            })
            .count() as u16
    }

    fn encode_special(&mut self, slot: u16, ord: u16, what: &str) -> Result<Option<u64>, String> {
        let r = self
            .refs
            .ref_of(self.g, slot)
            .ok_or_else(|| format!("{what} has no ref"))?;
        Ok(Some(pack(
            act::SPECIAL,
            r,
            0,
            ord,
            owner_flag(self.owner_of(slot)),
        )))
    }

    pub(super) fn encode_priority_code(&mut self, c: u32) -> Result<Option<u64>, String> {
        match decode(c) {
            Action::Mana { .. } => Ok(None),
            Action::Pass => Ok(Some(pack(act::PASS, 0, 0, 0, 0))),
            Action::PlayLand { slot, face, permit } => {
                let r = self.refs.ref_of(self.g, slot).ok_or("land has no ref")?;
                Ok(Some(pack(
                    act::PLAY_LAND,
                    r,
                    0,
                    u16::from(face | permit << 1),
                    owner_flag(self.owner_of(slot)),
                )))
            }
            Action::TurnFaceUp { slot } => {
                self.encode_special(slot, special::TURN_UP, "turn-face-up permanent")
            }
            Action::Plot { slot } => self.encode_special(slot, special::PLOT, "plot card"),
            Action::Foretell { slot } => {
                self.encode_special(slot, special::FORETELL, "foretell card")
            }
            Action::Cast { slot, face, mode } => {
                let r = self.refs.ref_of(self.g, slot).ok_or("spell has no ref")?;
                let x = cast_x(face, mode);
                Ok(Some(pack(
                    act::CAST,
                    r,
                    0,
                    x,
                    owner_flag(self.owner_of(slot)),
                )))
            }
            Action::Activate { slot, ability } => {
                let r = self.refs.ref_of(self.g, slot).ok_or("ability has no ref")?;
                let x = self.ability_ordinal(slot, ability);
                Ok(Some(pack(
                    act::ACTIVATE,
                    r,
                    0,
                    x,
                    owner_flag(self.owner_of(slot)),
                )))
            }
            other => Err(format!("priority action {other:?}")),
        }
    }

    pub(super) fn handle_priority(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            match self.encode_priority_code(c) {
                Ok(Some(_)) if buf[..i].iter().any(|&p| same_yard_cast(p, c)) => {}
                Ok(Some(code)) => self.cands.push(Cand {
                    code,
                    native_idx: i as u16,
                    native_code: c,
                }),
                Ok(None) => {}
                Err(msg) => {
                    self.stop_with(ExceptionClass::Unencodable, &msg);
                    return Ok(Outcome::Decision(d));
                }
            }
        }
        self.drop_given_up(d.answerer);
        self.fold_alt_casts(&d);
        self.add_kicked_casts(&d);
        let Some(ch) = self.pose_canon(d.answerer, kind::PRIORITY, 0) else {
            return Ok(Outcome::Decision(d));
        };
        // The kicked cast answers the kicker ask without posing it
        // (`canon_kick.rs`); its payment windows carry the plain cast's code.
        self.kick.cast = ch.code & u64::from(FLAG_KICKED) != 0;
        let ch_code = ch.code & !u64::from(FLAG_KICKED);
        self.alt.select(ch_code);
        match unpack(ch.code).act {
            act::PLAY_LAND => self.lands += 1,
            act::CAST => self.casts += 1,
            _ => {}
        }
        let out = self.apply_native(&d, ch.native_idx)?;
        // XPAY2a: the mana window this cast, activation or special action opens
        // carries this decision's code as its `M` record's `purpose`.
        // XPAY2b: a follower looks the leader's window up under the same code.
        if matches!(
            unpack(ch.code).act,
            act::CAST | act::ACTIVATE | act::SPECIAL
        ) {
            self.pay_note_action(ch_code);
            self.follow_note_action(ch_code);
        }
        Ok(out)
    }

    pub(super) fn handle_mulligan(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            let code = match decode(c) {
                Action::Keep => pack(act::KEEP, 0, 0, 0, 0),
                Action::Mulligan => pack(act::MULLIGAN, 0, 0, 0, 0),
                other => {
                    self.stop_with(ExceptionClass::Unencodable, &format!("mulligan {other:?}"));
                    return Ok(Outcome::Decision(d));
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::MULLIGAN, 0) else {
            return Ok(Outcome::Decision(d));
        };
        if unpack(ch.code).act == act::MULLIGAN {
            let s = usize::from(d.answerer);
            self.mulligans[s] = self.mulligans[s].saturating_add(1);
        }
        self.apply_native(&d, ch.native_idx)
    }
}

#[cfg(test)]
#[path = "canon_special_tests.rs"]
mod special_tests;

#[cfg(test)]
mod cast_x_tests {
    use super::{FACE_DOWN, cast_x};

    /// Escape, jump-start and retrace (CR 702.138a, 702.133a, 702.81a) are
    /// casts from a graveyard like flashback: the front face, `x` 0. So are
    /// the held, foretold and plotted casts from exile and the granting top
    /// cast; a back face from a graveyard stays 1, a free cast's ordinal 1.
    #[test]
    fn a_cast_marked_by_its_face_nibble_is_the_front_face() {
        for yard in 1..=3 {
            assert_eq!(cast_x(yard, 9), 0, "graveyard marker {yard}");
        }
        for half in 0..=2 {
            assert_eq!(
                cast_x(4 + half, 9),
                u16::from(half),
                "given flashback {half}"
            );
        }
        for face in 1..=2 {
            assert_eq!(cast_x(6 + face, 9), u16::from(face), "retrace {face}");
            assert_eq!(cast_x(8 + face, 9), u16::from(face), "jump-start {face}");
        }
        for way in 0..4 {
            for face in 0..3 {
                assert_eq!(
                    cast_x(1 + 3 * way + face, 8),
                    u16::from(face),
                    "given {way} {face}"
                );
            }
        }
        for by in 7..=14 {
            assert_eq!(
                cast_x(by, FACE_DOWN),
                cast_x(0, FACE_DOWN),
                "face down {by}"
            );
        }
        for exile in 1..=4 {
            assert_eq!(cast_x(exile, 12), 0, "exile marker {exile}");
        }
        assert_eq!(cast_x(super::AIRBENT_FACE, 12), 0, "airbent cast for {{2}}");
        assert_eq!(cast_x(1, 13), 0, "granting top cast");
        assert_eq!(cast_x(0, 9), 0);
        assert_eq!(cast_x(0, 14), 1, "free cast from hand");
        assert_eq!(cast_x(1, 6), (1 << 4) | 1, "face-down back face");
        for rule in [7, 8] {
            assert_eq!(
                cast_x(rule, 6),
                1,
                "face-down cast from a graveyard, rule {rule}"
            );
        }
    }
}
