//! Paying costs: of an activated ability, and those an effect asks for as it is followed.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Pick, World, Zone};
use crate::proof::cost::{Cost, Part};
use crate::proof::text::{Filt, Num, Sel, Who};
use crate::template::face::Sym;

impl World {
    /// Pays every part of a cost but its mana (CR 601.2h, 602.2b); `forced`: a choice with one
    /// way to make it is still asked for. `None`: it cannot be paid, or not in a way known here.
    pub(in crate::proof) fn pay(&mut self, s: usize, cost: &Cost) -> Option<()> {
        self.things[self.this].tapped |= cost.tap;
        self.life[s] -= cost.life;
        self.more.lives.push((s, -cost.life));
        let this = &mut self.things[self.this];
        if let Some(c) = this.counters.iter_mut().find(|c| c.0 == "loyalty") {
            c.1 += cost.loyalty;
            (c.1 > 0).then_some(())?;
        }
        if cost.sacrifice {
            let this = self.this;
            self.unpicked(this)?;
            self.put(this, Zone::Yard)?;
        }
        for p in &cost.parts {
            self.part(s, p)?;
        }
        Some(())
    }

    /// Thing `i` is no target: an ability whose target the cost took is a rule not written here.
    fn unpicked(&self, i: usize) -> Option<()> {
        (!self.picks.concat().contains(&Pick::Thing(i))).then_some(())
    }

