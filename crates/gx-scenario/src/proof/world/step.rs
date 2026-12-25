//! What each instruction of an ability does to the model's board.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Ask, Facts, Thing, World, Zone, blank};
use crate::proof::text::{Filt, Num, Op, Place, Sel, Token, Who};

impl World {
    /// Follows one instruction. `None`: something this model does not know.
    pub(super) fn step(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::Draw(w, n) => self.top(w, n, Zone::Hand),
            Op::Mill(w, n) => self.top(w, n, Zone::Yard),
            Op::Gain(w, n) => self.life(w, n, 1),
            Op::Lose(w, n) => self.life(w, n, -1),
            Op::Damage(from, to, n) => self.damage(from, to, n),
            Op::Counter(s) => self.counter(s),
            Op::Destroy(s) => self.destroy(s),
            Op::Move(s, p) => self.shift(s, p),
            Op::Tokens(w, n, t) => self.tokens(w, n, t),
            Op::May(ops) => {
                self.asks.push(Ask {
                    seat: self.you,
                    offered: Vec::new(),
                    not: Vec::new(),
                    answers: vec!["yes".into()],
                });
                self.run(ops)
            }
            Op::If(c, yes, no) => {
                let ops = if self.so(c)? { yes } else { no };
                self.run(ops)
            }
            Op::Discard(w, n) => self.discard(w, n),
            Op::Edict(w, n, f) => self.edict(w, n, f),
            Op::Sacrifice(s) => {
                let v = self.sel(s)?;
                (v.iter().all(|i| self.things[*i].zone == Zone::Field)).then_some(())?;
                v.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
            }
            Op::Sort(yard, n) => self.sort(*yard, n),
            Op::Tap(..) | Op::Pump(..) | Op::Grant(..) | Op::Counters(..) => self.change(o),
        }
    }

    /// An instruction that changes permanents and moves none.
    fn change(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::Tap(s, on) => self.each(s, |t| {
                t.tapped = *on;
                Some(())
            }),
            Op::Pump(s, p, t) => {
                let by = (self.num(p)?, self.num(t)?);
                self.each(s, |x| {
                    x.pump = (x.pump.0 + by.0, x.pump.1 + by.1);
                    x.creature().then_some(())
                })
            }
            Op::Grant(s, k) => self.each(s, |x| {
                x.granted.push(k.clone());
                Some(())
            }),
            Op::Counters(s, k, n) => {
                let n = self.num(n)?;
                self.each(s, |x| {
                    x.creature().then_some(())?;
                    // Two kinds on one creature may cancel (CR 704.5q): not read here.
                    match x.counters.first_mut() {
                        Some((have, m)) if have == k => *m += n,
                        Some(_) => return None,
                        None if n > 0 => x.counters.push((k.clone(), n)),
                        None => {}
                    }
                    Some(())
                })
            }
            _ => None,
        }
    }

    /// Changes each permanent of `s`; `None` when one is no permanent.
    fn each(&mut self, s: &Sel, mut f: impl FnMut(&mut Thing) -> Option<()>) -> Option<()> {
        for i in self.sel(s)? {
            let t = &mut self.things[i];
            (t.zone == Zone::Field).then_some(())?;
            f(t)?;
        }
        Some(())
    }

    fn life(&mut self, w: &Who, n: &Num, sign: i64) -> Option<()> {
        let n = self.num(n)?.max(0);
        for s in self.seats(w)? {
            self.life[s] += sign * n;
        }
        Some(())
    }

    fn counter(&mut self, s: &Sel) -> Option<()> {
        for i in self.sel(s)? {
            let t = &mut self.things[i];
            (t.zone == Zone::Stack && i != self.this).then_some(())?;
            (t.zone, t.moved) = (Zone::Yard, true);
        }
        Some(())
    }

    fn destroy(&mut self, s: &Sel) -> Option<()> {
        for i in self.sel(s)? {
            let t = &self.things[i];
            (t.zone == Zone::Field).then_some(())?;
            if !t.has("Indestructible") {
                self.put(i, Zone::Yard)?;
            }
        }
        Some(())
    }

    /// Each player's tokens, in turn order.
    fn tokens(&mut self, w: &Who, n: &Num, t: &Token) -> Option<()> {
        let n = self.num(n)?;
        (n <= 8 && t.size.is_none_or(|(_, h)| h > 0)).then_some(())?;
        for s in self.turn_order(w)? {
            for _ in 0..n {
                let k = self.things.iter().filter(|t| t.token).count() + 1;
                let mut x = Thing::new(&format!("k{k}"), Facts::token(t), s, Zone::Field);
                (x.token, x.tapped) = (true, t.tapped);
                self.things.push(x);
            }
        }
        Some(())
    }

    /// Each player of `w` picks `n` of theirs that `f` takes, then all go at once.
    fn edict(&mut self, w: &Who, n: &Num, f: &Filt) -> Option<()> {
        let n = self.num(n)?;
        let mut gone = Vec::new();
        for s in self.turn_order(w)? {
            let mut mine = Vec::new();
            for i in 0..self.things.len() {
                let t = &self.things[i];
                if t.zone == Zone::Field && t.ctl == s && self.is(i, f)? {
                    mine.push(i);
                }
            }
            gone.extend(self.pick(s, &mine, n, |t| t.zone == Zone::Field, true)?);
        }
        gone.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
    }

    fn shift(&mut self, s: &Sel, p: &Place) -> Option<()> {
        let list = self.sel(s)?;
        // Several cards that go to one library have an order to choose (CR 401.4).
        (list.len() < 2 || !matches!(p, Place::Top | Place::Bottom)).then_some(())?;
        // Blank cards of a hand or a graveyard would move too.
        if let Sel::Yard(w, f) | Sel::Hand(w, f) = s {
            let of = if matches!(s, Sel::Yard(..)) {
                &self.yard
            } else {
                &self.hand
            };
            (self.total(of, w)? == 0 || !blank(f)?).then_some(())?;
        }
        list.into_iter().try_for_each(|i| self.move_one(i, p))
    }

    fn move_one(&mut self, i: usize, p: &Place) -> Option<()> {
        match p {
            Place::Hand => self.put(i, Zone::Hand),
            Place::Exile => self.put(i, Zone::Exile),
            Place::Yard => self.put(i, Zone::Yard),
            Place::Top | Place::Bottom => {
                self.put(i, Zone::Library)?;
                if self.things[i].owner == self.you {
                    let at = if *p == Place::Top { 0 } else { self.deck.len() };
                    self.deck.insert(at, i);
                }
                Some(())
            }
            Place::Field(tapped, own) => {
                let perm = |k: &String| k != "Instant" && k != "Sorcery";
                let types = &self.things[i].card.types;
                (!types.is_empty() && types.iter().all(perm)).then_some(())?;
                self.put(i, Zone::Field)?;
                let you = self.you;
                let t = &mut self.things[i];
                (t.tapped, t.ctl) = (*tapped, if *own { t.owner } else { you });
                Some(())
            }
        }
    }
}
