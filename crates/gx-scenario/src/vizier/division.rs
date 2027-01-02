//! `gx-scenario::vizier::division`: the corpus's `choose ... = division [...]`
//! answer at a divided trigger or spell (CR 601.2d, 603.3d), translated to the
//! engine's target and share picks.

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::engine::{Options, PendingChoice};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

impl Driver<'_> {
    /// `choose for $x choice N = division [T:n, ...]` at a divided trigger's
    /// (or spell's) open target stage: the targets in the order written, then
    /// each share the engine asks for (CR 601.2d, 603.3d).
    pub(super) fn choose_division(
        &mut self,
        by: usize,
        shares: &[(Target, u32)],
    ) -> Result<(), Refusal> {
        let open = |d: &mut Self| {
            d.pending_choice()
                .map(|p| p.filter(|p| p.topic == "target"))
        };
        if open(self)?.is_none() {
            if self.distributes(by, shares)? {
                return Ok(());
            }
            return Err(Refusal::illegal("no divided targets are open"));
        }
        for (t, _) in shares {
            let t = self.target(t)?;
            self.apply(by, Verb::Choose, vec![Arg::Word("target".into()), t])?;
        }
        if open(self)?.is_some_and(|p| p.done) {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        for &(_, n) in shares {
            let asking = self
                .pending_choice()?
                .is_some_and(|p| p.topic == "announce" && !p.mode);
            if !asking {
                break;
            }
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])?;
        }
        Ok(())
    }

    /// A distribution of counters among what a resolving spell or ability lists (CR 608.2d): the objects,
    /// then each share but the last, which is what is left. `false` where no such list is open. A share
    /// that comes out as another number was no whole distribution.
    fn distributes(&mut self, by: usize, shares: &[(Target, u32)]) -> Result<bool, Refusal> {
        let list = |d: &mut Self| {
            let p = d.pending_choice()?;
            let set = Some(gx_core::control::choose::kind::SET);
            Ok::<_, Refusal>(p.filter(|p| p.topic == "permanent" || p.ckind == set))
        };
        if self.yes_no_pending()? {
            if !self.yes_opens_distribution(by) {
                return Ok(false);
            }
            let word = if shares.is_empty() { "no" } else { "yes" };
            self.apply(by, Verb::Choose, vec![Arg::Word(word.into())])?;
            if shares.is_empty() {
                return Ok(true);
            }
        }
        if list(self)?.is_none() {
            return Ok(false);
        }
        // The engine asks each share in the objects' order, not the order picked.
        let mut shares = shares.to_vec();
        shares.sort_by_key(|(t, _)| self.object_slots(std::slice::from_ref(t)));
        let shares = shares.as_slice();
        let before = self.counters_on(shares)?;
        for (t, _) in shares {
            let t = self.target(t)?;
            self.apply(by, Verb::Choose, vec![t])?;
        }
        if list(self)?.is_some_and(|p| p.done) {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        for &(_, n) in shares.iter().rev().skip(1).rev() {
            let amount = |p: PendingChoice| p.options == Some(Options::Amount);
            if !self.pending_choice()?.is_some_and(amount) {
                break;
            }
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(n))])?;
        }
        let after = self.counters_on(shares)?;
        let got = shares.iter().zip(before.iter().zip(&after));
        if got.into_iter().any(|((_, n), (b, a))| b + n != *a) {
            return Err(Refusal::illegal("the shares are not the whole number"));
        }
        Ok(true)
    }

    /// Whether `yes` to the open question leads to a list to distribute counters
    /// among: a fresh game says it, picks the first and finds counters put there.
    /// A search's list moves a card and puts none.
    #[cold]
    #[inline(never)]
    fn yes_opens_distribution(&mut self, by: usize) -> bool {
        let Some(mut probe) = self.replayed() else {
            return false;
        };
        let yes = vec![Arg::Word("yes".into())];
        if probe.apply(by, Verb::Choose, yes).is_err() {
            return false;
        }
        let set = Some(gx_core::control::choose::kind::SET);
        let listed = probe.pending_choice().ok().flatten();
        let Some(&first) = listed
            .filter(|p| p.ckind == set)
            .and_then(|p| p.choices.first().copied())
            .as_ref()
        else {
            return false;
        };
        let counters = |d: &mut Self| {
            let read = d.read().ok()?;
            let objects = read.zones.iter().flat_map(|z| &z.2);
            Some(objects.flat_map(|o| &o.counters).map(|c| c.1).sum::<u32>())
        };
        let before = counters(&mut probe);
        let pick = vec![Arg::Int(i64::from(first))];
        if probe.apply(by, Verb::Choose, pick).is_err() {
            return false;
        }
        let done = probe.pending_choice().ok().flatten();
        if done.is_some_and(|p| p.done && p.ckind == set)
            && probe
                .apply(by, Verb::Choose, vec![Arg::Word("done".into())])
                .is_err()
        {
            return false;
        }
        counters(&mut probe) > before
    }

    /// How many counters each object of `shares` has.
    fn counters_on(&mut self, shares: &[(Target, u32)]) -> Result<Vec<u32>, Refusal> {
        let read = self.read()?;
        let mut out = Vec::new();
        for (t, _) in shares {
            let Arg::Handle(h) = self.target(t)? else {
                return Err(Refusal::illegal(
                    "counters are not distributed among players",
                ));
            };
            let objects = read.zones.iter().flat_map(|z| &z.2);
            let on = objects.filter(|o| o.handles.contains(&h));
            out.push(on.flat_map(|o| &o.counters).map(|c| c.1).sum());
        }
        Ok(out)
    }
}
