//! Looking at cards, searching, choosing, shuffling and putting cards in order.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Prompt, Tape, World, Zone};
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

/// A choice a player may also leave: the rules allow one question (`up to N`) or two (`yes`, then
/// `N`) (CR 608.2d).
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

fn shuffle_line(s: usize, n: usize) -> String {
    let order: Vec<String> = (1..=n).rev().map(|k| k.to_string()).collect();
    format!("tape shuffle p{s} {}", order.join(" "))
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
                let excl = match out {
                    Some(s) => self.sel(s)?,
                    None => Vec::new(),
                };
                let order = self.turn_order(w)?;
                order.into_iter().try_for_each(|s| self.shuffle(s, &excl))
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

    /// Seat `s` chooses `m` of `from`, the last ones (CR 608.2d, 609.3). When required and
    /// `from.len() <= n`, either prompting or skipping the forced choice is right.
    pub(super) fn choice(&mut self, s: usize, from: &[usize], m: &Many) -> Option<Vec<usize>> {
        let (n, free) = match m {
            Many::Can(n) => (self.num(n)?, false),
            Many::UpTo(n) => (self.num(n)?, true),
            Many::Any => (2, true),
        };
        let n = usize::try_from(n).ok()?;
        if from.is_empty() || n == 0 {
            return Some(Vec::new());
        }
        let v: Vec<usize> = from.iter().rev().take(n).copied().collect();
        let mut offered = self.handles(from);
        let mut not: Vec<String> = (0..self.things.len())
            .filter(|i| {
                let t = &self.things[*i];
                from.iter().any(|k| self.things[*k].zone == t.zone)
                    && t.zone != Zone::Stack
                    && !from.contains(i)
            })
            .map(|i| self.handle(i))
            .collect();
        if free { &mut offered } else { &mut not }.push("done".into());
        let mut answers = self.handles(&v);
        if *m == Many::Any && from.len() > n {
            answers.push("done".into());
        }
        let ask = Ask {
            seat: s,
            offered,
            not,
            answers,
        };
        if !free && from.len() <= n {
            self.asks.push(Prompt::Either(Vec::new(), vec![ask]));
        } else {
            self.push_ask(ask);
        }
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

    /// Shuffles a library (CR 701.24a, 701.24b). Shuffled cards enter `fog` so no order is
    /// asserted; excluded cards stay out of `fog`, and either tape length is accepted.
    fn shuffle(&mut self, s: usize, excl: &[usize]) -> Option<()> {
        let (n_excl, n_all) = if s == self.you {
            let mut kept = Vec::new();
            let mut mix = std::mem::take(&mut self.more.fog);
            for i in std::mem::take(&mut self.deck) {
                if excl.contains(&i) {
                    kept.push(i);
                } else {
                    mix.push(i);
                }
            }
            let n_excl = mix.len();
            let n_all = n_excl + kept.len();
            self.deck = kept;
            self.more.fog = mix;
            (n_excl, n_all)
        } else {
            let named: Vec<usize> = (0..self.things.len())
                .filter(|&i| self.things[i].zone == Zone::Library && self.things[i].owner == s)
                .collect();
            let base = usize::try_from(self.library[s]).ok()?;
            let n_all = base + named.len();
            let skipped = named.iter().filter(|i| excl.contains(i)).count();
            (n_all - skipped, n_all)
        };
        (n_excl > 1).then_some(())?;
        let entry = if n_excl == n_all {
            Tape::One(shuffle_line(s, n_all))
        } else {
            Tape::Either(shuffle_line(s, n_excl), shuffle_line(s, n_all))
        };
        self.more.tape.push(entry);
        Some(())
    }

    /// Puts cards into their owners' libraries, which are then shuffled (CR 701.24a).
    pub(super) fn shuffled_in(&mut self, v: &[usize]) -> Option<()> {
        let mut owners: Vec<usize> = v.iter().map(|i| self.things[*i].owner).collect();
        owners.sort_by_key(|s| (s + 4 - self.you) % 4);
        owners.dedup();
        (owners.len() == 1).then_some(())?;
        for i in v {
            self.put(*i, Zone::Library)?;
            if self.things[*i].owner == self.you {
                self.more.fog.push(*i);
            }
        }
        owners.into_iter().try_for_each(|s| self.shuffle(s, &[]))
    }

    /// Puts cards of the caster's library on its top or bottom, in an order the caster chooses
    /// or chance gives (CR 401.4).
    fn order(&mut self, s: &Sel, top: bool, random: bool) -> Option<()> {
        let v = self.sel(s)?;
        let held = |i: &usize| self.things[*i].zone == Zone::Library && !self.more.fog.contains(i);
        v.iter().all(held).then_some(())?;
        self.note(Note::Gone, &v);
        self.note(Note::Come, &v);
        self.deck.retain(|i| !v.contains(i));
        let Some((last, first)) = v.split_first() else {
            return Some(());
        };
        if random && !first.is_empty() {
            (!top).then_some(())?;
            for k in (2..=v.len()).rev() {
                self.more.tape.push(Tape::One(format!("tape pick {k} 0")));
            }
            self.more.fog.extend(v);
            return Some(());
        }
        if !first.is_empty() {
            let near = self
                .deck
                .first()
                .map(|i| self.handle(*i))
                .into_iter()
                .collect();
            self.push_ask(Ask {
                seat: self.you,
                offered: self.handles(&v),
                not: near,
                answers: self.handles(first),
            });
        }
        if top {
            for i in first {
                self.deck.insert(0, *i);
            }
            self.deck.insert(0, *last);
        } else if self.more.fog.is_empty() {
            self.deck.extend(first);
            self.deck.push(*last);
        } else {
            self.more.fog.extend(first);
            self.more.fog.push(*last);
        }
        Some(())
    }
}
