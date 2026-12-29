//! `gx-server::session::divide`: how a seat is asked to divide a creature's combat damage (CR 510.1c, 510.1d).
//!
//! The engine asks one amount for each creature that may take some, in the order of its block pairs, which is that of
//! the slots. Where the seat does not know one of those creatures, the first question would tell it which of them has
//! the lower slot, and so which card it is (CR 708.5). So the session asks in the order of the numbers the seat was
//! told ([`crate::view::Numbers`]), keeps the amounts, and answers the engine's own questions in the engine's order once
//! the division is settled. Which divisions are legal does not depend on the order: the amounts add up to the damage,
//! or each creature has lethal damage and the rest goes past them (CR 702.19b).
//!
//! The record holds the engine's answers alone. A game resumed in the middle of such a division asks it again from its
//! start; the question says how many amounts were given, so the seat sees that.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::DecisionKind;
use gx_core::control::combat::assign::{self, Division, Over};
use gx_core::legal::{arg_of, class, class_of, code};
use gx_view::ce::part::Program;

use super::{Posed, Refusal, Session, State};
use crate::record;
use crate::view;

/// The question for one amount of a division.
pub(super) struct Sharing {
    division: Division,
    /// Whom it is divided among, as places in [`Division::blockers`], in the order the seat is asked.
    order: Vec<usize>,
    /// The amounts given, in that order.
    given: Vec<u32>,
    /// Whether the session asks in an order of its own, and keeps the amounts until all are given.
    pub(super) own: bool,
}

impl Sharing {
    /// The creature in place `k` of the order; past the last, the planeswalker that the rest is shared with (CR 702.19c).
    fn creature(&self, k: usize) -> Option<u32> {
        let Some(&at) = self.order.get(k) else {
            return match self.division.over {
                Over::Walker(to) => Some(to),
                _ => None,
            };
        };
        self.division.blockers.get(at).copied()
    }

    /// The fewest and the most the next creature may take, as the engine bounds them (`combat::assign`): the last takes
    /// what is left, or, with trample while every other has lethal damage, its own lethal at least (CR 702.19b).
    fn next(&self) -> Option<(u32, u32)> {
        let lethal = |k: usize| {
            let at = self.order.get(k)?;
            self.division.lethal.get(*at).copied()
        };
        let k = self.given.len();
        let need = lethal(k)?;
        let left = self.division.total.saturating_sub(self.given.iter().sum());
        let mut all = self.given.iter().enumerate();
        let past = self.division.over != Over::None
            && all.all(|(i, &n)| lethal(i).is_some_and(|need| n >= need));
        Some(match k + 1 == self.order.len() {
            false => (0, left),
            true if past => (need.min(left), left),
            true => (left, left),
        })
    }

    /// The amount given to the creature in place `at` of [`Division::blockers`].
    fn amount(&self, at: usize) -> Option<u32> {
        let k = self.order.iter().position(|&x| x == at)?;
        self.given.get(k).copied()
    }

    /// The question as the seat is told it: whom it is about, how many it asks about later, and what was given.
    pub(super) fn about(&self) -> Option<view::About> {
        let k = self.given.len();
        let given = self.given.iter().enumerate();
        Some(view::About {
            object: self.creature(k)?,
            later: self.order.len().saturating_sub(k + 1),
            given: given
                .filter_map(|(i, &n)| Some((self.creature(i)?, n)))
                .collect(),
        })
    }
}

impl<P: Program> Session<P> {
    /// The posed question for an amount of combat damage, as its seat is asked it; `None` for every other decision.
    /// So it is for more than 32 blockers of one attacker (`DIVISION_MAX`): the engine's own order is asked then, with
    /// no word of whom an amount goes to, and it can tell something about blockers the seat doesn't know.
    pub(super) fn sharing(&mut self) -> Option<Sharing> {
        let State::Posed(p) = &self.state else {
            return None;
        };
        let d = p.decision;
        if d.kind != DecisionKind::Choose {
            return None;
        }
        let open = self.live(|cx| Ok(cx.frame(d.frame).and_then(|f| assign::division(cx, f))));
        let division = open.ok().flatten()?;
        let among = division.blockers.get(..division.n)?;
        let slots: Vec<u16> = among.iter().map(|&o| o as u16).collect();
        // Past the creatures only the planeswalker's amount is open (CR 702.19c): what each was given is told in the
        // order it was asked in.
        let past = division.current >= slots.len();
        let begun = division.current > 0 || division.chosen.iter().any(Option::is_some);
        let told = view::unknown_order(&mut self.g, &self.nums, d.answerer, &slots);
        Some(match told.filter(|o| o.len() > 1 && (past || !begun)) {
            Some(order) if past => Sharing {
                given: (order.iter())
                    .map(|&at| division.chosen.get(at).copied().flatten().unwrap_or(0))
                    .collect(),
                division,
                order,
                own: false,
            },
            Some(order) => Sharing {
                division,
                order,
                given: self.shares.clone(),
                own: true,
            },
            None => Sharing {
                division,
                order: (0..slots.len()).collect(),
                given: (division.chosen.iter().take(division.current))
                    .map(|n| n.unwrap_or(0))
                    .collect(),
                own: false,
            },
        })
    }

    /// The posed decision `p` as its seat is told it: with the amounts of a division the session asks itself.
    pub(super) fn as_shared(&mut self, p: &Posed) -> (Posed, Option<view::About>) {
        let mut p = p.clone();
        let Some(s) = self.sharing() else {
            return (p, None);
        };
        if let Some((lo, hi)) = s.next().filter(|_| s.own) {
            p.codes = (lo..=hi).map(|n| code(class::CHOOSE, n)).collect();
        }
        (p, s.about())
    }

    /// Seat `seat`'s answer `id` to a question of a division the session asks itself: the next question of it, or, once
    /// it is settled, the engine's answers.
    pub(super) fn share(&mut self, seat: u8, mut s: Sharing, id: u32) -> Result<(), Refusal> {
        let n = arg_of(id);
        let listed = |(lo, hi): (u32, u32)| class_of(id) == class::CHOOSE && (lo..=hi).contains(&n);
        if !s.next().is_some_and(listed) {
            return Err(Refusal::NotListed { id });
        }
        s.given.push(n);
        while let Some((lo, hi)) = s.next() {
            if lo < hi {
                // Another decision to the seat, of which the engine and the record know nothing.
                self.shares = s.given;
                if let Some(n) = self.asked.get_mut(usize::from(seat)) {
                    *n += 1;
                }
                self.pose_again();
                return Ok(());
            }
            s.given.push(lo);
        }
        let snap = self.snap();
        let (mut rows, mut at) = (Vec::new(), None);
        while let Some(now) = self.sharing().map(|x| x.division) {
            // The engine asks only for what is open, one creature behind another.
            let on = now.attacker == s.division.attacker && Some(now.current) > at;
            let Some(n) = s.amount(now.current).filter(|_| on) else {
                break;
            };
            at = Some(now.current);
            let id = code(class::CHOOSE, n);
            if let Err(e) = self.apply_one(seat, DecisionKind::Choose, id) {
                self.restore(snap);
                return Err(e);
            }
            rows.push(record::Row::answer(id, self.log.hash));
        }
        self.close(snap, rows)
    }
}
