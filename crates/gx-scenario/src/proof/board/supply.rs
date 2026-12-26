//! What a text needs on the board before it can do anything: cards to pay with, to find and to
//! choose, counters, energy and mana.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Board, Stock};
use crate::proof::cost::{Cost, Part};
use crate::proof::text::{self, Act, Cond, Filt, Many, Num, Op, Sel, Text, Who};
use crate::proof::world::{Before, Facts, Pick, Thing, Zone};
use crate::template::face::{Face, Sym};

impl Board {
    /// Puts on the board what the text and the cost will ask for.
    pub(in crate::proof) fn dress(
        &mut self,
        stock: &Stock<'_>,
        t: &Text,
        cost: &Cost,
    ) -> Option<()> {
        let wanted = text::wanted(&t.ops);
        let digs = |o: &&&Op| matches!(o, Op::Search(..) | Op::See(Sel::Top(..)));
        if wanted.iter().any(|o| digs(&o)) {
            self.strew(stock, Zone::Library, self.c);
        }
        let hands = |o: &&Op| matches!(o, Op::Choose(_, _, s) if reads_hand(s));
        if wanted.iter().any(hands) {
            (1..=4).for_each(|s| self.strew(stock, Zone::Hand, s));
        }
        self.precede(stock, t)?;
        if let Some(c) = &t.when {
            self.hold(stock, c, true)?;
        }
        // A target may be a card the cost would take: one more then.
        let spare = i64::from(!t.targets.is_empty());
        self.stock_cost(stock, cost, spare)?;
        for o in wanted {
            match o {
                Op::Search(Who::You, m, f) => {
                    self.fill(stock, Zone::Library, self.c, f, self.most(m)?)?;
                }
                Op::Choose(w, m, s) => self.stock_choice(stock, w, m, s)?,
                Op::Pay(Who::You, cost, _) => self.stock_cost(stock, cost, spare)?,
                Op::Do(Act::Proliferate(_)) => {
                    let has = |t: &&mut Thing| t.tag == "mc" && t.counters.is_empty();
                    if let Some(t) = self.world.things.iter_mut().find(has) {
                        t.counters.push(("+1/+1".into(), 1));
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    /// Makes happen what the text asks about: that a creature died, or that life was gained or
    /// lost, this turn.
    fn precede(&mut self, stock: &Stock<'_>, t: &Text) -> Option<()> {
        let said = format!("{:?}{:?}", t.when, t.ops);
        let c = self.c;
        if ["Past(Died", "Past(Left"].iter().any(|w| said.contains(w)) {
            let i = self.place(stock.role("mc")?, c, Zone::Field);
            let line = format!("p{c} op DESTROY @{}", self.world.things[i].tag);
            self.world.earlier(line, Before::Here(i))?;
        }
        if said.contains("Past(Gained") {
            let line = format!("p{c} op GAIN_LIFE p{c} 3");
            self.world.earlier(line, Before::Life(c, -3))?;
        }
        if said.contains("Past(Lost") {
            for s in (1..=4).filter(|s| *s != c) {
                let line = format!("p{c} op LOSE_LIFE p{s} {s}");
                self.world.earlier(line, Before::Life(s, s as i64))?;
            }
        }
        Some(())
    }

    /// Puts cards on the board until a condition holds, or until it does not, where cards can do that: exactly as many
    /// as it asks for, so that a higher number would not hold.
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
                let theirs = f.says(&Filt::Controlled(Who::Opponents));
                let seat = if theirs { self.c % 4 + 1 } else { self.c };
                self.fill(stock, Zone::Field, seat, f, n)
            }
            Sel::Yard(Who::You, f) => self.fill(stock, Zone::Yard, self.c, f, n),
            Sel::Hand(Who::You, f) => self.fill(stock, Zone::Hand, self.c, f, n),
            _ => None,
        };
        // Where this does not help, the case is dropped when the condition is asked for.
        filled.or(Some(()))
    }

    fn most(&self, m: &Many) -> Option<i64> {
        Some(match m {
            Many::Can(Num::Is(n)) | Many::UpTo(Num::Is(n)) => (*n).min(3),
            Many::Can(Num::X) | Many::UpTo(Num::X) => self.world.x,
            _ => 1,
        })
    }

    /// The cards a choice is made from, where the board alone decides it.
    fn stock_choice(&mut self, stock: &Stock<'_>, w: &Who, m: &Many, s: &Sel) -> Option<()> {
        let n = self.most(m)?;
        let seat = match w {
            Who::You => self.c,
            _ => return Some(()),
        };
        // One more than is taken, so that it is a choice.
        match s {
            Sel::Field(f) => self.fill(stock, Zone::Field, seat, f, n + 1),
            Sel::Yard(Who::You, f) => self.fill(stock, Zone::Yard, seat, f, n + 1),
            Sel::Hand(Who::You, f) => self.fill(stock, Zone::Hand, seat, f, n + 1),
            Sel::Which(inner, f) if on_top(inner) => {
                self.fill(stock, Zone::Library, seat, f, 1)?;
                self.lift(f)
            }
            _ => Some(()),
        }
    }

    /// Moves the first card of the library that matches to the second place from the top.
    fn lift(&mut self, f: &Filt) -> Option<()> {
        for k in 0..self.world.deck.len() {
            let i = self.world.deck[k];
            if self.world.is(i, f)? {
                if k > 1 {
                    self.world.deck.remove(k);
                    self.world.deck.insert(1, i);
                }
                return Some(());
            }
        }
        None
    }

    fn stock_cost(&mut self, stock: &Stock<'_>, cost: &Cost, spare: i64) -> Option<()> {
        for p in &cost.parts {
            let x = self.world.x;
            let many = |n: &Num| match n {
                Num::Is(n) => Some(*n),
                Num::X => Some(x),
                _ => None,
            };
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
                    let n = many(n)? + 1;
                    let key = (self.c, "energy".to_string());
                    let have = self.world.more.own.entry(key).or_insert(0);
                    *have = (*have).max(n);
                }
                _ => {}
            }
        }
        Some(())
    }

