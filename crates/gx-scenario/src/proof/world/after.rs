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
            Some(s) => Some(self.one(s)?),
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
        let m = &self.more;
        let ok = m.brawl.is_none()
            && m.active.is_none()
            && m.monarch.is_none()
            && !self.things.iter().any(|t| t.zone == Zone::Stack)
            && matches!(self.step, "main1" | "begin-combat");
        ok.then_some(())?;
        let c = self.you;
        let mut out = Vec::new();
        if self.able_attacker(c) {
            let p = pass_round(c);
            let pre = if self.step == "main1" {
                format!("{p}\n{p}")
            } else {
                p
            };
            out.push(format!("{pre}\np{c} attack done"));
        }
        self.step = "end";
        out.push(format!("p{c} pass-to p{c} end\n{}", pass_round(c)));
        Some(out)
    }

    fn revert_eot(&mut self) -> bool {
        let mut any = false;
        for t in self.things.iter_mut().filter(|t| t.zone == Zone::Field) {
            let exp: Vec<_> = t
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
            let lost = !t.lost.is_empty();
            if t.pump != (0, 0) || !exp.is_empty() || lost || t.card != t.print || t.ctl != t.owner
            {
                any = true;
                t.reverted |= t.card != t.print || lost;
                (t.pump, t.lost, t.card, t.ctl) = ((0, 0), exp, t.print.clone(), t.owner);
            }
            t.damage = 0;
        }
        any
    }

    fn finish_brawl(&mut self, ba: usize, s: usize) -> Option<()> {
        let live = |(i, g): (usize, u32)| {
            (self.things[i].zone == Zone::Field && self.things[i].turns == g).then_some(i)
        };
        let atk: Vec<_> = self
            .more
            .attacking
            .iter()
            .filter_map(|&x| live(x))
            .collect();
        let blk = self.more.blocking.first().and_then(|&x| live(x));
        let hard = |&i: &usize| {
            let t = &self.things[i];
            t.ctl != t.owner || t.has("FirstStrike") || t.has("DoubleStrike") || t.has("Trample")
        };
        (!atk.iter().chain(&blk).any(hard)).then_some(())?;
        let ap: Vec<_> = atk
            .iter()
            .map(|&i| Some((i, self.things[i].size()?.0)))
            .collect::<Option<_>>()?;
        let bp = match blk {
            Some(b) => Some((b, self.things[b].size()?.0)),
            None => None,
        };
        let (d, first) = (
            if ba == self.you { s } else { self.you },
            self.more.attacking.first().map(|x| x.0),
        );
        for (i, p) in ap {
            if Some(i) != first {
                self.combat_hit(i, Pick::Seat(d), p)?;
            } else if let Some((b, bp)) = bp {
                self.combat_hit(i, Pick::Thing(b), p)?;
                self.combat_hit(b, Pick::Thing(i), bp)?;
            }
        }
        self.settle()
    }

    fn finish_attackers(&mut self, a: usize, s: usize, out: &mut Vec<String>) -> Option<()> {
        let t0 = &self.things[0];
        if t0.zone != Zone::Field || t0.turns != 0 {
            return Some(());
        }
        let skip = "FirstStrike DoubleStrike Menace Shadow Horsemanship Fear Intimidate Protection Landwalk Skulk";
        (!skip.split(' ').any(|k| t0.has(k))).then_some(())?;
        let fly = t0.has("Flying");
        if self.things.iter().any(|t| {
            t.zone == Zone::Field
                && t.ctl == s
                && t.creature()
                && !t.tapped
                && (!fly || t.has("Flying") || t.has("Reach"))
        }) {
            out.push(format!("{}\np{s} block done", pass_round(a)));
        }
        self.combat_hit(0, Pick::Seat(s), self.things[0].size()?.0)?;
        self.settle()
    }

    /// Advances to the next upkeep so EOT effects end at cleanup (CR 514.2) and the next player
    /// untaps (CR 502.3, 122.1d).
    pub(in crate::proof) fn cleanup_eot(&mut self) -> Option<Vec<String>> {
        self.advance_upkeep(true)
    }

    /// Advances to the next upkeep when no EOT continuous effect is active (CR 502.3, 602.5b).
    pub(in crate::proof) fn next_upkeep(&mut self) -> Option<Vec<String>> {
        self.advance_upkeep(false)
    }

    fn advance_upkeep(&mut self, eot_only: bool) -> Option<Vec<String>> {
        let (a, m) = (self.active(), &self.more);
        let hand = self.hand[a]
            + self
                .things
                .iter()
                .filter(|t| t.zone == Zone::Hand && t.owner == a && !t.token)
                .count() as i64;
        let step_ok = matches!(
            self.step,
            "main1" | "main2" | "end" | "damage" | "attackers"
        );
        let mode_ok = if eot_only {
            m.eot && !m.non_eot_ce
        } else {
            !m.eot && m.brawl.is_none() && self.step != "upkeep"
        };
        let ok = mode_ok
            && m.monarch.is_none()
            && hand <= 7
            && !self.things.iter().any(|t| t.zone == Zone::Stack)
            && (step_ok || m.brawl.is_some());
        ok.then_some(())?;
        let (next, s) = (a % 4 + 1, crate::template::expand::seats(a - 1).1);
        let pri = m
            .active
            .filter(|_| m.brawl.is_none() || !self.asks.is_empty())
            .unwrap_or(self.you);
        let mut out = Vec::new();
        if self.step == "main1" && self.able_attacker(a) {
            out.push(format!("{0}\n{0}\np{a} attack done", pass_round(a)));
        }
        if let Some(ba) = self.more.brawl {
            self.finish_brawl(ba, s)?;
        } else if self.step == "attackers" {
            self.finish_attackers(a, s, &mut out)?;
        }
        out.push(format!("p{pri} pass-to p{next} upkeep"));
        if eot_only {
            self.revert_eot().then_some(())?;
        } else {
            self.things
                .iter_mut()
                .filter(|t| t.zone == Zone::Field)
                .for_each(|t| t.damage = 0);
        }
        self.settle()?;
        self.things
            .iter_mut()
            .filter(|t| t.zone == Zone::Field && t.ctl == next)
            .for_each(|t| t.untap());
        (self.step, self.more.active, self.more.brawl) = ("upkeep", Some(next), None);
        if eot_only {
            self.more.unclaimed.retain(|w| *w != "until-end-of-turn");
        }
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
        let destroy = |w: &World, i| format!("p{} op DESTROY {}", w.you, w.handle(i));
        match s {
            Shield::Regenerate(i) => {
                if self.things[i].zone == Zone::Field {
                    (self.things[i].tapped, self.things[i].damage) = (true, 0);
                }
                out.push(destroy(self, i));
            }
            Shield::Exile(i) if self.things[i].zone != Zone::Field => {}
            Shield::Exile(i) => {
                (!self.things[i].has("Indestructible") && !self.things[i].token).then_some(())?;
                out.push(destroy(self, i));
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
                out.push(destroy(self, this));
                self.put(this, Zone::Yard)?;
                for (i, back) in v {
                    if self.things[i].zone != Zone::Exile {
                        continue;
                    }
                    self.put(i, back)?;
                    if back == Zone::Field {
                        self.things[i].ctl = self.things[i].owner;
                    }
                }
            }
            Shield::Prevent(p, from, n) => {
                let from = from.or_else(|| {
                    (0..self.things.len()).find(|&i| {
                        Pick::Thing(i) != p
                            && self.things[i].zone == Zone::Field
                            && ["tb", "tc", "mc"].contains(&self.things[i].tag.as_str())
                    })
                })?;
                let through = i64::from(n.is_some());
                let to = match p {
                    Pick::Seat(s) => format!("p{s}"),
                    Pick::Thing(i) => self.handle(i),
                };
                out.push(format!(
                    "p{} op DEAL_DAMAGE {} {to} {}",
                    self.you,
                    self.handle(from),
                    n.unwrap_or(2) + through
                ));
                if through > 0 {
                    self.hurt(from, &[p], through)?;
                }
            }
        }
        Some(())
    }
}
