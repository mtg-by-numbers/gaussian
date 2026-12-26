//! What each instruction of an ability does to the model's board.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::after::Shield;
use super::{Ask, Facts, Thing, World, Zone, blank};
use crate::proof::text::{Act, Filt, Num, Op, Place, Sel, Token, Who};

impl World {
    /// Follows one instruction. `None`: something this model does not know.
    pub(super) fn step(&mut self, o: &Op) -> Option<()> {
        let r = self.step_in(o); // WHY
        if r.is_none() && std::env::var_os("GX_WHY").is_some() { super::super::why(&format!("op {o:?}")); } // WHY
        r // WHY
    } // WHY
    fn step_in(&mut self, o: &Op) -> Option<()> { // WHY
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
            Op::May(ops) if super::library::optional(ops).is_some() => {
                self.run(&super::library::optional(ops)?)
            }
            // One question with three answers.
            Op::May(ops) if matches!(ops[..], [Op::Do(Act::TapOrUntap(_))]) => self.run(ops),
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
            Op::Noted(r, ops) => self.noted(*r, ops),
            Op::Value(n) => {
                let n = self.num(n)?;
                self.more.values.insert(self.more.now? as usize, n);
                Some(())
            }
            Op::Pay(w, cost, may) => self.payment(w, cost, *may),
            Op::Each(w, k, ops) => {
                for s in self.turn_order(w)? {
                    self.more.bound.insert(*k, s);
                    self.run(ops)?;
                }
                Some(())
            }
            Op::Tap(..) | Op::Pump(..) | Op::Grant(..) | Op::Counters(..) => self.change(o),
            Op::Control(..) | Op::Become(..) | Op::Take(..) | Op::Give(..) | Op::Do(_) => {
                self.act_step(o)
            }
            Op::Attach(s) => {
                let v = self.sel(s)?;
                let there = v.len() == 1 && self.things[v[0]].zone == Zone::Field;
                there.then(|| self.more.host = Some(v[0]))
            }
            Op::Regenerate(s) => self.regenerate(s),
            Op::Later(end, ops) => {
                self.more.shields.push(Shield::Later(*end, ops.clone()));
                Some(())
            }
            Op::Return(s) => {
                let v = self.sel(s)?;
                self.more.shields.push(Shield::Return(v));
                Some(())
            }
            Op::ExileInstead(s) => self.exile_instead(s),
            Op::Prevent(to, from, n) => self.prevent(to, from.as_ref(), n.as_ref()),
            o => self.library_step(o),
        }
    }

    /// An instruction that changes permanents and moves none.
    fn change(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::Tap(s, on) => self.each(s, |t| {
                // A stun counter goes instead of an untapping (CR 122.1d).
                let stun = t.counters.iter().position(|c| c.0 == "stun" && c.1 > 0);
                match stun.filter(|_| !on && t.tapped) {
                    Some(k) => t.counters[k].1 -= 1,
                    None => t.tapped = *on,
                }
                t.counters.retain(|c| c.1 > 0);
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
                let v = self.sel(s)?;
                let there = |i: &usize| self.things[*i].zone == Zone::Field;
                v.iter().all(there).then_some(())?;
                v.into_iter().try_for_each(|i| self.add(i, k, n))
            }
            _ => None,
        }
    }

    /// Changes each permanent of `s`; `None` when one is no permanent.
    pub(super) fn each(
        &mut self,
        s: &Sel,
        mut f: impl FnMut(&mut Thing) -> Option<()>,
    ) -> Option<()> {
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
            self.more.lives.push((s, sign * n));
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
            // A shield counter would be removed instead (CR 122.1c).
            (!t.counters.iter().any(|c| c.0 == "shield")).then_some(())?;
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
                let i = self.new_token(Facts::token(t), s);
                self.things[i].tapped = t.tapped;
            }
        }
        Some(())
    }

    /// A token of seat `s`: the next handle.
    pub(super) fn new_token(&mut self, of: Facts, s: usize) -> usize {
        let k = self.things.iter().filter(|t| t.token).count() + 1;
        let mut x = Thing::new(&format!("k{k}"), of, s, Zone::Field);
        x.token = true;
        self.things.push(x);
        self.more.made.push((self.things.len() - 1, 0));
        self.things.len() - 1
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
        if *p == Place::Shuffled {
            return self.shuffled_in(&list);
        }
        list.into_iter().try_for_each(|i| self.move_one(i, p))
    }

    pub(super) fn move_one(&mut self, i: usize, p: &Place) -> Option<()> {
        match p {
            Place::Hand => self.put(i, Zone::Hand),
            Place::Exile => self.put(i, Zone::Exile),
            Place::Yard => self.put(i, Zone::Yard),
            Place::Shuffled => None,
            Place::Top | Place::Bottom | Place::Under(_) => {
                self.put(i, Zone::Library)?;
                if self.things[i].owner == self.you {
                    let at = match p {
                        Place::Top => 0,
                        Place::Under(k) => usize::try_from(k - 1).ok()?,
                        _ => self.deck.len(),
                    };
                    (at <= self.deck.len()).then_some(())?;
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
                self.more.monstrous &= i != self.this;
                Some(())
            }
        }
    }
}
