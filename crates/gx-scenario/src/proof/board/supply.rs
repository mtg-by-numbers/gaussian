//! Board preparation for costs, choices, searches, counters, energy, and mana.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Board, Stock};
use crate::proof::cost::{Cost, Part};
use crate::proof::text::{self, Act, Cond, Filt, Many, Num, Op, Sel, Text, Who};
use crate::proof::world::{Before, Pick, Zone};
use crate::template::face::{Face, Sym};

impl Board {
    pub(in crate::proof) fn dress(
        &mut self,
        stock: &Stock<'_>,
        t: &Text,
        cost: &Cost,
    ) -> Option<()> {
        let wanted = text::wanted(&t.ops);
        if wanted
            .iter()
            .any(|o| matches!(o, Op::Search(..) | Op::See(Sel::Top(..))))
        {
            self.strew(stock, Zone::Library, self.c);
        }
        if wanted
            .iter()
            .any(|o| matches!(o, Op::Choose(_, _, s) if reads_hand(s)))
        {
            (1..=4).for_each(|s| self.strew(stock, Zone::Hand, s));
        }
        self.precede(stock, t)?;
        if let Some(c) = &t.when {
            self.hold(stock, c, true)?;
        }
        let spare = i64::from(!t.targets.is_empty());
        self.stock_cost(stock, cost, spare)?;
        for o in wanted {
            match o {
                Op::Search(Who::You, m, f) => {
                    self.fill(stock, Zone::Library, self.c, f, self.most(m)?)?
                }
                Op::Choose(w, m, s) => self.stock_choice(stock, w, m, s)?,
                Op::Pay(Who::You, cost, _) => self.stock_cost(stock, cost, spare)?,
                Op::Do(Act::Proliferate(_)) => {
                    if let Some(t) = self
                        .world
                        .things
                        .iter_mut()
                        .find(|t| t.tag == "mc" && t.counters.is_empty())
                    {
                        t.counters.push(("+1/+1".into(), 1));
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    fn precede(&mut self, stock: &Stock<'_>, t: &Text) -> Option<()> {
        let (scan, c) = (t.scan(), self.c);
        if scan.died {
            let i = self.place(stock.role("mc")?, c, Zone::Field);
            let line = format!("p{c} op DESTROY @{}", self.world.things[i].tag);
            self.world.earlier(line, Before::Here(i))?;
            self.gone.push(i);
        }
        if scan.gained {
            self.world
                .earlier(format!("p{c} op GAIN_LIFE p{c} 3"), Before::Life(c, -3))?;
        }
        Some(())
    }

    pub(in crate::proof) fn hold(&mut self, stock: &Stock<'_>, c: &Cond, want: bool) -> Option<()> {
        if let Cond::Not(c) = c {
            return self.hold(stock, c, !want);
        }
        if let Cond::All(all) = c {
            return all.iter().try_for_each(|c| self.hold(stock, c, want));
        }
        if self.world.so(c) == Some(want) {
            return Some(());
        }
        let Cond::Compare(Num::Count(s), how, Num::Is(n)) = c else {
            return Some(());
        };
        let n = match how.as_str() {
            "GreaterOrEqual" | "Equal" if want => *n,
            "Greater" if want => n + 1,
            "LessOrEqual" if !want => n + 1,
            "Less" if !want => *n,
            _ => return Some(()),
        };
        let filled = match &**s {
            Sel::Field(f) => {
                let seat = if f.says(&Filt::Controlled(Who::Opponents)) {
                    self.c % 4 + 1
                } else {
                    self.c
                };
                self.fill(stock, Zone::Field, seat, f, n)
            }
            Sel::Yard(Who::You, f) => self.fill(stock, Zone::Yard, self.c, f, n),
            Sel::Hand(Who::You, f) => self.fill(stock, Zone::Hand, self.c, f, n),
            _ => None,
        };
        filled.or(Some(()))
    }

    fn most(&self, m: &Many) -> Option<i64> {
        Some(match m {
            Many::Can(Num::Is(n)) | Many::UpTo(Num::Is(n)) => (*n).min(3),
            Many::Can(Num::X) | Many::UpTo(Num::X) => self.world.x,
            _ => 1,
        })
    }

    fn stock_choice(&mut self, stock: &Stock<'_>, w: &Who, m: &Many, s: &Sel) -> Option<()> {
        let (n, Who::You) = (self.most(m)?, w) else {
            return Some(());
        };
        match s {
            Sel::Field(f) => self.fill(stock, Zone::Field, self.c, f, n + 1),
            Sel::Yard(Who::You, f) => self.fill(stock, Zone::Yard, self.c, f, n + 1),
            Sel::Hand(Who::You, f) => self.fill(stock, Zone::Hand, self.c, f, n + 1),
            Sel::Which(inner, f) if matches!(&**inner, Sel::Still(_, z) if z == "Library") => {
                self.fill(stock, Zone::Library, self.c, f, 1)?;
                let k = (0..self.world.deck.len())
                    .find(|&k| self.world.is(self.world.deck[k], f) == Some(true))?;
                if k > 1 {
                    let i = self.world.deck.remove(k);
                    self.world.deck.insert(1, i);
                }
                Some(())
            }
            _ => Some(()),
        }
    }

    fn stock_cost(&mut self, stock: &Stock<'_>, cost: &Cost, spare: i64) -> Option<()> {
        let x = self.world.x;
        let many = |n: &Num| match n {
            Num::Is(n) => Some(*n),
            Num::X => Some(x),
            _ => None,
        };
        for p in &cost.parts {
            match p {
                Part::Discard(n, f) => self.fill(stock, Zone::Hand, self.c, f, many(n)?)?,
                Part::Sacrifice(n, f) | Part::Tap(n, f) | Part::Move(n, Sel::Field(f), _) => {
                    self.fill(stock, Zone::Field, self.c, f, many(n)? + spare)?;
                }
                Part::Move(n, Sel::Yard(_, f), _) => {
                    self.fill(stock, Zone::Yard, self.c, f, many(n)? + spare)?;
                }
                Part::Take(k, n) => {
                    let n = many(n)? + 1;
                    let of = &mut self.world.things[0].counters;
                    match of.iter_mut().find(|c| c.0 == *k) {
                        Some(c) => c.1 = c.1.max(n),
                        None => of.push((k.clone(), n)),
                    }
                }
                Part::Energy(n) => {
                    let have = self
                        .world
                        .more
                        .own
                        .entry((self.c, "energy".into()))
                        .or_insert(0);
                    *have = (*have).max(many(n)? + 1);
                }
                _ => {}
            }
        }
        Some(())
    }

    fn strew(&mut self, stock: &Stock<'_>, zone: Zone, seat: usize) {
        for role in ["ml", "tc", "gi", "ma"] {
            let Some(f) = stock.role(role) else { continue };
            let i = self.place(f, seat, zone);
            if zone == Zone::Library {
                let at = self.world.deck.len().min(1 + self.world.deck.len() / 3);
                self.world.deck.insert(at, i);
            }
        }
    }

    fn place(&mut self, f: &Face, seat: usize, zone: Zone) -> usize {
        self.add(seat, zone, &format!("x{}", self.world.things.len()), f)
    }

    fn fill(&mut self, s: &Stock<'_>, zone: Zone, seat: usize, f: &Filt, want: i64) -> Option<()> {
        let fits = |b: &Board, i: usize| {
            let t = &b.world.things[i];
            Some(t.zone == zone && t.holder() == seat && b.world.is(i, f)?)
        };
        let mut have = (0..self.world.things.len())
            .map(|i| fits(self, i))
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .filter(|&x| x)
            .count() as i64;
        while have < want {
            let spells = s
                .standing
                .iter()
                .filter(|x| x.0 == "gi" && zone != Zone::Field)
                .map(|x| &x.3);
            let found = spells.chain(s.quiet()).find_map(|c| {
                let i = self.place(c, seat, zone);
                self.world.things[i].tapped = zone == Zone::Field && c.is("Land");
                let ok = fits(self, i) == Some(true) && s.usable(c);
                if !ok {
                    let gone = self.world.things.pop()?;
                    self.ids.remove(&gone.tag);
                }
                ok.then_some(i)
            })?;
            if zone == Zone::Library {
                self.world.deck.insert(1, found);
            }
            have += 1;
        }
        Some(())
    }

    pub(in crate::proof) fn fund(&mut self, t: &Text) -> Option<()> {
        let costs: Vec<_> = text::wanted(&t.ops)
            .into_iter()
            .filter_map(|o| match o {
                Op::Pay(w, cost, _) if !cost.mana.is_empty() => Some((w, cost)),
                _ => None,
            })
            .collect();
        let [(w, cost)] = costs[..] else {
            return costs.is_empty().then_some(());
        };
        let seat = match w {
            Who::You => self.c,
            Who::Target(n) => match self.world.picks.get(*n)?.first()? {
                Pick::Seat(s) => *s,
                Pick::Thing(_) => return None,
            },
            Who::ControllerOf(n) => match self.world.picks.get(*n)?.first()? {
                Pick::Thing(i) => self.world.things[*i].ctl,
                Pick::Seat(_) => return None,
            },
            _ => return None,
        };
        let plain = |y: &Sym| matches!(y, Sym::Generic(_) | Sym::Color(_) | Sym::X);
        cost.mana.iter().all(plain).then_some(())?;
        for t in &mut self.world.things {
            t.tapped |= t.zone == Zone::Field && t.ctl == seat && t.card.types == ["Land"];
        }
        self.world.more.purse = Some((seat, cost.mana.clone()));
        Some(())
    }
}

fn reads_hand(s: &Sel) -> bool {
    match s {
        Sel::Hand(..) => true,
        Sel::Which(s, _) | Sel::Nth(s, _) => reads_hand(s),
        Sel::Still(_, z) => z == "Hand",
        _ => false,
    }
}
