//! Keyword actions, continuous-effect characteristic changes, and counter updates.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Facts, Pick, World, Zone};
use crate::proof::text::{Act, Change, Many, Num, Op, Sel, Who};

impl World {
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
                self.note_ce();
                self.each(s, |t| {
                    if t.ctl != to {
                        (t.ctl, t.sick) = (to, true);
                    }
                    Some(())
                })
            }
            Op::Become(s, c) => {
                self.note_ce();
                self.become_so(s, c)
            }
            Op::Take(s, k, Many::Can(n)) => {
                let n = self.num(n)?;
                self.each(s, |t| {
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
            Op::Give(w, k, n) if k == "energy" => {
                let n = self.num(n)?;
                for s in self.seats(w)? {
                    *self.more.own.entry((s, k.clone())).or_insert(0) += n;
                }
                Some(())
            }
            Op::Do(a) => self.act(a),
            _ => None,
        }
    }

    fn become_so(&mut self, s: &Sel, c: &Change) -> Option<()> {
        let size = match c {
            Change::Size(p, t) => (self.num(p)?, self.num(t)?),
            _ => (0, 0),
        };
        self.each(s, |t| {
            match c {
                Change::Type(x) if !t.card.types.contains(x) => t.card.types.push(x.clone()),
                Change::Type(_) => {}
                Change::Subtypes(names, instead) => {
                    (!instead || t.card.types.iter().all(|x| x == "Creature")).then_some(())?;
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
                Change::Without(k) if t.has(k) => {
                    t.card.keywords.retain(|x| x != k);
                    t.granted.retain(|x| x != k);
                    t.lost.push(k.clone());
                }
                Change::Without(_) => {}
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
            Act::Proliferate(n) => (0..self.num(n)?).try_for_each(|_| self.proliferate()),
            Act::Fight(a, b) => {
                let (a, b) = (self.one(a)?, self.one(b)?);
                let fit =
                    |i: usize| self.things[i].zone == Zone::Field && self.things[i].creature();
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
                let has_army = self.things.iter().any(|x| {
                    x.ctl == self.you
                        && x.zone == Zone::Field
                        && x.creature()
                        && x.card.subtypes.iter().any(|s| s == "Army")
                });
                (!has_army).then_some(())?;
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
            Act::Connive(s, n) => {
                let i = self.one(s)?;
                (self.things[i].ctl == self.you).then_some(())?;
                let n = Num::Is(self.num(n)?);
                self.step(&Op::Draw(Who::You, n.clone()))?;
                let before = self.more.went.len();
                self.discard(&Who::You, &n)?;
                let plain = self.more.went[before..]
                    .iter()
                    .filter(|(k, _)| !self.things[*k].card.is("Land"))
                    .count() as i64;
                (self.things[i].zone == Zone::Field).then_some(())?;
                self.add(i, "+1/+1", plain)
            }
            Act::Monarch(w) => {
                self.more.monarch = Some(self.one_seat(w)?);
                Some(())
            }
        }
    }

    pub(super) fn ask(&mut self, seat: usize, answer: &str) {
        self.push_ask(Ask::say(seat, answer));
    }

    fn proliferate(&mut self) -> Option<()> {
        let things: Vec<usize> = (0..self.things.len())
            .filter(|&i| self.things[i].zone == Zone::Field && !self.things[i].counters.is_empty())
            .collect();
        let last = *things.last()?;
        let mut offered = self.handles(&things);
        offered.extend(
            (1..=4)
                .filter(|s| self.more.own.iter().any(|((q, _), n)| q == s && *n > 0))
                .map(|s| format!("p{s}")),
        );
        let not = self.not_offered(Zone::Field, &things);
        let mut answers = vec![self.handle(last)];
        if offered.len() > 1 {
            answers.push("done".into());
        }
        self.push_ask(Ask {
            seat: self.you,
            not,
            offered,
            answers,
        });
        self.things[last].counters.iter_mut().for_each(|c| c.1 += 1);
        Some(())
    }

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
