//! The questions a player answers as an ability is followed: what to sacrifice, to discard, to
//! put away.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Prompt, Thing, World, Zone};
use crate::proof::text::{Num, Who};

impl World {
    pub(super) fn pick(
        &mut self,
        s: usize,
        from: &[usize],
        n: i64,
        near: fn(&Thing) -> bool,
    ) -> Option<Vec<usize>> {
        let n = usize::try_from(n).ok()?;
        if from.is_empty() || n == 0 {
            return Some(Vec::new());
        }
        let picked: Vec<usize> = from.iter().rev().take(n).copied().collect();
        let not = (0..self.things.len())
            .filter(|i| near(&self.things[*i]) && !from.contains(i))
            .map(|i| self.handle(i))
            .collect();
        let ask = Ask {
            seat: s,
            offered: self.handles(from),
            not,
            answers: self.handles(&picked),
        };
        if from.len() <= n {
            self.asks.push(Prompt::Either(Vec::new(), vec![ask]));
        } else {
            self.push_ask(ask);
        }
        Some(picked)
    }

    /// Each player discards that many cards of their choice (CR 701.9a, 701.9b, 609.3).
    pub(super) fn discard(&mut self, w: &Who, n: &Num) -> Option<()> {
        let n = self.non_zero(self.num(n)?);
        let mut gone = Vec::new();
        for s in self.turn_order(w)? {
            let hand: Vec<usize> = (0..self.things.len())
                .filter(|i| self.things[*i].zone == Zone::Hand && self.things[*i].owner == s)
                .collect();
            if hand.len() as i64 + self.hand[s] <= n {
                if self.hand[s] == 0 && !hand.is_empty() {
                    gone.extend(self.pick(s, &hand, hand.len() as i64, |t| t.zone == Zone::Hand)?);
                } else {
                    self.yard[s] += self.hand[s];
                    self.hand[s] = 0;
                    gone.extend(hand);
                }
                continue;
            }
            (hand.len() as i64 >= n).then_some(())?;
            if hand.len() as i64 == n && n > 0 {
                // Every named card, but blank ones could go too: still a choice (CR 701.9a).
                let names = self.handles(&hand);
                self.push_ask(Ask {
                    seat: s,
                    offered: names.clone(),
                    not: Vec::new(),
                    answers: names,
                });
                gone.extend(hand);
            } else {
                gone.extend(self.pick(s, &hand, n, |t| t.zone == Zone::Hand)?);
            }
        }
        gone.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
    }

    /// Scry or surveil (CR 701.22a, 701.25a): the first card looked at goes away, the rest stay.
    pub(super) fn sort(&mut self, yard: bool, n: &Num) -> Option<()> {
        let n = usize::try_from(self.num(n)?).ok()?;
        ((1..=2).contains(&n) && self.deck.len() > n).then_some(())?;
        let top = self.deck.remove(0);
        let mut answers = vec![self.handle(top)];
        if n > 1 {
            answers.push("done".into());
        }
        let offered = self.handles(&[&[top][..], &self.deck[..n - 1]].concat());
        let not = vec![self.handle(self.deck[n - 1])];
        self.push_ask(Ask {
            seat: self.you,
            offered,
            not,
            answers,
        });
        if yard {
            self.put(top, Zone::Yard)
        } else {
            self.deck.push(top);
            Some(())
        }
    }
}
