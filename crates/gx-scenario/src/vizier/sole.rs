//! `gx-scenario::vizier::sole`: questions with one possible answer, which the
//! engine and the suite ask at different places
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::engine::{PendingChoice, ckind};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// Whether `a` answers a question of the engine's.
fn answers(a: &Act) -> bool {
    matches!(
        a,
        Act::Choose { .. }
            | Act::ChooseMany { .. }
            | Act::ChooseOrdered { .. }
            | Act::ChooseNumber { .. }
            | Act::ChooseWord { .. }
            | Act::ChooseWords { .. }
            | Act::ChooseDivision { .. }
    )
}

/// Whether `a` names the player `code` as its answer.
fn names(a: &Act, code: u32) -> bool {
    let target = match a {
        Act::Choose { value, .. } => Some(value),
        Act::ChooseMany {
            picks: PickList::Targets(ts),
            ..
        } => ts.first(),
        _ => None,
    };
    matches!(target, Some(Target::Player(p)) if u32::try_from(*p) == Ok(code))
}

impl Driver<'_> {
    /// Before `a`: the open questions the case does not answer because they
    /// have one outcome. A sole opponent to choose (CR 701.30b, 700.3); a
    /// splice the case does not name, declined (CR 702.47a); a "may" whose
    /// two answers lead to the same game (CR 608.2d, 702.145b).
    pub(super) fn answer_sole(&mut self, a: &Act) -> Result<(), Refusal> {
        if matches!(a, Act::Checkpoint | Act::AssertReplay) {
            return Ok(());
        }
        for _ in 0..8 {
            let Some(p) = self.pending_choice()? else {
                return Ok(());
            };
            let Some((seat, _)) = self.read()?.decision else {
                return Ok(());
            };
            let Some(answer) = self.sole_answer(a, &p)? else {
                return Ok(());
            };
            self.apply(usize::from(seat), Verb::Choose, vec![answer])?;
        }
        Ok(())
    }

    fn sole_answer(&mut self, a: &Act, p: &PendingChoice) -> Result<Option<Arg>, Refusal> {
        if p.topic == "permanent"
            && p.ckind == Some(ckind::OBJECT)
            && !p.done
            && let &[code] = p.choices.as_slice()
            && usize::try_from(code).is_ok_and(|c| c < self.case.labels.len())
            && !names(a, code)
        {
            return Ok(Some(Arg::Int(i64::from(code))));
        }
        if p.splice && p.done && !answers(a) {
            return Ok(Some(Arg::Word("done".into())));
        }
        // A payment or a cancel may be the answer to a "you may pay".
        if p.topic == "yesno"
            && p.ckind == Some(ckind::FLOW)
            && !answers(a)
            && !matches!(a, Act::Payment { .. } | Act::Cancel(_))
            && self.either_answer_is_the_same()
        {
            return Ok(Some(Arg::Word("no".into())));
        }
        Ok(None)
    }

    /// Whether `yes` and `no` at the open question leave the same state: two
    /// fresh games driven to this action, one answered each way. `false` when
    /// either cannot be driven or read.
    #[cold]
    #[inline(never)]
    fn either_answer_is_the_same(&mut self) -> bool {
        let after = |word: &str| {
            let mut probe = Driver::new(self.case, self.salt).ok()?;
            for (i, a) in self.case.actions[..self.at].iter().enumerate() {
                probe.act(i, a).ok()?;
            }
            probe.at = self.at;
            let (seat, _) = probe.read().ok()?.decision?;
            probe
                .apply(
                    usize::from(seat),
                    Verb::Choose,
                    vec![Arg::Word(word.into())],
                )
                .ok()?;
            probe.eng.state_blob()?.ok()
        };
        matches!((after("yes"), after("no")), (Some(y), Some(n)) if y == n)
    }

    /// The case names the sole opponent of `by` while that player is being
    /// asked an entry word (tribute, CR 702.104a): the engine chose them
    /// without asking. `true` when `value` was that.
    pub(super) fn sole_opponent_named(
        &mut self,
        by: usize,
        value: &Target,
    ) -> Result<bool, Refusal> {
        let Target::Player(q) = value else {
            return Ok(false);
        };
        if *q == by || self.case.labels.len() != 2 {
            return Ok(false);
        }
        let asked = self
            .pending_choice()?
            .is_some_and(|p| p.ckind == Some(ckind::WORD) && p.choices == [0, 1]);
        Ok(asked
            && self
                .read()?
                .decision
                .is_some_and(|d| usize::from(d.0) == *q))
    }

    /// An empty list at a copy's new target: it keeps the one it has
    /// (CR 707.10c). `true` when answered.
    pub(super) fn keep_copy_target(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "target" || p.done {
            return Ok(false);
        }
        let Some(kept) = self
            .eng
            .copy_kept_target()
            .filter(|k| p.choices.contains(k))
        else {
            return Ok(false);
        };
        self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(kept))])?;
        Ok(true)
    }
}
