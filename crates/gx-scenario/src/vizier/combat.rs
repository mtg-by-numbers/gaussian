//! Declaring attackers and blockers (docs/compliance.md#driving).

use super::Driver;
use super::drive::Reached;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Target};

impl Driver<'_> {
    /// The engine slot an alias names, `usize::MAX` when unbound (so the
    /// declaration itself reports the unknown alias, in written order).
    fn slot_of(&mut self, alias: &str) -> usize {
        match self.handle(alias) {
            Ok(Arg::Handle(h)) => self.eng.handle_slot(&h).unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
    }

    /// The pairs in the order the engine takes them: ascending blocker slot,
    /// then every pair on one attacker together. A declaration is one action
    /// (CR 509.1a), but once a creature blocks an attacker with menace the
    /// engine offers only blocks that complete it (CR 509.1b, 702.111b).
    fn block_order<'p>(&mut self, pairs: &'p [(String, String)]) -> Vec<&'p (String, String)> {
        let mut order: Vec<_> = pairs.iter().collect();
        order.sort_by_key(|(b, _)| self.slot_of(b));
        let attackers: Vec<&str> = order.iter().map(|(_, at)| at.as_str()).collect();
        order.sort_by_key(|(_, at)| attackers.iter().position(|a| a == at));
        order
    }

    pub(super) fn attack(
        &mut self,
        idx: usize,
        by: usize,
        attackers: &[(String, Option<Target>)],
        at: &Target,
        bands: &[Vec<String>],
        hold: bool,
    ) -> Result<(), Refusal> {
        self.blockers_declared = false;
        self.forced_assigns = None;
        let mut manual = false;
        let reached = self.pass_until(by, "attackers")?;
        if matches!(reached, Reached::Payment | Reached::Question)
            || (reached == Reached::Declaration
                && self.auto_declined
                && self.attack_follows_cancel(idx, by))
        {
            return Ok(());
        }
        if reached == Reached::Declaration {
            // The engine's attacker cursor only moves forward (CR 508.1a), so
            // declare in ascending slot order whatever order the case wrote.
            let mut order: Vec<&(String, Option<Target>)> = attackers.iter().collect();
            order.sort_by_key(|(x, _)| self.slot_of(x));
            let mut defending = Vec::new();
            for (x, own) in order {
                let to = own.as_ref().unwrap_or(at);
                let who = self.defender_of(to)?;
                if !defending.contains(&who) {
                    defending.push(who);
                }
                let (h, t) = (self.handle(x)?, self.target(to)?);
                self.apply(by, Verb::Attack, vec![h, t])?;
            }
            let prep = self.begin_pay(idx, by)?;
            self.done(by, "attackers", Verb::Attack)?;
            self.announce_bands(by, bands)?;
            // No attack cost: the payment line is for what the attack leads to (CR 508.1h, 118.12).
            let prep = match prep {
                Some(prep) if self.at_priority()? && self.pay_none()? => {
                    let _ = prep;
                    self.eng.set_autopay(true);
                    None
                }
                prep => prep,
            };
            manual = prep.is_some();
            if prep.is_some() {
                self.finish_or_resolve(idx, prep, None)?;
            } else if self.read()?.decision == Some((by as u8, "attackers")) {
                self.auto_declined = true;
            }
            if !attackers.is_empty() {
                self.attacks[by] += 1;
                defending.sort_unstable();
                self.defending = defending;
            }
        } else if !attackers.is_empty() {
            return Err(Refusal::illegal("no attackers declaration for that player"));
        }
        if hold || manual {
            Ok(())
        } else {
            self.finish_combat()
        }
    }

    /// The band choice that follows the declaration (CR 508.1e), asked per
    /// leader: a band's leader is the one member the choice does not list as a
    /// bandmate (the others are), so a leader outside the band is passed with
    /// `done` until it is that member; then the other members are picked in
    /// written order and `done` closes the band. A trailing `done` passes the
    /// leaders the case did not write.
    fn announce_bands(&mut self, by: usize, bands: &[Vec<String>]) -> Result<(), Refusal> {
        let done = || Arg::Word("done".into());
        for band in bands {
            let mut hs = Vec::new();
            for x in band {
                hs.push(self.handle(x)?);
            }
            loop {
                if self.read()?.decision != Some((by as u8, "choose")) {
                    return Err(Refusal::illegal("no band may be announced for that attack"));
                }
                let lead: Vec<usize> = (0..hs.len())
                    .filter(|&i| !matches!(&hs[i], Arg::Handle(h) if self.eng.band_offered(h)))
                    .collect();
                if let [lead] = lead[..] {
                    for h in hs
                        .iter()
                        .enumerate()
                        .filter(|&(i, _)| i != lead)
                        .map(|(_, h)| h)
                    {
                        self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), h.clone()])?;
                    }
                    break;
                }
                self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), done()])?;
            }
            self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), done()])?;
        }
        let handles: Vec<String> = self.handles.values().cloned().collect();
        while self.read()?.decision == Some((by as u8, "choose"))
            && (!bands.is_empty() || handles.iter().any(|h| self.eng.band_offered(h)))
        {
            self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), done()])?;
        }
        Ok(())
    }

    /// The player an attack at `t` is made against: the player itself, or a
    /// planeswalker's controller (CR 508.5).
    fn defender_of(&mut self, t: &Target) -> Result<usize, Refusal> {
        let a = match t {
            Target::Player(p) => return Ok(*p),
            Target::Object(a) => a,
        };
        let slot = self.slot_of(a);
        self.read()?
            .zones
            .iter()
            .filter(|z| z.0 == crate::dsl::Zone::Battlefield)
            .flat_map(|z| z.2.iter())
            .find(|o| o.slot == slot)
            .map(|o| usize::from(o.controller))
            .ok_or_else(|| Refusal::illegal(format!("${a} is not a permanent to attack")))
    }

    pub(super) fn block(
        &mut self,
        idx: usize,
        by: usize,
        pairs: &[(String, String)],
    ) -> Result<(), Refusal> {
        if self.pass_until(by, "blockers")? == Reached::Declaration {
            for (b, at) in self.block_order(pairs) {
                let args = vec![self.handle(b)?, self.handle(at)?];
                self.apply(by, Verb::Block, args)?;
            }
            let prep = self.begin_pay(idx, by)?;
            self.done(by, "blockers", Verb::Block)?;
            self.blockers_declared = true;
            if prep.is_some() {
                self.finish_or_resolve(idx, prep, None)?;
            } else if self.read()?.decision == Some((by as u8, "blockers")) {
                self.auto_declined = true;
            }
        } else if !pairs.is_empty() {
            return Err(Refusal::illegal("no blockers declaration for that player"));
        } else {
            self.blockers_declared = true;
        }
        Ok(())
    }

    /// Where `by` declares blocks while the engine asks `asked` for theirs. The attacking player is asked only where
    /// they declare for everybody, and the defending players in turn order (CR 509.1, 802.4a): one before `asked` had
    /// no block to make, and naming none says so. `None` for one whose turn to declare may come.
    pub(super) fn past_block(
        &self,
        by: usize,
        asked: usize,
        active: u8,
    ) -> Option<Result<Reached, Refusal>> {
        let n = self.case.labels.len();
        let turn = |p: usize| (p + n - usize::from(active)) % n;
        let defends = self.defending.contains(&by);
        if defends && turn(by) > turn(asked) && turn(asked) != 0 {
            return None;
        }
        let none =
            matches!(&self.case.actions[self.at], Act::Block { pairs, .. } if pairs.is_empty());
        Some(if none && turn(asked) != 0 && defends {
            Ok(Reached::Passed)
        } else {
            Err(Refusal::illegal("no blockers declaration for that player"))
        })
    }

    /// Ends a declaration the engine has not closed itself (it closes one
    /// when no other creature can join it).
    fn done(&mut self, by: usize, kind: &str, verb: Verb) -> Result<(), Refusal> {
        match self.read()?.decision {
            Some((p, k)) if usize::from(p) == by && k == kind => {
                self.apply(by, verb, vec![Arg::Word("done".into())])
            }
            _ => Ok(()),
        }
    }
}