    /// One card of each common kind in a hidden zone, so that a choice there has cards it may
    /// not take.
    fn strew(&mut self, stock: &Stock<'_>, zone: Zone, seat: usize) {
        for role in ["ml", "tc", "gi", "ma"] {
            let Some((_, _, _, f)) = stock.standing.iter().find(|x| x.0 == role) else {
                continue;
            };
            let i = self.place(f, seat, zone);
            if zone == Zone::Library {
                let at = self.world.deck.len().min(1 + self.world.deck.len() / 3);
                self.world.deck.insert(at, i);
            }
        }
    }

    fn place(&mut self, f: &Face, seat: usize, zone: Zone) -> usize {
        let i = self.world.things.len();
        let tag = format!("x{i}");
        self.world
            .things
            .push(Thing::new(&tag, Facts::of(f), seat, zone));
        self.ids.insert(tag, f.oracle_id.clone());
        i
    }

    /// Puts quiet cards into a zone of `seat` until `want` there match.
    fn fill(&mut self, s: &Stock<'_>, zone: Zone, seat: usize, f: &Filt, want: i64) -> Option<()> {
        let fits = |b: &Board, i: usize| {
            let t = &b.world.things[i];
            let whose = if zone == Zone::Field { t.ctl } else { t.owner };
            Some(t.zone == zone && whose == seat && b.world.is(i, f)?)
        };
        let count = |b: &Board| {
            let all = 0..b.world.things.len();
            let ok = all.map(|i| fits(b, i)).collect::<Option<Vec<_>>>()?;
            Some(ok.iter().filter(|x| **x).count() as i64)
        };
        let mut have = count(self)?;
        while have < want {
            let spells = s.standing.iter().filter(|x| x.0 == "gi").map(|x| &x.3);
            let spells = spells.filter(|_| zone != Zone::Field);
            let all = spells.chain(s.more.iter().map(|m| m.0));
            let found = all.into_iter().find_map(|c| {
                // An untapped land of the caster's would ask how to pay.
                let i = self.place(c, seat, zone);
                self.world.things[i].tapped = zone == Zone::Field && c.is("Land");
                let ok = fits(self, i) == Some(true) && s.corpus.supported(&c.oracle_id);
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

    /// The mana for the payment an effect asks for, once its payer is known.
    pub(in crate::proof) fn fund(&mut self, t: &Text) -> Option<()> {
        let costs = text::wanted(&t.ops).into_iter().filter_map(|o| match o {
            Op::Pay(w, cost, _) if !cost.mana.is_empty() => Some((w, cost)),
            _ => None,
        });
        let costs: Vec<_> = costs.collect();
        let (w, cost) = match costs[..] {
            [] => return Some(()),
            [one] => one,
            _ => return None,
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
        // Its own untapped land could pay too: it is tapped.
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

/// Whether a list is of cards seen on top of the caster's library.
fn on_top(s: &Sel) -> bool {
    matches!(s, Sel::Still(_, z) if z == "Library")
}
