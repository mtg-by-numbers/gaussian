//! `gx-scenario::vizier::sole`: questions with one possible answer, which the
//! engine and the suite ask at different places
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Expect, Seat, Verb, Zone};
use crate::run::engine::{ObjectRead, PendingChoice, ckind};
use crate::run::{Engine, Observed};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// Whether `a` answers a question of the engine's.
pub(super) fn answers(a: &Act) -> bool {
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

/// Whether `a` is an answer that names objects or players.
fn names_one(a: &Act) -> bool {
    matches!(a, Act::Choose { .. })
        || matches!(a, Act::ChooseMany { picks: PickList::Targets(ts), .. } if !ts.is_empty())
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
        if let Some((seat, _)) = self.read()?.decision
            && let Some(answer) = self.unanswered_by(usize::from(seat), a, p)
        {
            return Ok(Some(answer));
        }
        if let Some(one) = self.sole_pick(a, p)? {
            return Ok(Some(one));
        }
        // The exerted attackers come in one list; a single answer after it is
        // for what exerting did (CR 508.1g, 701.43d, 603.12).
        if p.exert.is_some() && matches!(a, Act::Choose { .. }) && self.after_a_list() {
            return Ok(Some(Arg::Word("no".into())));
        }
        // "Up to N targets" with some named is closed by the next action (CR 601.2c).
        if p.topic == "target" && p.done && !answers(a) && self.before().is_some_and(names_one) {
            return Ok(Some(Arg::Word("done".into())));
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

    /// The one object on offer, when `a` answers something else: a pick that
    /// has to be made (CR 101.3, 118.12), or one the case has said yes to
    /// (CR 608.2d). An optional pick nobody spoke of stays open.
    fn sole_pick(&mut self, a: &Act, p: &PendingChoice) -> Result<Option<Arg>, Refusal> {
        let &[code] = p.choices.as_slice() else {
            return Ok(None);
        };
        // A sole player to choose is answered above.
        if super::ordinals::slot_of(p, code).is_none() {
            return Ok(None);
        }
        let Some((seat, _)) = self.read()?.decision else {
            return Ok(None);
        };
        let object = p.ckind == Some(ckind::OBJECT) || p.ckind.is_none();
        let asked = match p.topic {
            "permanent" if object => !p.done || self.said_yes(seat),
            "library" => p.done && self.said_yes(seat),
            _ => false,
        };
        let named = match a {
            Act::Choose { value, .. } => std::slice::from_ref(value),
            Act::ChooseMany {
                picks: PickList::Targets(ts),
                ..
            } if !ts.is_empty() => ts.as_slice(),
            // A list, a number or a word is this question's own answer.
            _ if answers(a) => return Ok(None),
            _ => &[],
        };
        let slots = self.object_slots(named);
        let here = slots.iter().any(|&s| super::ordinals::offers(p, s));
        // One card for an instruction that asks kind by kind declines this kind (CR 608.2d).
        if asked && !here && p.done && matches!(a, Act::ChooseMany { .. }) {
            let (at, by) = (self.at, usize::from(seat));
            let kinds = self.probe().map(|mut q| q.pick_by_kinds(at, by, named));
            if matches!(kinds, Some(Ok(true))) {
                return Ok(None);
            }
        }
        Ok((asked && !here).then(|| Arg::Int(i64::from(code))))
    }

    fn before(&self) -> Option<&Act> {
        self.case.actions[..self.at]
            .iter()
            .rfind(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay))
    }

    /// Whether the case's last action was a yes of `seat`'s.
    fn said_yes(&self, seat: u8) -> bool {
        matches!(self.before(), Some(Act::ChooseWord { by, word, .. })
            if *by == usize::from(seat) && word.eq_ignore_ascii_case("true"))
    }

    fn after_a_list(&self) -> bool {
        matches!(self.before(), Some(Act::ChooseMany { .. }))
    }

    /// Whether `yes` and `no` at the open question leave the same state: two
    /// fresh games driven to this action, one answered each way. `false` when
    /// either cannot be driven or read.
    #[cold]
    #[inline(never)]
    fn either_answer_is_the_same(&mut self) -> bool {
        let after = |word: &str| {
            let mut probe = self.fresh().ok()?;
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
        let Some(p) = self.pending_choice()? else {
            return self.opponent_already_chosen(by, *q);
        };
        self.auto_choice.asked_player = true;
        let asked = p.ckind == Some(ckind::WORD) && p.choices == [0, 1];
        Ok(asked
            && self
                .read()?
                .decision
                .is_some_and(|d| usize::from(d.0) == *q))
    }

    /// Whether the permanent the line is for came in since the last action that
    /// is no answer and has recorded `q`, the only other player, as the one it
    /// chose without the engine having asked (CR 614.12). Said once.
    fn opponent_already_chosen(&mut self, by: usize, q: usize) -> Result<bool, Refusal> {
        let Ok(seat) = u8::try_from(q) else {
            return Ok(false);
        };
        let Act::Choose { of, .. } = &self.case.actions[self.at] else {
            return Ok(false);
        };
        let Some(handle) = self.handles.get(of).cloned() else {
            return Ok(false);
        };
        if self.auto_choice.asked_player || self.auto_choice.plus_one.contains_key(&handle) {
            return Ok(false);
        }
        let read = self.read()?;
        let slot = read.zones.iter().find_map(|z| {
            let here = z.0 == Zone::Battlefield;
            let mine = |o: &&ObjectRead| o.controller == by as u8 && o.handles.contains(&handle);
            here.then(|| z.2.iter().find(mine))
                .flatten()
                .map(|o| o.slot)
        });
        let Some(slot) = slot.filter(|s| !self.auto_choice.consumed_slots.contains(s)) else {
            return Ok(false);
        };
        let chose = Expect::ChosenPlayer(handle, Seat(seat));
        let is = self.eng.observe(&chose) == Observed::Holds;
        if is {
            self.auto_choice.consumed_slots.push(slot);
        }
        Ok(is)
    }

    /// An empty list at a spell's or copy's new target: leaves the target
    /// already there as it is, choosing it when listed or `DONE` when the
    /// engine offers `DONE` to keep an unlisted target (CR 115.7c-d, 707.10c).
    /// `true` when answered.
    pub(super) fn keep_copy_target(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "target" {
            return Ok(false);
        }
        let Some(kept) = self.eng.copy_kept_target() else {
            return Ok(false);
        };
        let arg = if let Some(code) = kept.filter(|k| p.choices.contains(k)) {
            Arg::Int(i64::from(code))
        } else if p.done {
            Arg::Word("done".into())
        } else {
            return Ok(false);
        };
        self.apply(by, Verb::Choose, vec![arg])?;
        Ok(true)
    }
}
