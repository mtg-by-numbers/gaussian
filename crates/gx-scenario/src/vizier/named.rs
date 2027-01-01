//! `gx-scenario::vizier::named`: which question an answer of the case is for, where the engine
//! asks in another order or in other words than the suite
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::pay_pick::chooser;
use super::sole::answers;
use crate::dsl::{Arg, Verb};
use crate::run::engine::PendingChoice;
use gx_core::legal::operand::OBJECT_BASE;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// What `a` names, when it is an answer of `by`'s with an object or a player in it.
fn named(a: Option<&Act>, by: usize) -> Option<&[Target]> {
    match a? {
        Act::Choose { by: b, value, .. } if *b == by => Some(std::slice::from_ref(value)),
        Act::ChooseMany {
            by: b,
            picks: PickList::Targets(ts),
        } if *b == by && !ts.is_empty() => Some(ts),
        _ => None,
    }
}

impl Driver<'_> {
    /// Before the answer `a` of another player: what `seat` is asked and the case has no answer
    /// for. All the permanents on offer where that many are needed or more, so that nothing is
    /// left to choose (CR 101.3, 101.4); or an optional cost of the spell that `seat` began to
    /// cast, which the case speaks of after the other player's answer or not at all (CR 601.2b).
    pub(super) fn unanswered_by(&mut self, seat: usize, a: &Act, p: &PendingChoice) -> Option<Arg> {
        if chooser(a).is_none_or(|by| by == seat) {
            return None;
        }
        if p.kick && self.begun && p.choices.first() == Some(&0) {
            return Some(Arg::Int(self.optional_cost_said(seat)));
        }
        let all = p.topic == "permanent"
            && !p.done
            && p.required > 0
            && p.choices.len() <= usize::from(p.required);
        let speaks =
            (self.later(self.at).take_while(|a| answers(a))).any(|a| chooser(a) == Some(seat));
        (all && !speaks)
            .then(|| p.choices.first().map(|&c| Arg::Int(i64::from(c))))
            .flatten()
    }

    /// 1 when the caster says yes in the answers that follow, and that answer is then given; else 0.
    fn optional_cost_said(&mut self, seat: usize) -> i64 {
        let rest = self.case.actions.iter().enumerate().skip(self.at + 1);
        let said = rest
            .take_while(|(_, a)| answers(a) || matches!(a, Act::Checkpoint | Act::AssertReplay))
            .find_map(|(i, a)| match a {
                Act::ChooseWord { by, word, .. } if *by == seat && !self.said.contains(&i) => {
                    let yes = word.eq_ignore_ascii_case("true");
                    (yes || word.eq_ignore_ascii_case("false")).then_some((i, yes))
                }
                _ => None,
            });
        let Some((i, yes)) = said else {
            return 0;
        };
        self.said.push(i);
        i64::from(yes)
    }

    /// Whether the way to pay after the first `before` takes the objects `named`: it lists them,
    /// or takes the one card it can with no question. `None` when there is no such way.
    pub(super) fn way_takes(&self, by: usize, named: &[Target], before: usize) -> Option<bool> {
        let mut probe = self.probe()?;
        let slots = probe.object_slots(named);
        let here = probe.zones_of(&slots);
        for word in std::iter::repeat_n("no", before).chain(["yes"]) {
            if !probe.pay_ask_for(by).ok()? {
                return None;
            }
            probe
                .apply(by, Verb::Choose, vec![Arg::Word(word.into())])
                .ok()?;
        }
        let slots = probe.object_slots(named);
        let list =
            (probe.pending_choice().ok()?).filter(|p| matches!(p.topic, "permanent" | "hand"));
        let Some(p) = list else {
            return Some(probe.zones_of(&slots) != here);
        };
        Some(!slots.is_empty() && slots.iter().all(|&s| super::ordinals::offers(&p, s)))
    }

    /// The engine's way to forage that the suite numbers `n` (from 0): the suite counts the Food first and
    /// the three cards second, the engine asks for the cards first (CR 701.61a). `None` when the open
    /// payment is no forage, or for the number past both.
    #[cold]
    #[inline(never)]
    pub(super) fn forage_way(&self, by: usize, n: usize) -> Option<usize> {
        match (self.exiles_three(by, 0)?, n) {
            (true, 0) => Some(1),
            (true, 1) => Some(0),
            _ => None,
        }
    }

    /// Whether the open payment is a forage whose first way, the three cards, can be paid.
    pub(super) fn forage_asked(&self, by: usize) -> bool {
        self.exiles_three(by, 0) == Some(true)
    }

    /// Whether the way to pay after the first `before` exiles three cards from a graveyard: it lists the
    /// cards there, or takes the only three. `None` when there is no such way.
    fn exiles_three(&self, by: usize, before: usize) -> Option<bool> {
        let mut probe = self.probe()?;
        for word in std::iter::repeat_n("no", before).chain(["yes"]) {
            if !probe.pay_ask_for(by).ok()? {
                return None;
            }
            if word == "no" {
                (probe.apply(by, Verb::Choose, vec![Arg::Word(word.into())])).ok()?;
            }
        }
        let yard = probe.yard_slots()?;
        (probe.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])).ok()?;
        let left = probe.yard_slots()?;
        if yard.len() == left.len() + 3 {
            return Some(true);
        }
        let p = probe.pending_choice().ok()??;
        let slot = p.choices.first().and_then(|c| c.checked_sub(OBJECT_BASE));
        Some(p.required == 3 && slot.is_some_and(|s| left.contains(&(s as usize))))
    }

    /// The slots of the cards in the graveyards.
    fn yard_slots(&mut self) -> Option<Vec<usize>> {
        let r = self.read().ok()?;
        let yards = (r.zones.iter()).filter(|z| z.0 == crate::dsl::Zone::Graveyard);
        Some(yards.flat_map(|z| z.2.iter().map(|o| o.slot)).collect())
    }

    /// Whether an empty list is for a target word that the engine passed over because nothing
    /// could be its target (CR 601.2c, 603.3d): such a word is there, and the case's next answer
    /// names what the open question offers. Once for each such word.
    pub(super) fn word_passed_over(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(p) = (self.pending_choice()?).filter(|p| p.topic == "target" && p.done) else {
            return Ok(false);
        };
        let Some(next) = named(self.later(self.at).next(), by).map(<[Target]>::to_vec) else {
            return Ok(false);
        };
        let slots = self.object_slots(&next);
        let offered =
            slots.len() == next.len() && slots.iter().all(|&s| super::ordinals::offers(&p, s));
        // After a word the case itself left empty, the two cannot be told apart.
        let words = &self.auto_choice.words;
        if !offered || words.closed || self.eng.target_words_without_one() <= words.passed {
            return Ok(false);
        }
        self.auto_choice.words.passed += 1;
        Ok(true)
    }

    /// Whether the case's next action names the targets of a copy just made, which the engine asked
    /// nothing for: the stack is not settled past that copy.
    pub(super) fn copy_named_next(&mut self, at: Option<usize>) -> Result<bool, Refusal> {
        let next = at.and_then(|at| self.later(at).next());
        let Some(by) = next.and_then(chooser) else {
            return Ok(false);
        };
        let Some(ts) = named(next, by).map(<[Target]>::to_vec) else {
            return Ok(false);
        };
        Ok(self.at_priority()? && self.copy_with_only_targets(by, &ts).is_some())
    }

    /// A list for the copies of a spell: their order, or the new targets of the one asked about
    /// (CR 707.10c, 707.10d).
    pub(super) fn answers_for_copies(
        &mut self,
        by: usize,
        targets: &[Target],
    ) -> Result<bool, Refusal> {
        Ok(self.order_copies_by_target(by, targets)? || self.choose_for_copy(by, targets)?)
    }

    /// The order of a spell's copies, given as the target of each (CR 707.10d): the engine asks for
    /// it by place. Nothing is answered unless every copy waiting is named, each once.
    fn order_copies_by_target(&mut self, by: usize, targets: &[Target]) -> Result<bool, Refusal> {
        let copies = (self.eng.copy_order_targets())
            .map_err(|e| Refusal::fault(format!("reading copy order: {e}")))?;
        let Some(copies) = copies.filter(|c| c.len() == targets.len()) else {
            return Ok(false);
        };
        let Some(slots) = self.target_slots(targets) else {
            return Ok(false);
        };
        let mut args = vec![Arg::Word("ordered-ordinals".into())];
        for slot in slots {
            let Some(i) = copies.iter().position(|t| *t == Some(slot)) else {
                return Ok(false);
            };
            args.push(Arg::Int(i as i64 + 1));
        }
        self.apply(by, Verb::Choose, args)?;
        Ok(true)
    }

    /// Whether `by` names the targets of a copy of theirs that the engine asked nothing for,
    /// because each has one legal answer, the one it has (CR 707.10c). The copy was made since the
    /// last action that is no answer, the rules code's own list holds that one alone, and the
    /// copy's own targets are the very ones named. Once for each copy.
    pub(super) fn names_a_copys_only_targets(
        &mut self,
        by: usize,
        named: &[Target],
    ) -> Result<bool, Refusal> {
        let copy = self.copy_with_only_targets(by, named);
        self.auto_choice.copies.extend(copy);
        Ok(copy.is_some())
    }

    /// Whether `by` leaves the targets of a new copy of theirs that the engine asked nothing for, because there is
    /// nothing else to choose (CR 707.10c). Once for each copy.
    pub(super) fn keeps_a_copy(&mut self, by: usize) -> Result<bool, Refusal> {
        let copies = self.eng.copies_on_stack(by as u8);
        let new = copies
            .into_iter()
            .find(|c| !self.auto_choice.copies.contains(c));
        self.auto_choice.copies.extend(new);
        Ok(new.is_some() && self.at_priority()?)
    }

    /// The list `named` where the engine asks for the new targets of a copy (CR 707.10c): each
    /// name goes to the target asked about. What the engine passed over on the way had nothing
    /// else to choose, and the copy has to have the very target named there. `false`: no copy is
    /// asked about, or the list is as long as the questions.
    fn choose_for_copy(&mut self, by: usize, named: &[Target]) -> Result<bool, Refusal> {
        let Some((copy, _)) = self.eng.copy_asked().filter(|_| named.len() > 1) else {
            return Ok(false);
        };
        let whole = (self.probe()).is_some_and(|mut p| p.choose_targets(by, named, false).is_ok());
        if whole {
            return Ok(false);
        }
        let mut asked = Vec::with_capacity(named.len());
        while let Some((_, i)) = self.eng.copy_asked().filter(|c| c.0 == copy) {
            let one = named.get(i).filter(|_| !asked.contains(&i));
            let one = one.ok_or_else(|| Refusal::illegal("the case names no target there"))?;
            let arg = self.target(one)?;
            self.apply(by, Verb::Choose, vec![arg])?;
            asked.push(i);
        }
        let want = self.operands(named);
        if want.is_none() || self.eng.only_targets_of_copy(copy, &asked) != want {
            return Err(Refusal::illegal("the copy has another target there"));
        }
        self.auto_choice.copies.push(copy);
        let slots = self.object_slots(named);
        self.note_explicit_slots(&slots);
        Ok(true)
    }

    fn copy_with_only_targets(&mut self, by: usize, named: &[Target]) -> Option<u32> {
        let want = self.operands(named)?;
        let copies = self.eng.copies_on_stack(by as u8);
        copies.into_iter().find(|copy| {
            !self.auto_choice.copies.contains(copy)
                && self.eng.only_targets_of_copy(*copy, &[]).as_ref() == Some(&want)
        })
    }

    /// What `named` names, as `CHOOSE` operands.
    fn operands(&mut self, named: &[Target]) -> Option<Vec<u32>> {
        let mut want = Vec::with_capacity(named.len());
        for t in named {
            let code = match t {
                Target::Player(p) => u32::try_from(*p).ok(),
                Target::Object(_) => (self.object_slots(std::slice::from_ref(t)).first())
                    .and_then(|&s| u32::try_from(s).ok())
                    .map(|s| OBJECT_BASE + s),
            };
            want.push(code?);
        }
        Some(want)
    }
}

/// The target words of the open announcement that the case left empty.
#[derive(Default)]
pub(super) struct Words {
    /// Those the engine had passed over.
    passed: usize,
    /// Whether the case ended one the engine asked for.
    pub(super) closed: bool,
}
