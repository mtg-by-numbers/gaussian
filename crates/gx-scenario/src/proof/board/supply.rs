//! Board preparation for costs, choices, searches, counters, energy, and mana.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Board, Stock};
use crate::proof::cost::{Cost, Part};
use crate::proof::text::{self, Act, Cond, Filt, Many, Num, Op, Sel, Text, Who};
use crate::proof::world::{Before, Zone};
use crate::template::expand;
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
        let scan = t.scan();
        self.stock_scan(stock, t.when.is_none(), &scan)?;
        if let Some(c) = &t.when {
            self.hold(stock, c, true)?;
        }
        let spare = i64::from(!t.targets.is_empty());
        self.stock_cost(stock, cost, spare)?;
        for o in wanted {
            match o {
                Op::Search(Who::You, m, f) => {
                    self.fill(stock, Zone::Library, self.c, f, self.most(m))?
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

    fn stock_scan(&mut self, stock: &Stock<'_>, plain: bool, scan: &text::Scan) -> Option<()> {
        self.stock_not(stock, &scan.nots);
        let s = expand::seats(self.c - 1).1;
        for f in scan.count_fields.iter().filter(|_| plain && !scan.combat) {
            let seat = if f.has(&|x| *x == Filt::Controlled(Who::Opponents)) {
                s
            } else {
                self.c
            };
            let _ = self.fill(stock, Zone::Field, seat, f, 1);
        }
        if scan.died {
            let i = self.place(stock.role("mc")?, self.c, Zone::Field);
            self.world.earlier(
                format!("p{} op DESTROY @{}", self.c, self.world.things[i].tag),
                Before::Here(i),
            )?;
            self.gone.push(i);
        }
        if scan.gained {
            self.world.earlier(
                format!("p{0} op GAIN_LIFE p{0} 3", self.c),
                Before::Life(self.c, -3),
            )?;
        }
        Some(())
    }

    fn stock_not(&mut self, stock: &Stock<'_>, nots: &[(Zone, Filt)]) {
        let s = expand::seats(self.c - 1).1;
        let dyn_f = |x: &Filt| {
            matches!(
                x,
                Filt::Same(_) | Filt::Token | Filt::Attacking | Filt::Blocking | Filt::Counters(..)
            )
        };
        for (zone, cf) in nots
            .iter()
            .filter(|(z, f)| matches!(z, Zone::Field | Zone::Yard) && !f.has(&dyn_f))
        {
            if (0..self.world.things.len())
                .any(|i| self.world.things[i].zone == *zone && self.world.is(i, cf) == Some(true))
            {
                continue;
            }
            let tap = cf.has(&|x| *x == Filt::Tapped);
            let _ = [s, self.c].into_iter().any(|q| {
                self.place_if(stock, *zone, q, tap, |w, i| w.is(i, cf) == Some(true))
                    .is_some()
            });
        }
    }

    pub(super) fn place_if(
        &mut self,
        s: &Stock<'_>,
        zone: Zone,
        seat: usize,
        tapped: bool,
        fits: impl Fn(&crate::proof::world::World, usize) -> bool,
    ) -> Option<usize> {
        let spells = s
            .standing
            .iter()
            .filter(|x| x.0 == "gi" && zone != Zone::Field)
            .map(|x| &x.3);
        spells.chain(s.quiet()).find_map(|c| {
            // CR 704.5j: a second legendary of one name under one player asks which stays.
            let twin = c.supertypes.iter().any(|t| t == "Legendary")
                && self
                    .world
                    .things
                    .iter()
                    .any(|t| t.holder() == seat && self.ids.get(&t.tag) == Some(&c.oracle_id));
            if twin {
                return None;
            }
            let i = self.place(c, seat, zone);
            self.world.things[i].tapped =
                zone == Zone::Field && (tapped || (seat == self.c && c.is("Land")));
            let ok = fits(&self.world, i) && s.usable(c);
            if !ok {
                let gone = self.world.things.pop()?;
                self.ids.remove(&gone.tag);
            }
            ok.then_some(i)
        })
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
        let (zone, seat, f) = match &**s {
            Sel::Field(f) if f.has(&|x| *x == Filt::Controlled(Who::Opponents)) => {
                (Zone::Field, self.c % 4 + 1, f)
            }
            Sel::Field(f) => (Zone::Field, self.c, f),
            Sel::Yard(Who::You, f) => (Zone::Yard, self.c, f),
            Sel::Hand(Who::You, f) => (Zone::Hand, self.c, f),
            _ => return Some(()),
        };
        self.fill(stock, zone, seat, f, n).or(Some(()))
    }

    fn most(&self, m: &Many) -> i64 {
        match m {
            Many::Can(Num::Is(n)) | Many::UpTo(Num::Is(n)) => (*n).min(3),
            Many::Can(Num::X) | Many::UpTo(Num::X) => self.world.x,
            _ => 1,
        }
    }

    fn stock_choice(&mut self, stock: &Stock<'_>, w: &Who, m: &Many, s: &Sel) -> Option<()> {
        let (n, Who::You) = (self.most(m), w) else {
            return Some(());
        };
        let (z, f) = match s {
            Sel::Field(f) => (Zone::Field, f),
            Sel::Yard(Who::You, f) => (Zone::Yard, f),
            Sel::Hand(Who::You, f) => (Zone::Hand, f),
            Sel::Which(inner, f) if matches!(&**inner, Sel::Still(_, z) if z == "Library") => {
                self.fill(stock, Zone::Library, self.c, f, 1)?;
                let k = (0..self.world.deck.len())
                    .find(|&k| self.world.is(self.world.deck[k], f) == Some(true))?;
                if k > 1 {
                    self.world.deck[1..=k].rotate_right(1);
                }
                return Some(());
            }
            _ => return Some(()),
        };
        self.fill(stock, z, self.c, f, n + 1)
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
                    let (n, of) = (many(n)? + 1, &mut self.world.things[0].counters);
                    match of.iter_mut().find(|c| c.0 == *k) {
                        Some(c) => c.1 = c.1.max(n),
                        None => of.push((k.clone(), n)),
                    }
                }
                Part::Energy(n) => {
                    let e = self
                        .world
                        .more
                        .own
                        .entry((self.c, "energy".into()))
                        .or_insert(0);
                    *e = (*e).max(many(n)? + 1);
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
        let mut have = 0i64;
        for i in 0..self.world.things.len() {
            let t = &self.world.things[i];
            have += i64::from(t.zone == zone && t.holder() == seat && self.world.is(i, f)?);
        }
        while have < want {
            let found = self.place_if(s, zone, seat, false, |w, i| w.is(i, f) == Some(true))?;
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
        let ok = matches!(w, Who::You | Who::Target(_) | Who::ControllerOf(_));
        let seat = *ok.then(|| self.world.seats(w))??.first()?;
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
    matches!(s, Sel::Hand(..))
        || matches!(s, Sel::Still(_, z) if z == "Hand")
        || matches!(s, Sel::Which(s, _) | Sel::Nth(s, _) if reads_hand(s))
}
