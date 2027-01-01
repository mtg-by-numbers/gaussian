//! `gx-scenario::vizier::cancels`: `payment cancel` and `cancel decision`
//! beyond the plain decline ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::choice::three_way;
use super::payment::Prep;
use crate::dsl::{Arg, Verb};
use crate::run::engine::{Options, PaymentPending};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, COLOURS, Payment};
use gx_prog::spell::GENERIC;

impl Driver<'_> {
    /// The case's actions after `at`, directives aside.
    pub(super) fn later(&self, at: usize) -> impl Iterator<Item = &Act> {
        let rest = self.case.actions.get(at + 1..).unwrap_or(&[]);
        rest.iter()
            .filter(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay))
    }

    /// Whether `by`'s next action (directives aside) is a `payment cancel`.
    pub(super) fn next_cancels(&self, at: usize, by: usize) -> bool {
        self.later(at).next().is_some_and(|a| cancels(a, by))
    }

    /// Whether `by`'s next action (directives aside) is a choice.
    pub(super) fn picks_follow(&self, at: usize, by: usize) -> bool {
        self.later(at).next().is_some_and(|a| {
            matches!(a, Act::Choose { by: b, .. } | Act::ChooseMany { by: b, .. } | Act::ChooseOrdered { by: b, .. } if *b == by)
        })
    }

    /// Whether the next action (directives aside) is a `payment cancel`, whoever's.
    pub(super) fn next_declines(&self, at: usize) -> bool {
        matches!(
            self.later(at).next(),
            Some(Act::Payment {
                kind: Payment::Cancel,
                ..
            })
        )
    }

    /// [`Self::begin_pay`] for an activation; a mana ability whose payment the next
    /// line cancels opens one too: its window has to stay open to be given up (CR 605.3a, 602.2b, 734.1).
    pub(super) fn begin_activation_pay(
        &mut self,
        at: usize,
        by: usize,
        mana: bool,
    ) -> Result<Option<Prep>, Refusal> {
        let prep = self.begin_pay(at, by)?;
        if prep.is_some() || !mana || !self.next_cancels(at, by) {
            return Ok(prep);
        }
        let before = self.pool_of(by)?;
        self.eng.set_autopay(false);
        Ok(Some((by, before, true, [0; 6])))
    }

    /// Whether the case cancels a payment of `by`'s and then has them attack:
    /// the attack at `at` only led up to that payment (CR 118.12).
    pub(super) fn attack_follows_cancel(&self, at: usize, by: usize) -> bool {
        let mut next = self.later(at);
        next.next().is_some_and(|a| cancels(a, by))
            && matches!(next.next(), Some(Act::Attack { by: b, .. }) if *b == by)
    }

    /// After a commit, a cost leg with one possible object, such as revealing
    /// the card itself, is paid with the rest (CR 602.2b, 601.2h).
    pub(super) fn close_sole_legs(&mut self, by: usize, kind: &Payment) -> Result<(), Refusal> {
        if *kind == Payment::Commit && self.cost_stage_pending()? {
            self.close_cost_stage(by, true)?;
        }
        Ok(())
    }

    /// Whether a `payment cancel` of `by`'s backs out of an activation (CR 602.2b,
    /// 734.1): its cost stage is open, or its mana window is and can still be paid
    /// (the engine offers to give a window up only when it cannot be). The cost that
    /// follows a payment nobody could make is not one.
    pub(super) fn backs_out(&mut self, by: usize) -> Result<bool, Refusal> {
        if self.auto_declined {
            return Ok(false);
        }
        match self.pay_state()? {
            PaymentPending::Window { seat, abandon, .. } => {
                Ok(!abandon && usize::from(seat) == by && self.begun_at().is_some())
            }
            PaymentPending::None => self.cost_stage_pending(),
            PaymentPending::Ask(_) => Ok(false),
        }
    }

    /// The activation, with no cost object named, that the action under way follows.
    fn begun_at(&self) -> Option<usize> {
        self.case.actions[..self.at]
            .iter()
            .rposition(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay))
            .filter(|&i| {
                matches!(&self.case.actions[i], Act::Activate { costs, .. } if costs.is_empty())
            })
    }

    /// Backs out of an activation whose cost is still being chosen (CR 602.2b,
    /// 734.1). The engine takes no such answer once the cost asks for an
    /// object, so the game is played again up to that activation.
    pub(super) fn back_out(&mut self, by: usize) -> Result<(), Refusal> {
        let first = self.cancel(by);
        let Err(e) = first else { return first };
        let at = self.at;
        let Some(begun) = self
            .begun_at()
            .filter(|&i| matches!(&self.case.actions[i], Act::Activate { by: b, .. } if *b == by))
        else {
            return Err(e);
        };
        let mut again = self.fresh()?;
        for (i, a) in self.case.actions[..begun].iter().enumerate() {
            again.act(i, a)?;
        }
        again.at = at;
        *self = again;
        Ok(())
    }

    /// Whether a unit of `colour` may pay symbol `n` (from 0, in printed order:
    /// the generic mana, then the colours) of the spell being cast
    /// (CR 107.4a, 107.4b, 601.2h). A whole generic number above one is one
    /// symbol of several units, so a case that counts past it is refused by name.
    pub(super) fn pays_requirement(
        &mut self,
        at: usize,
        by: usize,
        colour: &str,
        n: u32,
    ) -> Result<(), Refusal> {
        let no = || Refusal::unsupported("action:payment-spend-for", "for");
        let cast = self.case.actions[..at].iter().rev().find_map(|a| match a {
            Act::BeginCast { by: b, card } | Act::Cast { by: b, card, .. } if *b == by => {
                Some(card.clone())
            }
            _ => None,
        });
        let Arg::Handle(h) = self.handle(&cast.ok_or_else(no)?)? else {
            return Err(no());
        };
        let pips = (self.eng.printed_pips(&h, 0, None).flatten()).ok_or_else(no)?;
        if pips[GENERIC] > 1 {
            return Err(no());
        }
        let generic = usize::from(pips[GENERIC]);
        let mut symbols = (0..COLOURS.len()).flat_map(|t| core::iter::repeat_n(t, pips[t].into()));
        let n = n as usize;
        if n < generic {
            return Ok(());
        }
        match symbols.nth(n - generic) {
            Some(t) if COLOURS[t] == colour => Ok(()),
            Some(_) => Err(Refusal::illegal("that mana cannot pay that symbol")),
            None => Err(Refusal::illegal("no such symbol in the cost")),
        }
    }

    /// `cancel decision`: at a three-way option list the decline arm answers
    /// it, at an amount to pay `0` does, and anywhere else the engine's own
    /// cancel applies (CR 608.2d, 118.12); a copy keeps its target (CR 707.10c).
    pub(super) fn cancel_or_decline(&mut self, by: usize) -> Result<(), Refusal> {
        match self.pending_choice()? {
            Some(p) if three_way(&p) => self.apply(by, Verb::Choose, vec![Arg::Int(2)]),
            // "One or more" is declined by name (CR 107.14).
            Some(p) if p.options == Some(Options::Payment) && p.done => {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])
            }
            Some(p) if p.options == Some(Options::Payment) => {
                self.apply(by, Verb::Choose, vec![Arg::Int(0)])
            }
            _ if self.keep_copy_target(by)? => Ok(()),
            None if self.keeps_a_copy(by)? => Ok(()),
            _ => self.cancel(by),
        }
    }
}

fn cancels(a: &Act, by: usize) -> bool {
    matches!(a, Act::Payment { by: p, kind: Payment::Cancel } if *p == by)
}