impl Driver<'_> {
    /// `seat` is asked `asked` before `by` can declare attackers: where the
    /// attack stops, or `None` when the question is answered here.
    pub(super) fn on_the_way_to_attack(
        &mut self,
        by: usize,
        seat: usize,
        asked: &str,
    ) -> Result<Option<Reached>, Refusal> {
        let own = seat == by;
        let done = || vec![Arg::Word("done".into())];
        let open = || {
            let what = format!("{asked} before attackers");
            Refusal::unsupported("drive:open-decision", what)
        };
        match asked {
            // The attack only led up to the actor's own payment (CR 118.12):
            // the case answers it next.
            "choose" if own && self.pay_ask_for(by)? && self.next_pays_or_cancels(self.at, by) => {
                Ok(Some(Reached::Payment))
            }
            // Or to the actor's own choice, a trigger on the way (CR 603.3b,
            // 608.2d), which the case answers next.
            "choose" | "trigger-order" if own && self.next_chooses(by) => {
                Ok(Some(Reached::Question))
            }
            // The other side's empty declaration (a block step with no blocks).
            "blockers" => self.apply(seat, Verb::Block, done()).map(|()| None),
            // The other player's own attack step, for which the case writes no
            // attack: nobody attacks (CR 508.1a, 508.8). One that must attack
            // (CR 508.1d) leaves the question open.
            "attackers" if !own => self
                .apply(seat, Verb::Attack, done())
                .map(|()| None)
                .map_err(|_| open()),
            _ => Err(open()),
        }
    }
}
