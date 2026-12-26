//! Looking at cards, searching, choosing, shuffling and putting cards in order.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, World, Zone};
use crate::proof::text::{Filt, Many, Note, Op, Sel, Who};

/// Whether what `o` chooses is only tapped, or untapped, by the next instruction: a permanent that
/// is so already cannot be chosen for it (CR 608.2d, 701.26a, 701.26b).
pub(super) fn turned(o: &Op, then: &[Op]) -> Option<bool> {
    let Op::Noted(r, all) = o else { return None };
    let (Some(Op::Choose(..)), Some(next)) = (all.first(), then.first()) else {
        return None;
    };
    let tap = match next {
        Op::Noted(_, ops) => ops.first()?,
        next => next,
    };
    match tap {
        Op::Tap(Sel::Of(Note::Chosen, n), on) if n == r => Some(*on),
        _ => None,
    }
}

/// A choice a player may also leave: it is one question, not two (CR 608.2d).
pub(super) fn optional(ops: &[Op]) -> Option<Vec<Op>> {
    let (first, rest) = ops.split_first()?;
    let free = |o: &Op| match o {
        Op::Choose(w, Many::Can(n), s) if *w == Who::You => {
            Some(Op::Choose(w.clone(), Many::UpTo(n.clone()), s.clone()))
        }
        _ => None,
    };
    let first = match first {
        Op::Noted(r, ops) => match &ops[..] {
            [o] => Op::Noted(*r, vec![free(o)?]),
            _ => return None,
        },
        o => free(o)?,
    };
    Some(std::iter::once(first).chain(rest.iter().cloned()).collect())
}

impl World {
    pub(super) fn handle(&self, i: usize) -> String {
        format!("@{}", self.things[i].tag)
    }

