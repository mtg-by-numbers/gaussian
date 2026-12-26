//! What an ability leaves behind for the rest of the turn, shown by what happens next: a shield
//! against destruction or damage, a graveyard that becomes exile.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Pick, World, Zone};
use crate::proof::text::{Aim, Num, Op, Sel};
use crate::template::pass_round;

/// Something that waits for an event of this turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shield {
    /// The next destruction of the thing is replaced (CR 701.19a).
    Regenerate(usize),
    /// Damage to it is prevented: that much, or all of it; from one source, or from any
    /// (CR 615.1a, 615.7).
    Prevent(Pick, Option<usize>, Option<i64>),
    /// It is exiled if it would go to a graveyard (CR 614.6).
    Exile(usize),
    /// Instructions for the next end step, or for the upkeep of the next turn.
    Later(bool, Vec<Op>),
    /// Exiled cards that return as the source leaves the battlefield.
    Return(Vec<usize>),
}

impl World {
    pub(super) fn regenerate(&mut self, s: &Sel) -> Option<()> {
        for i in self.sel(s)? {
            let t = &self.things[i];
            (t.zone == Zone::Field && !t.has("Indestructible")).then_some(())?;
            self.more.shields.push(Shield::Regenerate(i));
        }
        Some(())
    }

    pub(super) fn exile_instead(&mut self, s: &Sel) -> Option<()> {
        for i in self.sel(s)? {
            self.more.shields.push(Shield::Exile(i));
        }
        Some(())
    }

    pub(super) fn prevent(&mut self, to: &Aim, from: Option<&Sel>, n: Option<&Num>) -> Option<()> {
        let from = match from {
            Some(s) => match self.sel(s)?[..] {
                [i] => Some(i),
                _ => return None,
            },
            None => None,
        };
        let n = match n {
            Some(n) => Some(self.num(n)?),
            None => None,
        };
        for p in self.aimed(to)? {
            self.more.shields.push(Shield::Prevent(p, from, n));
        }
        Some(())
    }

    /// Passes on to the end step of this turn, or to the upkeep of the next one, and through the
    /// round of passes that resolves what triggers there.
    fn pass_on(&mut self, end: bool) -> Option<Vec<String>> {
        self.more.brawl.is_none().then_some(())?;
        // Another trigger, or a card drawn by the monarch, would come between.
        (self.more.active.is_none() && self.more.monarch.is_none()).then_some(())?;
        let c = self.you;
        let able = |t: &super::Thing| {
            let here = t.zone == Zone::Field && t.ctl == c && t.creature() && !t.tapped;
            let new = (t.moved || t.token) && !t.has("Haste");
            here && !new && !t.has("Defender")
        };
        let mut out = Vec::new();
        if self.things.iter().any(able) {
            out.push(format!("{0}\n{0}\np{c} attack done", pass_round(c)));
        }
        if end {
            self.step = "end";
            out.push(format!("p{c} pass-to p{c} end\n{}", pass_round(c)));
            return Some(out);
        }
        // The cleanup step (CR 514.2), and the untap step of the next player (CR 502.3).
        let next = c % 4 + 1;
        for t in self.things.iter_mut().filter(|t| t.zone == Zone::Field) {
            let same = t.pump == (0, 0) && t.granted.is_empty() && t.lost.is_empty();
            let owned = t.ctl == t.owner && (t.card == t.print || t.token);
            let stunned = t.counters.iter().any(|c| c.0 == "stun");
            (same && owned && !stunned).then_some(())?;
            t.damage = 0;
            t.tapped &= t.ctl != next;
        }
        (self.step, self.more.active) = ("upkeep", Some(next));
        out.push(format!("p{c} pass-to p{next} upkeep\n{}", pass_round(next)));
        Some(out)
    }

    /// Makes happen what each shield waits for: the lines that do it, and the board afterwards.
    /// Destruction and damage come from outside the game, so nothing but the shield answers.
    pub(in crate::proof) fn afterwards(&mut self) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for s in std::mem::take(&mut self.more.shields) {
            match s {
                Shield::Regenerate(i) => {
                    let t = &mut self.things[i];
                    // It may have died of something else.
                    if t.zone == Zone::Field {
                        (t.tapped, t.damage) = (true, 0);
                    }
                    out.push(format!("p{} op DESTROY {}", self.you, self.handle(i)));
                }
                Shield::Exile(i) => {
                    if self.things[i].zone != Zone::Field {
                        continue;
                    }
                    (!self.things[i].has("Indestructible") && !self.things[i].token)
                        .then_some(())?;
                    out.push(format!("p{} op DESTROY {}", self.you, self.handle(i)));
                    self.put(i, Zone::Exile)?;
                }
                Shield::Later(end, ops) => {
                    out.extend(self.pass_on(end)?);
                    let asked = self.asks.len();
                    self.run(&ops)?;
                    // Its choices would be asked for here: not written.
                    (self.asks.len() == asked).then_some(())?;
                }
                Shield::Return(v) => {
                    let this = self.this;
                    let t = &self.things[this];
                    (t.zone == Zone::Field && !t.has("Indestructible")).then_some(())?;
                    out.push(format!("p{} op DESTROY {}", self.you, self.handle(this)));
                    self.put(this, Zone::Yard)?;
                    for i in v {
                        // A token does not come back (CR 111.8).
                        if self.things[i].zone == Zone::Exile {
                            self.put(i, Zone::Field)?;
                            let t = &mut self.things[i];
                            t.ctl = t.owner;
                        }
                    }
                }
                Shield::Prevent(p, from, n) => {
                    // Without a named source, a plain creature that is not the one protected.
                    let plain = |i: &usize| {
                        let t = &self.things[*i];
                        let other = Pick::Thing(*i) != p;
                        other && t.zone == Zone::Field && ["tb", "tc", "mc"].contains(&&*t.tag)
                    };
                    let from = match from {
                        Some(i) => i,
                        None => (0..self.things.len()).find(plain)?,
                    };
                    let through = i64::from(n.is_some());
                    let to = match p {
                        Pick::Seat(s) => format!("p{s}"),
                        Pick::Thing(i) => self.handle(i),
                    };
                    let n = n.unwrap_or(2) + through;
                    let by = self.handle(from);
                    out.push(format!("p{} op DEAL_DAMAGE {by} {to} {n}", self.you));
                    if through > 0 {
                        self.hurt(from, &[p], through)?;
                    }
                }
            }
        }
        self.settle()?;
        Some(out)
    }
}
