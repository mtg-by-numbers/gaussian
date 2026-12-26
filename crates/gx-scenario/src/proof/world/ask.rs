//! The questions a player answers as an ability is followed: what to sacrifice, to discard, to
//! put away.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Thing, World, Zone};
use crate::proof::text::{Num, Who};

impl World {
    /// Seat `s` picks `n` of `from`, the last ones, when there is a choice to make.
    pub(super) fn pick(
        &mut self,
        s: usize,
        from: &[usize],
        n: i64,
        near: fn(&Thing) -> bool,
        forced: bool,
    ) -> Option<Vec<usize>> {
        let n = usize::try_from(n).ok()?;
        // A sacrifice is asked for even when there is only one way to do it.
        if from.is_empty() || n == 0 || (from.len() <= n && !forced) {
            return Some(if n == 0 { Vec::new() } else { from.to_vec() });
        }
        let name = |i: usize| format!("@{}", self.things[i].tag);
        let picked: Vec<usize> = from.iter().rev().take(n).copied().collect();
        let not = (0..self.things.len()).filter(|i| near(&self.things[*i]) && !from.contains(i));
        self.asks.push(Ask {
            seat: s,
            offered: from.iter().map(|i| name(*i)).collect(),
            not: not.map(name).collect(),
            answers: picked.iter().map(|i| name(*i)).collect(),
        });
        Some(picked)
    }

    /// Each player discards that many cards of their choice (CR 701.9a, 701.9b).
    pub(super) fn discard(&mut self, w: &Who, n: &Num) -> Option<()> {
        let n = self.num(n)?;
        let mut gone = Vec::new();
        for s in self.turn_order(w)? {
            let hand: Vec<usize> = (0..self.things.len())
                .filter(|i| self.things[*i].zone == Zone::Hand && self.things[*i].owner == s)
                .collect();
            // Drawn blank cards have no handle: a choice among them cannot be written.
            let all = hand.len() as i64 + self.hand[s];
            let noted = self.more.now.is_some();
            if all <= n && !noted {
                self.yard[s] += self.hand[s];
                self.hand[s] = 0;
                gone.extend(hand);
                continue;
            }
            (hand.len() as i64 >= n && (!noted || self.hand[s] == 0)).then_some(())?;
            let mut v = self.pick(
                s,
                &hand,
                n.min(hand.len() as i64),
                |t| t.zone == Zone::Hand,
                noted,
            )?;
            if !noted && hand.len() as i64 == n && n > 0 {
                // Every named card, but blank ones could go too: still a choice.
                let name = |i: &usize| format!("@{}", self.things[*i].tag);
                let names: Vec<String> = hand.iter().map(name).collect();
                self.asks.push(Ask {
                    seat: s,
                    offered: names.clone(),
                    not: Vec::new(),
                    answers: names,
                });
                v = hand;
            }
            gone.extend(v);
        }
        gone.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
    }

    /// Scry or surveil (CR 701.22a, 701.25a): the first card looked at goes away, the rest stay.
    pub(super) fn sort(&mut self, yard: bool, n: &Num) -> Option<()> {
        let n = usize::try_from(self.num(n)?).ok()?;
        ((1..=2).contains(&n) && self.deck.len() > n).then_some(())?;
        let top = self.deck.remove(0);
        let mut answers = vec![format!("@{}", self.things[top].tag)];
        let name = |i: &usize| format!("@{}", self.things[*i].tag);
        if n > 1 {
            answers.push("done".into());
        }
        let offered = std::iter::once(&top)
            .chain(&self.deck[..n - 1])
            .map(name)
            .collect();
        self.asks.push(Ask {
            seat: self.you,
            offered,
            not: vec![name(&self.deck[n - 1])],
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