    /// The instructions about cards and choices.
    pub(super) fn library_step(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::See(s) => {
                if let Sel::Hand(w, _) = s {
                    // Drawn blank cards have no handle.
                    (self.total(&self.hand, w)? == 0).then_some(())?;
                }
                let v = self.sel(s)?;
                self.note(Note::Seen, &v);
                Some(())
            }
            Op::Choose(w, m, s) => {
                let seat = self.one_seat(w)?;
                if let Sel::Hand(w, _) = s {
                    (self.total(&self.hand, w)? == 0).then_some(())?;
                }
                let mut from = self.sel(s)?;
                if let Some(on) = self.more.next {
                    from.retain(|i| self.things[*i].tapped != on);
                }
                let v = self.choice(seat, &from, m)?;
                self.note(Note::Chosen, &v);
                Some(())
            }
            Op::Search(w, m, f) => self.search(w, m, f),
            Op::Shuffle(w, out) => {
                let out = match out {
                    Some(s) => self.sel(s)?,
                    None => Vec::new(),
                };
                let order = self.turn_order(w)?;
                order.into_iter().try_for_each(|s| self.shuffle(s, &out))
            }
            Op::Order(s, top, random) => self.order(s, *top, *random),
            Op::Drop(s) => {
                let v = self.sel(s)?;
                let held = |i: &usize| self.things[*i].zone == Zone::Hand;
                v.iter().all(held).then_some(())?;
                v.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
            }
            _ => None,
        }
    }

    /// Seat `s` chooses `m` of `from`, the last ones; nothing is asked where there is nothing to
    /// choose.
    pub(super) fn choice(&mut self, s: usize, from: &[usize], m: &Many) -> Option<Vec<usize>> {
        let (n, free) = match m {
            Many::Can(n) => (self.num(n)?, false),
            Many::UpTo(n) => (self.num(n)?, true),
            Many::Any => (2, true),
        };
        let n = usize::try_from(n).ok()?;
        if from.is_empty() || n == 0 || (!free && from.len() <= n) {
            let all = if n == 0 { Vec::new() } else { from.to_vec() };
            return Some(all);
        }
        let v: Vec<usize> = from.iter().rev().take(n).copied().collect();
        let done = "done".to_string();
        let mut offered: Vec<String> = from.iter().map(|i| self.handle(*i)).collect();
        // Whatever stands where the choice is made and cannot be chosen.
        let near = |i: &usize| {
            let t = &self.things[*i];
            let there = from.iter().any(|k| self.things[*k].zone == t.zone);
            there && t.zone != Zone::Stack && !from.contains(i)
        };
        let mut not: Vec<String> = (0..self.things.len())
            .filter(near)
            .map(|i| self.handle(i))
            .collect();
        if free { &mut offered } else { &mut not }.push(done.clone());
        let mut answers: Vec<String> = v.iter().map(|i| self.handle(*i)).collect();
        if *m == Many::Any && from.len() > n {
            answers.push(done);
        }
        self.asks.push(Ask {
            seat: s,
            offered,
            not,
            answers,
        });
        Some(v)
    }

    /// Looks for cards in one's own library (CR 701.23a, 701.23b): a player may fail to find.
    fn search(&mut self, w: &Who, m: &Many, f: &Filt) -> Option<()> {
        let s = self.one_seat(w)?;
        (s == self.you && self.more.fog.is_empty()).then_some(())?;
        let all = self.deck.clone();
        let mut from = Vec::new();
        for i in &all {
            if self.is(*i, f)? {
                from.push(*i);
            }
        }
        (!from.is_empty()).then_some(())?;
        // A card with any quality is found when there is one: no stated quality (CR 701.23d).
        let m = match m {
            Many::Can(n) if *f != Filt::Any => Many::UpTo(n.clone()),
            m => m.clone(),
        };
        let v = self.choice(s, &from, &m)?;
        self.note(Note::Seen, &all);
        self.note(Note::Chosen, &v);
        Some(())
    }

    /// Shuffles a library (CR 701.24a). Chance turns it upside down: the tape says so.
    fn shuffle(&mut self, s: usize, out: &[usize]) -> Option<()> {
        let n = if s == self.you {
            let fog = std::mem::take(&mut self.more.fog);
            let known = fog.is_empty();
            let (stay, mut mix): (Vec<usize>, Vec<usize>) =
                self.deck.iter().partition(|i| out.contains(i));
            mix.extend(fog);
            mix.reverse();
            let n = mix.len();
            // What stays out of it is put away by the next instruction.
            self.deck = stay;
            if known {
                self.deck.extend(mix);
            } else {
                self.more.fog = mix;
            }
            n
        } else {
            let named = |t: &&super::Thing| t.zone == Zone::Library && t.owner == s;
            let named = self.things.iter().filter(named).count();
            usize::try_from(self.library[s]).ok()? + named
        };
        (n > 1).then_some(())?;
        let order: Vec<String> = (1..=n).rev().map(|k| k.to_string()).collect();
        self.more
            .tape
            .push(format!("tape shuffle p{s} {}", order.join(" ")));
        Some(())
    }

    /// Puts cards into their owners' libraries, which are then shuffled (CR 701.24a).
    pub(super) fn shuffled_in(&mut self, v: &[usize]) -> Option<()> {
        let mut owners: Vec<usize> = v.iter().map(|i| self.things[*i].owner).collect();
        owners.sort_by_key(|s| (s + 4 - self.you) % 4);
        owners.dedup();
        (!owners.is_empty()).then_some(())?;
        for i in v {
            self.put(*i, Zone::Library)?;
            if self.things[*i].owner == self.you {
                self.deck.push(*i);
            }
        }
        owners.into_iter().try_for_each(|s| self.shuffle(s, &[]))
    }

    /// Puts cards of the caster's library on its top or bottom, in an order the caster chooses
    /// or chance gives (CR 401.4).
    fn order(&mut self, s: &Sel, top: bool, random: bool) -> Option<()> {
        let v = self.sel(s)?;
        let held = |i: &usize| self.things[*i].zone == Zone::Library;
        (v.iter().all(held) && self.more.fog.is_empty()).then_some(())?;
        self.deck.retain(|i| !v.contains(i));
        let Some((last, first)) = v.split_first() else {
            return Some(());
        };
        if random && !first.is_empty() {
            (!top).then_some(())?;
            for k in (2..=v.len()).rev() {
                self.more.tape.push(format!("tape pick {k} 0"));
            }
            self.more.fog = v;
            return Some(());
        }
        if !first.is_empty() {
            // Each choice puts one card there: on top of the one before, or under it.
            let all: Vec<String> = v.iter().map(|i| self.handle(*i)).collect();
            let near = self.deck.first().map(|i| self.handle(*i));
            self.asks.push(Ask {
                seat: self.you,
                offered: all,
                not: near.into_iter().collect(),
                answers: first.iter().map(|i| self.handle(*i)).collect(),
            });
        }
        if top {
            for i in first {
                self.deck.insert(0, *i);
            }
            self.deck.insert(0, *last);
        } else {
            self.deck.extend(first);
            self.deck.push(*last);
        }
        Some(())
    }
}
