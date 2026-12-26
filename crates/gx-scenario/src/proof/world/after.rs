//! Shields, delayed triggers, and end-of-turn cleanup (CR 514.2, 603.7, 610.3, 614.6, 615.1, 701.19).
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Pick, World, Zone};
use crate::proof::text::{Aim, Num, Op, Sel};
use crate::template::pass_round;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shield {
    Regenerate(usize),
    Prevent(Pick, Option<usize>, Option<i64>),
    Exile(usize),
    Later(Vec<Op>),
    Return(Vec<(usize, Zone)>),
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
        self.sel(s)?
            .into_iter()
            .for_each(|i| self.more.shields.push(Shield::Exile(i)));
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
        self.aimed(to)?
            .into_iter()
            .for_each(|p| self.more.shields.push(Shield::Prevent(p, from, n)));
        Some(())
    }

    fn able_attacker(&self, seat: usize) -> bool {
        self.things.iter().any(|t| {
            let new = (t.moved || t.token || t.sick) && !t.has("Haste");
            t.zone == Zone::Field
                && t.ctl == seat
                && t.creature()
                && !t.tapped
                && !new
                && !t.has("Defender")
        })
    }

    fn pass_on(&mut self) -> Option<Vec<String>> {
        let busy = self.more.brawl.is_some()
            || self.more.active.is_some()
            || self.more.monarch.is_some()
            || self.things.iter().any(|t| t.zone == Zone::Stack)
            || !matches!(self.step, "main1" | "begin-combat");
        (!busy).then_some(())?;
        let c = self.you;
        let mut out = Vec::new();
        if self.able_attacker(c) {
            let pass = match self.step {
                "main1" => format!("{0}\n{0}\np{c} attack done", pass_round(c)),
                "begin-combat" => format!("{}\np{c} attack done", pass_round(c)),
                _ => return None,
            };
            out.push(pass);
        }
        self.step = "end";
        out.push(format!("p{c} pass-to p{c} end\n{}", pass_round(c)));
        Some(out)
    }

    fn revert_eot(&mut self) -> bool {
        let mut any = false;
        for t in self.things.iter_mut().filter(|t| t.zone == Zone::Field) {
            let expired: Vec<String> = t
                .granted
                .drain(..)
                .filter(|k| {
                    !t.print.keywords.contains(k)
                        && !t
                            .counters
                            .iter()
                            .any(|c| c.0.replace('-', "").eq_ignore_ascii_case(k))
                })
                .collect();
            let had_lost = !t.lost.is_empty();
            if t.pump != (0, 0)
                || !expired.is_empty()
                || had_lost
                || t.card != t.print
                || t.ctl != t.owner
            {
                any = true;
                t.reverted |= t.card != t.print || had_lost;
                (t.pump, t.lost, t.card, t.ctl) = ((0, 0), expired, t.print.clone(), t.owner);
            }
            t.damage = 0;
        }
        any
    }

    /// Advances to the next upkeep so EOT effects end at cleanup (CR 514.2) and the next player
    /// untaps (CR 502.3, 122.1d).
    pub(in crate::proof) fn cleanup_eot(&mut self) -> Option<Vec<String>> {
        if !self.more.eot || self.more.non_eot_ce || self.more.brawl.is_some() {
            return None;
        }
        let a = self.active();
        let in_hand = self.hand[a]
            + self
                .things
                .iter()
                .filter(|t| t.zone == Zone::Hand && t.owner == a && !t.token)
                .count() as i64;
        let busy = self.more.monarch.is_some()
            || in_hand > 7
            || self.things.iter().any(|t| t.zone == Zone::Stack)
            || !matches!(self.step, "main1" | "main2" | "end");
        if busy {
            return None;
        }
        let next = a % 4 + 1;
        let mut out = Vec::new();
        if self.step == "main1" && self.able_attacker(a) {
            out.push(format!("{0}\n{0}\np{a} attack done", pass_round(a)));
        }
        out.push(format!("p{a} pass-to p{next} upkeep"));
        self.revert_eot().then_some(())?;
        self.settle()?;
        self.things
            .iter_mut()
            .filter(|t| t.zone == Zone::Field && t.ctl == next)
            .for_each(|t| t.untap());
        (self.step, self.more.active) = ("upkeep", Some(next));
        Some(out)
    }

    pub(in crate::proof) fn afterwards(&mut self) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for s in std::mem::take(&mut self.more.shields) {
            self.apply_shield(s, &mut out)?;
            self.settle()?;
        }
        Some(out)
    }

    fn apply_shield(&mut self, s: Shield, out: &mut Vec<String>) -> Option<()> {
        match s {
            Shield::Regenerate(i) => {
                if self.things[i].zone == Zone::Field {
                    (self.things[i].tapped, self.things[i].damage) = (true, 0);
                }
                out.push(format!("p{} op DESTROY {}", self.you, self.handle(i)));
            }
            Shield::Exile(i) => {
                if self.things[i].zone != Zone::Field {
                    return Some(());
                }
                (!self.things[i].has("Indestructible") && !self.things[i].token).then_some(())?;
                out.push(format!("p{} op DESTROY {}", self.you, self.handle(i)));
                self.put(i, Zone::Exile)?;
            }
            Shield::Later(ops) => {
                out.extend(self.pass_on()?);
                let asked = self.asks.len();
                self.run(&ops)?;
                (self.asks.len() == asked).then_some(())?;
            }
            Shield::Return(v) => {
                let this = self.this;
                (self.things[this].zone == Zone::Field && !self.things[this].has("Indestructible"))
                    .then_some(())?;
                out.push(format!("p{} op DESTROY {}", self.you, self.handle(this)));
                self.put(this, Zone::Yard)?;
                for (i, back) in v {
                    if self.things[i].zone == Zone::Exile {
                        self.put(i, back)?;
                        if back == Zone::Field {
                            self.things[i].ctl = self.things[i].owner;
                        }
                    }
                }
            }
            Shield::Prevent(p, from, n) => self.prevent_shield(p, from, n, out)?,
        }
        Some(())
    }

    fn prevent_shield(
        &mut self,
        p: Pick,
        from: Option<usize>,
        n: Option<i64>,
        out: &mut Vec<String>,
    ) -> Option<()> {
        let from = from.or_else(|| {
            (0..self.things.len()).find(|&i| {
                let t = &self.things[i];
                Pick::Thing(i) != p
                    && t.zone == Zone::Field
                    && ["tb", "tc", "mc"].contains(&t.tag.as_str())
            })
        })?;
        let through = i64::from(n.is_some());
        let to = match p {
            Pick::Seat(s) => format!("p{s}"),
            Pick::Thing(i) => self.handle(i),
        };
        let (y, src, dmg) = (self.you, self.handle(from), n.unwrap_or(2) + through);
        out.push(format!("p{y} op DEAL_DAMAGE {src} {to} {dmg}"));
        if through > 0 {
            self.hurt(from, &[p], through)?;
        }
        Some(())
    }
}