    /// The things in a zone that match and may be used by seat `s`, those that are targets last.
    fn mine(&self, s: usize, z: Zone, f: &Filt) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for i in 0..self.things.len() {
            let t = &self.things[i];
            let whose = if z == Zone::Field { t.ctl } else { t.owner };
            if t.zone == z && whose == s && self.is(i, f)? {
                out.push(i);
            }
        }
        Some(out)
    }

    /// Seat `s` picks `n` of `from` that are no targets, and is always asked.
    fn part_pick(&mut self, s: usize, from: &[usize], n: &Num) -> Option<Vec<usize>> {
        let n = usize::try_from(self.num(n)?).ok()?;
        (n > 0 && from.len() >= n).then_some(())?;
        let free = |i: &&usize| self.unpicked(**i).is_some();
        let v: Vec<usize> = from.iter().rev().filter(free).take(n).copied().collect();
        (v.len() == n).then_some(())?;
        let zone = self.things[from[0]].zone;
        let near = (0..self.things.len())
            .filter(|i| self.things[*i].zone == zone && !from.contains(i))
            .map(|i| self.handle(i));
        self.asks.push(Ask {
            seat: s,
            offered: from.iter().map(|i| self.handle(*i)).collect(),
            not: near.collect(),
            answers: v.iter().map(|i| self.handle(*i)).collect(),
        });
        Some(v)
    }

    fn part(&mut self, s: usize, p: &Part) -> Option<()> {
        match p {
            Part::Discard(n, f) => {
                (self.hand[s] == 0).then_some(())?;
                let from = self.mine(s, Zone::Hand, f)?;
                let v = self.part_pick(s, &from, n)?;
                v.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
            }
            Part::Sacrifice(n, f) => {
                let from = self.mine(s, Zone::Field, f)?;
                let v = self.part_pick(s, &from, n)?;
                v.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
            }
            Part::Tap(n, f) => {
                let f = Filt::All(vec![f.clone(), Filt::Not(Box::new(Filt::Tapped))]);
                let from = self.mine(s, Zone::Field, &f)?;
                for i in self.part_pick(s, &from, n)? {
                    self.things[i].tapped = true;
                }
                Some(())
            }
            Part::Crew(n, f) => self.crew(s, *n, f),
            Part::Take(k, n) => {
                let n = self.num(n)?;
                let of = &mut self.things[self.this].counters;
                let c = of.iter_mut().find(|c| c.0 == *k && c.1 >= n)?;
                c.1 -= n;
                of.retain(|c| c.1 > 0);
                Some(())
            }
            Part::Energy(n) => {
                let n = self.num(n)?;
                let have = self.more.own.get_mut(&(s, "energy".into()))?;
                (*have >= n).then(|| *have -= n)
            }
            Part::MoveThis(to) => {
                self.unpicked(self.this)?;
                self.move_one(self.this, to)
            }
            Part::Move(n, from, to) => {
                let from = match from {
                    Sel::Field(f) => self.mine(s, Zone::Field, f)?,
                    Sel::Yard(w, f) if self.one_seat(w) == Some(s) => {
                        self.mine(s, Zone::Yard, f)?
                    }
                    Sel::Hand(w, f) if self.one_seat(w) == Some(s) && self.hand[s] == 0 => {
                        self.mine(s, Zone::Hand, f)?
                    }
                    Sel::Which(..) | Sel::Of(..) => self
                        .sel(from)?
                        .into_iter()
                        .filter(|i| {
                            let t = &self.things[*i];
                            let whose = if t.zone == Zone::Field {
                                t.ctl
                            } else {
                                t.owner
                            };
                            whose == s
                        })
                        .collect(),
                    _ => return None,
                };
                let v = self.part_pick(s, &from, n)?;
                v.into_iter().try_for_each(|i| self.move_one(i, to))
            }
        }
    }

    /// Taps untapped creatures until their power is enough (CR 702.122a): the first alone when
    /// it can, else the strongest first.
    fn crew(&mut self, s: usize, n: i64, f: &Filt) -> Option<()> {
        let from = self.mine(s, Zone::Field, f)?;
        let power = |i: &usize| self.things[*i].size().map_or(0, |z| z.0);
        let mut by = from.clone();
        by.sort_by_key(|i| std::cmp::Reverse(power(i)));
        let (mut v, mut sum) = (Vec::new(), 0);
        for i in by {
            if sum >= n {
                break;
            }
            sum += power(&i);
            v.push(i);
        }
        (sum >= n).then_some(())?;
        let mut answers: Vec<String> = v.iter().map(|i| self.handle(*i)).collect();
        if v.len() < from.len() {
            answers.push("done".into());
        }
        let near = |i: &usize| self.things[*i].zone == Zone::Field && !from.contains(i);
        self.asks.push(Ask {
            seat: s,
            offered: from.iter().map(|i| self.handle(*i)).collect(),
            not: (0..self.things.len())
                .filter(near)
                .map(|i| self.handle(i))
                .collect(),
            answers,
        });
        v.into_iter().for_each(|i| self.things[i].tapped = true);
        Some(())
    }

    /// A payment an effect asks for (CR 118.12): made when the player can and, where it is
    /// theirs to choose, wants to.
    pub(super) fn payment(&mut self, w: &Who, cost: &Cost, may: bool) -> Option<()> {
        let s = self.one_seat(w)?;
        let plain = !cost.tap && cost.loyalty == 0;
        (plain && self.life[s] > cost.life).then_some(())?;
        let mut after = self.clone();
        let able = after.mana(s, &cost.mana)? && after.pay(s, cost).is_some();
        let paid = able && (!may || self.more.wish);
        if !may && !able {
            return None;
        }
        let asks = after.asks.split_off(self.asks.len());
        if may && able {
            // A single-object payment by the ability's controller skips yes/no (CR 608.2d).
            let first = asks
                .first()
                .filter(|a| cost.mana.is_empty() && a.answers.len() == 1 && s == self.you);
            let said = |answers: Vec<String>| match first {
                Some(a) => Ask {
                    offered: [a.offered.clone(), vec!["done".into()]].concat(),
                    answers,
                    ..a.clone()
                },
                None => Ask {
                    seat: s,
                    offered: Vec::new(),
                    not: Vec::new(),
                    answers,
                },
            };
            self.asks.push(match (first, paid) {
                (Some(a), true) => said(a.answers.clone()),
                (Some(_), false) => said(vec!["done".into()]),
                (None, yes) => {
                    // Mana is paid or not by number, anything else by a yes or a no.
                    let words = [["no", "yes"], ["0", "1"]][usize::from(!cost.mana.is_empty())];
                    said(vec![words[usize::from(yes)].into()])
                }
            });
            if paid {
                let rest = asks.iter().skip(usize::from(first.is_some())).cloned();
                let begun = self.asks.clone();
                *self = after;
                self.asks = begun.into_iter().chain(rest).collect();
            }
        } else if paid {
            after.asks.extend(asks);
            *self = after;
        }
        if let Some(r) = self.more.now {
            self.more.paid.insert(r, paid);
        }
        Some(())
    }

    /// Whether seat `s` has the mana a cost asks for: exactly what the case gave them, used up.
    fn mana(&mut self, s: usize, cost: &[Sym]) -> Option<bool> {
        let cost: Vec<Sym> = (cost.iter().filter(|y| **y != Sym::Generic(0)))
            .cloned()
            .collect();
        if cost.is_empty() {
            return Some(true);
        }
        let (who, have) = self.more.purse.clone()?;
        let enough = who == s && covers(&have, &cost, self.x)?;
        if enough {
            self.more.purse = None;
        }
        Some(enough)
    }
}

/// Whether mana given for `have` pays for `cost`.
fn covers(have: &[Sym], cost: &[Sym], x: i64) -> Option<bool> {
    let split = |ys: &[Sym]| {
        let (mut any, mut own) = (0, Vec::new());
        for y in ys {
            match y {
                Sym::Generic(n) => any += i64::from(*n),
                Sym::X => any += x,
                Sym::Color(c) => own.push(*c),
                _ => return None,
            }
        }
        own.sort_unstable();
        Some((any, own))
    };
    let ((have, mine), (any, own)) = (split(have)?, split(cost)?);
    Some(mine == own && have >= any)
}
