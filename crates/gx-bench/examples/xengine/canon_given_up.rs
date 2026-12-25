//! A play whose payment the player's own colour choice lost (`canon.rs` grain rule 2; CR 601.2g,
//! 601.2h, 605.4a, 733.1).
//!
//! The colour that a triggered mana ability asks for during a payment is a decision of the policy. It
//! may be one that nothing left can pay with. The play is taken back then, by the rules, and both
//! engines go on without it: a play of that source is not offered to that player again this turn, or
//! the same answer would be given for ever.

use gx_core::control::{Decision, Outcome, StepError};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, unpack};
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::CanonSession;

/// What was given up, and the play that may be next.
#[derive(Default)]
pub(crate) struct GivenUp {
    /// Seat, turn and source of each play taken back.
    gone: Vec<(u8, u32, u16)>,
    /// The seat and source of the play under way.
    play: Option<(u8, u16)>,
    /// How far that play is.
    at: At,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum At {
    #[default]
    Announced,
    /// Its payment has begun.
    Paying,
    /// The policy chose a colour since.
    Chose,
}

impl GivenUp {
    /// Notes that the policy answered a decision of `seat` with `code`.
    pub(super) fn answered(&mut self, seat: u8, dec_kind: u8, code: u64) {
        let a = unpack(code);
        if dec_kind == kind::PRIORITY {
            let plays = matches!(a.act, act::CAST | act::ACTIVATE | act::SPECIAL);
            (self.play, self.at) = (plays.then_some((seat, a.a)), At::Announced);
        } else if a.act == act::MODE && self.at == At::Paying {
            self.at = At::Chose;
        }
    }

    /// Notes that a payment window takes a step.
    pub(super) fn pays(&mut self) {
        if self.at == At::Announced {
            self.at = At::Paying;
        }
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Takes back the play whose payment window `d` offers nothing but to give it up, when a colour the
    /// policy chose in it is the reason; `None` when it is not known to be.
    pub(super) fn give_up(
        &mut self,
        d: &Decision,
        codes: &[u32],
    ) -> Result<Option<Outcome>, StepError> {
        let turn = EmitStore::regions(self.g).turn_plan.turn_no;
        let out = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Abandon));
        let (Some((seat, source)), At::Chose, Some(i)) = (self.gave.play, self.gave.at, out) else {
            return Ok(None);
        };
        if seat != d.seat {
            return Ok(None);
        }
        self.gave.gone.push((seat, turn, source));
        self.gave.play = None;
        self.mana_plan.clear();
        self.used_mana.clear();
        self.apply_native(d, i as u16).map(Some)
    }

    /// Leaves the plays given up this turn out of the options of a priority decision of `seat`.
    pub(super) fn drop_given_up(&mut self, seat: u8) {
        let turn = EmitStore::regions(self.g).turn_plan.turn_no;
        let gone = &self.gave.gone;
        self.cands.retain(|c| {
            let a = unpack(c.code);
            let plays = matches!(a.act, act::CAST | act::ACTIVATE | act::SPECIAL);
            !(plays && gone.contains(&(seat, turn, a.a)))
        });
    }
}
