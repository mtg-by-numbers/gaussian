//! Keyword actions, and changes of characteristics, control and counters.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Facts, Pick, Thing, World, Zone};
use crate::proof::text::{Act, Change, Many, Num, Op, Sel};

impl World {
    /// Puts `n` counters on thing `i`.
    pub(super) fn add(&mut self, i: usize, k: &str, n: i64) -> Option<()> {
        let of = &mut self.things[i].counters;
        match of.iter_mut().find(|c| c.0 == k) {
            Some(c) => c.1 += n,
            None if n > 0 => of.push((k.into(), n)),
            None => {}
        }
        Some(())
    }

    pub(super) fn act_step(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::Control(s, w) => {
                let to = self.one_seat(w)?;
                self.each(s, |t| {
                    t.ctl = to;
                    Some(())
                })
            }
            Op::Become(s, c) => self.become_so(s, c),
            Op::Take(s, k, m) => {
                let Many::Can(n) = m else { return None };
                let n = self.num(n)?;
                self.each(s, |t| {
                    // Any kind: a choice when there are two.
                    let one = match k {
                        Some(k) => t.counters.iter_mut().find(|c| c.0 == *k),
                        None if t.counters.len() < 2 => t.counters.first_mut(),
                        None => return None,
                    };
                    if let Some(c) = one {
                        c.1 = (c.1 - n).max(0);
                    }
                    t.counters.retain(|c| c.1 > 0);
                    Some(())
                })
            }
            Op::Give(w, k, n) => {
                let n = self.num(n)?;
                ["energy", "poison", "rad"]
                    .contains(&k.as_str())
                    .then_some(())?;
                for s in self.seats(w)? {
                    *self.more.own.entry((s, k.clone())).or_insert(0) += n;
                }
                Some(())
            }
            Op::Do(a) => self.act(a),
            _ => None,
        }
    }

    /// Layers 4, 5, 6 and 7b on objects already there (CR 613.1d to 613.1f, 613.4b).
    fn become_so(&mut self, s: &Sel, c: &Change) -> Option<()> {
        let size = match c {
            Change::Size(p, t) => (self.num(p)?, self.num(t)?),
            _ => (0, 0),
        };
        self.each(s, |t| {
            match c {
                Change::Type(x) => {
                    if !t.card.types.contains(x) {
                        t.card.types.push(x.clone());
                    }
                }
                Change::Subtypes(names, instead) => {
                    // Only creature types go: a creature that is something else too has others.
                    let only = t.card.types.iter().all(|x| x == "Creature");
                    (!instead || only).then_some(())?;
                    if *instead {
                        t.card.subtypes.clear();
                    }
                    for n in names {
                        if !t.card.subtypes.contains(n) {
                            t.card.subtypes.push(n.clone());
                        }
                    }
                }
                Change::Colours(cs, more) => {
                    if !more {
                        t.card.colours.clear();
                    }
                    t.card.colours.extend(cs);
                    t.card.colours.sort_unstable();
                    t.card.colours.dedup();
                }
                Change::Size(..) => t.card.size = Some(size),
                Change::Without(k) => {
                    t.card.keywords.retain(|x| x != k);
                    t.granted.retain(|x| x != k);
                    t.lost.push(k.clone());
                }
            }
            Some(())
        })
    }

    fn one(&self, s: &Sel) -> Option<usize> {
        match self.sel(s)?[..] {
            [i] => Some(i),
            _ => None,
        }
    }

    fn act(&mut self, a: &Act) -> Option<()> {
        match a {
            // CR 701.16a.
            Act::Investigate(n) => {
                for _ in 0..self.num(n)? {
                    let clue = Facts {
                        types: vec!["Artifact".into()],
                        subtypes: vec!["Clue".into()],
                        ..Facts::default()
                    };
                    self.new_token(clue, self.you);
                }
                Some(())
            }
            // CR 701.34a: here one permanent or player is chosen, the last one listed.
            Act::Proliferate(n) => (0..self.num(n)?).try_for_each(|_| self.proliferate()),
            // CR 701.14a: each deals damage equal to its power to the other.
            Act::Fight(a, b) => {
                let (a, b) = (self.one(a)?, self.one(b)?);
                let fit = |i: usize| {
                    let t = &self.things[i];
                    t.zone == Zone::Field && t.creature()
                };
                (a != b && fit(a) && fit(b)).then_some(())?;
                let (p, q) = (self.things[a].size()?.0, self.things[b].size()?.0);
                self.hurt(a, &[Pick::Thing(b)], p.max(0))?;
                self.hurt(b, &[Pick::Thing(a)], q.max(0))
            }
            Act::TapOrUntap(s) => {
                let i = self.one(s)?;
                (self.things[i].zone == Zone::Field).then_some(())?;
                let tap = !self.things[i].tapped;
                self.ask(self.you, if tap { "0" } else { "1" });
                self.things[i].tapped = tap;
                Some(())
            }
            Act::Explore(s) => self.explore(self.one(s)?),
            Act::Amass(t, n) => {
                let n = self.num(n)?;
                let army = |t: &Thing| {
                    let is = t.card.subtypes.iter().any(|x| x == "Army");
                    t.zone == Zone::Field && t.creature() && is
                };
                let mine = |t: &&Thing| t.ctl == self.you && army(t);
                // CR 701.47a: with none, a black 0/0 Army creature token first.
                (self.things.iter().filter(mine).count() == 0).then_some(())?;
                let made = Facts {
                    types: vec!["Creature".into()],
                    subtypes: vec!["Army".into(), t.clone()],
                    colours: vec!['B'],
                    size: Some((0, 0)),
                    ..Facts::default()
                };
                let i = self.new_token(made, self.you);
                self.add(i, "+1/+1", n)
            }
            // CR 701.50a: draw, discard, and a counter for each nonland card discarded.
            Act::Connive(s, n) => {
                let i = self.one(s)?;
                (self.things[i].ctl == self.you).then_some(())?;
                let n = Num::Is(self.num(n)?);
                self.step(&Op::Draw(crate::proof::text::Who::You, n.clone()))?;
                let before = self.more.went.len();
                self.discard(&crate::proof::text::Who::You, &n)?;
                let gone = self.more.went[before..].iter();
                let plain = gone.filter(|(k, _)| !self.things[*k].card.is("Land"));
                let plain = plain.count() as i64;
                (self.things[i].zone == Zone::Field).then_some(())?;
                self.add(i, "+1/+1", plain)
            }
            // CR 701.37a.
            Act::Monstrosity(n) => {
                (!self.more.monstrous).then_some(())?;
                self.more.monstrous = true;
                let n = self.num(n)?;
                self.add(self.this, "+1/+1", n)
            }
            Act::Monarch(w) => {
                self.more.monarch = Some(self.one_seat(w)?);
                Some(())
            }
            Act::Populate | Act::Win(_) => None,
        }
    }

    /// A question with one word for an answer.
    pub(super) fn ask(&mut self, seat: usize, answer: &str) {
        self.asks.push(Ask {
            seat,
            offered: Vec::new(),
            not: Vec::new(),
            answers: vec![answer.into()],
        });
    }

    fn proliferate(&mut self) -> Option<()> {
        let has = |t: &Thing| t.zone == Zone::Field && !t.counters.is_empty();
        let things: Vec<usize> = (0..self.things.len())
            .filter(|i| has(&self.things[*i]))
            .collect();
        let seats: Vec<usize> = (1..=4)
            .filter(|s| self.more.own.iter().any(|((q, _), n)| q == s && *n > 0))
            .collect();
        let last = *things.last()?;
        let mut offered: Vec<String> = things.iter().map(|i| self.handle(*i)).collect();
        offered.extend(seats.iter().map(|s| format!("p{s}")));
        let plain = |i: &usize| self.things[*i].zone == Zone::Field && !things.contains(i);
        let not = (0..self.things.len()).filter(plain).map(|i| self.handle(i));
        let mut answers = vec![self.handle(last)];
        if offered.len() > 1 {
            answers.push("done".into());
        }
        self.asks.push(Ask {
            seat: self.you,
            not: not.collect(),
            offered,
            answers,
        });
        self.things[last].counters.iter_mut().for_each(|c| c.1 += 1);
        Some(())
    }

    /// CR 701.44a: a land goes to the hand; any other card gives a counter, and here it goes to
    /// the graveyard.
    fn explore(&mut self, i: usize) -> Option<()> {
        (self.things[i].ctl == self.you && self.things[i].zone == Zone::Field).then_some(())?;
        let top = *self.deck.first()?;
        if self.things[top].card.is("Land") {
            return self.put(top, Zone::Hand);
        }
        self.add(i, "+1/+1", 1)?;
        self.ask(self.you, "yes");
        self.put(top, Zone::Yard)
    }
}
