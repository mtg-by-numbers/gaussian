//! Instruction execution for [`World`].
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::after::Shield;
use super::{Ask, Facts, Prompt, Thing, World, Zone, blank};
use crate::proof::text::{Act, Filt, Num, Op, Place, Sel, Token, Who};

impl World {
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
            Op::May(ops) => self.may(ops),
            Op::UntilEnd(ops) => {
                let was = self.more.in_eot;
                self.more.in_eot = true;
                let res = self.run(ops);
                self.more.in_eot = was;
                res
            }
            Op::If(c, yes, no) => self.run(if self.so(c)? { yes } else { no }),
            Op::Discard(w, n) => self.discard(w, n),
            Op::Edict(w, n, f) => self.edict(w, n, f),
            Op::Sacrifice(s) => {
                let v = self.sel(s)?;
                v.iter()
                    .all(|i| self.things[*i].zone == Zone::Field)
                    .then_some(())?;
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
                let [i] = self.sel(s)?[..] else { return None };
                (self.things[i].zone == Zone::Field).then(|| self.more.host = Some(i))
            }
            Op::Regenerate(s) => self.regenerate(s),
            Op::Later(ops) => {
                self.more.shields.push(Shield::Later(ops.clone()));
                Some(())
            }
            Op::Return(s) => {
                let v = self
                    .sel(s)?
                    .into_iter()
                    .map(|i| (i, self.things[i].last_zone))
                    .collect();
                self.more.shields.push(Shield::Return(v));
                Some(())
            }
            Op::ExileInstead(s) => self.exile_instead(s),
            Op::Prevent(to, from, n) => self.prevent(to, from.as_ref(), n.as_ref()),
            o => self.library_step(o),
        }
    }

    fn change(&mut self, o: &Op) -> Option<()> {
        match o {
            Op::Tap(s, on) => self.each(s, |t| {
                if *on {
                    t.tapped = true;
                } else {
                    t.untap();
                }
                Some(())
            }),
            Op::Pump(s, p, t) => {
                let by = (self.num(p)?, self.num(t)?);
                if by == (0, 0) {
                    self.unclaim("zero-amount");
                }
                self.note_ce();
                self.each(s, |x| {
                    x.pump = (x.pump.0 + by.0, x.pump.1 + by.1);
                    x.creature().then_some(())
                })
            }
            Op::Grant(s, k) => {
                self.note_ce();
                self.each(s, |x| {
                    x.granted.push(k.clone());
                    Some(())
                })
            }
            Op::Counters(s, k, n) => {
                let (n, v) = (self.non_zero(self.num(n)?), self.sel(s)?);
                v.iter()
                    .all(|i| self.things[*i].zone == Zone::Field)
                    .then_some(())?;
                v.into_iter().try_for_each(|i| self.add(i, k, n))
            }
            _ => None,
        }
    }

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
        let n = self.non_zero(self.num(n)?).max(0);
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
            (t.zone == Zone::Field && !t.counters.iter().any(|c| c.0 == "shield")).then_some(())?;
            if !t.has("Indestructible") {
                self.put(i, Zone::Yard)?;
            }
        }
        Some(())
    }

    fn tokens(&mut self, w: &Who, n: &Num, t: &Token) -> Option<()> {
        let n = self.non_zero(self.num(n)?);
        (n <= 8 && t.size.is_none_or(|(_, h)| h > 0)).then_some(())?;
        let spent = t
            .subtypes
            .iter()
            .any(|x| ["Treasure", "Gold", "Food", "Clue", "Lander"].contains(&x.as_str()));
        for s in self.turn_order(w)? {
            // Only the player with the board's priority can be asked about the token's ability.
            (!spent || (s == self.you && !t.tapped)).then_some(())?;
            for _ in 0..n {
                let i = self.new_token(Facts::token(t), s);
                self.things[i].tapped = t.tapped;
            }
        }
        Some(())
    }

    pub(super) fn new_token(&mut self, of: Facts, s: usize) -> usize {
        let k = self.things.iter().filter(|t| t.token).count() + 1;
        let mut x = Thing::new(&format!("k{k}"), of, s, Zone::Field);
        x.token = true;
        self.things.push(x);
        self.more.made.push((self.things.len() - 1, 0));
        self.more.born.push(self.things.len() - 1);
        self.things.len() - 1
    }

    fn edict(&mut self, w: &Who, n: &Num, f: &Filt) -> Option<()> {
        let n = self.non_zero(self.num(n)?);
        let mut gone = Vec::new();
        for s in self.turn_order(w)? {
            let mine = self.mine(s, Zone::Field, f)?;
            gone.extend(self.pick(s, &mine, n, |t| t.zone == Zone::Field)?);
        }
        gone.into_iter().try_for_each(|i| self.put(i, Zone::Yard))
    }

    fn shift(&mut self, s: &Sel, p: &Place) -> Option<()> {
        let list = self.sel(s)?;
        (list.len() < 2 || !matches!(p, Place::Top | Place::Bottom)).then_some(())?;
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
            Place::Top | Place::Bottom => {
                self.put(i, Zone::Library)?;
                if self.things[i].owner == self.you {
                    let at = if *p == Place::Top { 0 } else { self.deck.len() };
                    self.deck.insert(at, i);
                }
                Some(())
            }
            Place::Field(tapped, own) => {
                let tapped = *tapped || self.things[i].card.enters_tapped;
                let types = &self.things[i].card.types;
                (!types.is_empty() && types.iter().all(|k| k != "Instant" && k != "Sorcery"))
                    .then_some(())?;
                self.put(i, Zone::Field)?;
                let ctl = if *own { self.things[i].owner } else { self.you };
                self.more.non_eot_ce |= ctl != self.things[i].owner;
                (self.things[i].tapped, self.things[i].ctl) = (tapped, ctl);
                Some(())
            }
        }
    }

    pub(super) fn note_ce(&mut self) {
        if self.more.in_eot {
            self.more.eot = true;
            self.unclaim("until-end-of-turn");
        } else {
            self.more.non_eot_ce = true;
        }
    }

    /// "You may remove a counter" from what has no such counter: the choice is impossible, so
    /// nothing is asked (CR 101.3, 608.2d).
    fn nothing_to_remove(&self, ops: &[Op]) -> bool {
        match ops {
            [Op::Noted(_, inner)] => self.nothing_to_remove(inner),
            [Op::Take(s, k, _)] => self.sel(s).is_some_and(|v| {
                v.iter().all(|i| {
                    let held = &self.things[*i].counters;
                    !held.iter().any(|c| k.as_ref().is_none_or(|k| c.0 == *k))
                })
            }),
            _ => false,
        }
    }

    /// Optional instructions (CR 608.2d): accepts either a yes/no or a combined prompt.
    fn may(&mut self, ops: &[Op]) -> Option<()> {
        let yes = Ask::say(self.you, "yes");
        if let Some(combined) = super::library::optional(ops) {
            let (at, mut single) = (self.asks.len(), self.clone());
            single.run(&combined)?;
            let one = single.asks.split_off(at);
            self.run(ops)?;
            let two = self.asks.split_off(at);
            let flat = |ps: &[Prompt]| -> Option<Vec<Ask>> {
                ps.iter()
                    .map(|p| match p {
                        Prompt::One(a) => Some(a.clone()),
                        Prompt::Either(_, b) if b.len() == 1 => Some(b[0].clone()),
                        Prompt::Either(..) => None,
                    })
                    .collect()
            };
            if let (Some(a), Some(b)) = (flat(&one), flat(&two)) {
                self.asks.push(Prompt::Either(a, [vec![yes], b].concat()));
            } else {
                self.asks = [single.asks, one].concat();
            }
            return Some(());
        }
        if matches!(ops, [Op::Do(Act::TapOrUntap(_))])
            || matches!(ops, [Op::Noted(_, inner)] if matches!(&inner[..], [Op::Do(Act::TapOrUntap(_))]))
        {
            let at = self.asks.len();
            self.run(ops)?;
            if let [Prompt::One(a)] = &self.asks[at..] {
                let a = a.clone();
                self.asks.truncate(at);
                self.asks
                    .push(Prompt::Either(vec![yes, a.clone()], vec![a]));
            }
            return Some(());
        }
        if self.nothing_to_remove(ops) {
            return Some(());
        }
        self.push_ask(yes);
        self.run(ops)
    }
}
