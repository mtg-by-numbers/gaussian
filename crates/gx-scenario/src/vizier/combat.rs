//! Declaring attackers and blockers (docs/compliance.md#driving).

use super::Driver;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

impl Driver<'_> {
    /// The engine slot an alias names, `usize::MAX` when unbound (so the
    /// declaration itself reports the unknown alias, in written order).
    fn slot_of(&mut self, alias: &str) -> usize {
        match self.handle(alias) {
            Ok(Arg::Handle(h)) => self.eng.handle_slot(&h).unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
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
        if self.pass_until(by, "attackers")? {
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

    /// The band choice that follows the declaration (CR 508.1e): each band's
    /// members one at a time (starting with a creature with banding, CR 702.22c,
    /// whatever order the case wrote them in), `done` closing it, then `done`
    /// once more when the engine still offers a band after the last one written.
    fn announce_bands(&mut self, by: usize, bands: &[Vec<String>]) -> Result<(), Refusal> {
        let done = || Arg::Word("done".into());
        for band in bands {
            let lead = band
                .iter()
                .position(|x| {
                    matches!(self.handle(x), Ok(Arg::Handle(h)) if self.eng.band_leader_offered(&h))
                })
                .unwrap_or(0);
            for (i, x) in band.iter().enumerate() {
                let x = if i == 0 {
                    &band[lead]
                } else if i <= lead {
                    &band[i - 1]
                } else {
                    x
                };
                let h = self.handle(x)?;
                self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), h])?;
            }
            self.apply(by, Verb::Attack, vec![Arg::Word("band".into()), done()])?;
        }
        if !bands.is_empty() && self.read()?.decision == Some((by as u8, "choose")) {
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
        if self.pass_until(by, "blockers")? {
            let mut order: Vec<&(String, String)> = pairs.iter().collect();
            order.sort_by_key(|(b, _)| self.slot_of(b));
            for (b, at) in order {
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
