//! Activation and effect cost payments (CR 118.12, 601.2h, 602.2b, 608.2d).
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Pick, Prompt, World, Zone};
use crate::proof::cost::{Cost, Part};
use crate::proof::text::{Filt, Num, Sel, Who};
use crate::template::face::Sym;

impl World {
    pub(in crate::proof) fn pay(&mut self, s: usize, cost: &Cost) -> Option<()> {
        self.things[self.this].tapped |= cost.tap;
        self.life[s] -= cost.life;
        self.more.lives.push((s, -cost.life));
        if let Some(c) = self.things[self.this]
            .counters
            .iter_mut()
            .find(|c| c.0 == "loyalty")
        {
            c.1 += cost.loyalty;
            (c.1 > 0).then_some(())?;
        }
        if cost.sacrifice {
            let this = self.this;
            self.unpicked(this)?;
            self.put(this, Zone::Yard)?;
        }
        cost.parts.iter().try_for_each(|p| self.part(s, p))
    }

    fn unpicked(&self, i: usize) -> Option<()> {
        (!self.picks.concat().contains(&Pick::Thing(i))).then_some(())
    }

    fn mine(&self, s: usize, z: Zone, f: &Filt) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for i in 0..self.things.len() {
            if self.things[i].zone == z && self.things[i].holder() == s && self.is(i, f)? {
                out.push(i);
            }
        }
        Some(out)
    }

    fn part_pick(&mut self, s: usize, from: &[usize], n: &Num) -> Option<Vec<usize>> {
        let n = usize::try_from(self.num(n)?).ok()?;
        (n > 0 && from.len() >= n).then_some(())?;
        let v: Vec<usize> = from
            .iter()
            .rev()
            .filter(|i| self.unpicked(**i).is_some())
            .take(n)
            .copied()
            .collect();
        (v.len() == n).then_some(())?;
        let not = self.not_offered(self.things[from[0]].zone, from);
        self.push_ask(Ask {
            seat: s,
            offered: self.handles(from),
            not,
            answers: self.handles(&v),
        });
        Some(v)
    }

    fn part(&mut self, s: usize, p: &Part) -> Option<()> {
        match p {
            Part::Discard(n, f) => {
                (self.hand[s] == 0).then_some(())?;
                let from = self.mine(s, Zone::Hand, f)?;
                self.part_pick(s, &from, n)?
                    .into_iter()
                    .try_for_each(|i| self.put(i, Zone::Yard))
            }
            Part::Sacrifice(n, f) => {
                let from = self.mine(s, Zone::Field, f)?;
                self.part_pick(s, &from, n)?
                    .into_iter()
                    .try_for_each(|i| self.put(i, Zone::Yard))
            }
            Part::Tap(n, f) => {
                let f = Filt::All(vec![f.clone(), Filt::Not(Box::new(Filt::Tapped))]);
                let from = self.mine(s, Zone::Field, &f)?;
                self.part_pick(s, &from, n)?
                    .into_iter()
                    .for_each(|i| self.things[i].tapped = true);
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
                let list = match from {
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
                        .filter(|&i| self.things[i].holder() == s)
                        .collect(),
                    _ => return None,
                };
                self.part_pick(s, &list, n)?
                    .into_iter()
                    .try_for_each(|i| self.move_one(i, to))
            }
        }
    }

    fn crew(&mut self, s: usize, n: i64, f: &Filt) -> Option<()> {
        let from = self.mine(s, Zone::Field, f)?;
        let mut by = from.clone();
        by.sort_by_key(|i| std::cmp::Reverse(self.things[*i].size().map_or(0, |z| z.0)));
        let (mut v, mut sum) = (Vec::new(), 0);
        for i in by {
            if sum >= n {
                break;
            }
            sum += self.things[i].size().map_or(0, |z| z.0);
            v.push(i);
        }
        (sum >= n).then_some(())?;
        let mut answers = self.handles(&v);
        if v.len() < from.len() {
            answers.push("done".into());
        }
        let not = self.not_offered(Zone::Field, &from);
        self.push_ask(Ask {
            seat: s,
            offered: self.handles(&from),
            not,
            answers,
        });
        v.into_iter().for_each(|i| self.things[i].tapped = true);
        Some(())
    }

    /// Optional or mandatory payment (CR 118.12, 608.2d): accepts either a combined pick-or-done
    /// prompt or a yes/no followed by the pick.
    pub(super) fn payment(&mut self, w: &Who, cost: &Cost, may: bool) -> Option<()> {
        let s = self.one_seat(w)?;
        (!cost.tap && cost.loyalty == 0 && self.life[s] > cost.life).then_some(())?;
        let mut after = self.clone();
        let able = after.mana(s, &cost.mana)? && after.pay(s, cost).is_some();
        let paid = able && (!may || self.more.wish);
        if !may && !able {
            return None;
        }
        let asks = after.asks.split_off(self.asks.len());
        if may && able {
            let prompt = may_prompt(s, cost.mana.is_empty(), paid, &asks);
            if paid {
                let mut begun = std::mem::take(&mut self.asks);
                begun.push(prompt);
                *self = after;
                self.asks = begun;
            } else {
                self.asks.push(prompt);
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

    fn mana(&mut self, s: usize, cost: &[Sym]) -> Option<bool> {
        let cost: Vec<Sym> = cost
            .iter()
            .filter(|y| **y != Sym::Generic(0))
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

fn may_prompt(s: usize, no_mana: bool, paid: bool, asks: &[Prompt]) -> Prompt {
    let word = [["no", "yes"], ["0", "1"]][usize::from(!no_mana)][usize::from(paid)];
    let yn = Ask::say(s, word);
    let flat: Option<Vec<Ask>> = asks
        .iter()
        .map(|p| match p {
            Prompt::One(a) => Some(a.clone()),
            Prompt::Either(..) => None,
        })
        .collect();
    if no_mana && let Some([first, rest @ ..]) = flat.as_deref() {
        let one = Ask {
            offered: [first.offered.clone(), vec!["done".into()]].concat(),
            answers: if paid {
                first.answers.clone()
            } else {
                vec!["done".into()]
            },
            ..first.clone()
        };
        let (two, single) = if paid {
            (
                [vec![yn, first.clone()], rest.to_vec()].concat(),
                [vec![one], rest.to_vec()].concat(),
            )
        } else {
            (vec![yn], vec![one])
        };
        return Prompt::Either(two, single);
    }
    let two = if paid {
        [vec![yn], flat.unwrap_or_default()].concat()
    } else {
        vec![yn]
    };
    Prompt::Either(two.clone(), two)
}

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
