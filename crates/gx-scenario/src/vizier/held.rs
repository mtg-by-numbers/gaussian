//! `gx-scenario::vizier::held`: what a case names with an activation and the
//! engine asks later ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! The case writes modes, targets and the objects its cost takes in one line.
//! The engine asks them in the rules' order (CR 602.2b, 601.2b-h): modes and
//! targets, then the mana, then the objects that pay the rest; a mana ability
//! asks its colours last, as it resolves (CR 605.3b). What is not asked yet
//! stays held until the payment is made.

use super::Driver;
use super::drive::PASSES;
use crate::dsl::{Arg, Verb, Zone};
use crate::run::engine::{Options, PaymentPending, PendingChoice};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::COLOURS;

/// The answers of one activation that are still to be asked.
#[derive(Default)]
pub(super) struct Held {
    by: usize,
    /// One-based, in the case's order (CR 700.2).
    modes: Vec<u32>,
    /// `choose` arguments, one entry a target or a word left empty.
    targets: Vec<Vec<Arg>>,
    /// Each target's share of a divided amount (CR 601.2d).
    shares: Vec<u32>,
    /// The objects the cost takes, by handle.
    costs: Vec<String>,
    /// Where each of them was.
    from: Vec<Option<Zone>>,
    /// Whether the case named any object for the cost.
    named: bool,
    /// The handle of what is activated.
    source: String,
}

impl Held {
    pub(super) fn new(
        by: usize,
        (modes, targets, shares): (&[u32], Vec<Vec<Arg>>, &[u32]),
        (costs, source): (Vec<String>, &Arg),
    ) -> Self {
        Self {
            by,
            modes: modes.to_vec(),
            targets,
            shares: shares.to_vec(),
            named: !costs.is_empty(),
            costs,
            source: match source {
                Arg::Handle(h) => h.clone(),
                _ => String::new(),
            },
            from: Vec::new(),
        }
    }

    /// The objects `costs` that a cast of `by`'s names and that are asked for once its mana is paid.
    pub(super) fn cast_costs(by: usize, costs: Vec<String>) -> Self {
        let named = !costs.is_empty();
        Self {
            by,
            costs,
            named,
            ..Self::default()
        }
    }

    /// With the zones the objects of the cost are in before anything is paid.
    pub(super) fn taken_from(mut self, from: Vec<Option<Zone>>) -> Self {
        self.from = from;
        self
    }

    pub(super) fn named(&self) -> bool {
        self.named
    }
}

/// Marks a held mode as a colour the case names for the mana, not a combination number.
const COLOUR_TAG: u32 = 0x100;

/// The colours a case named for a mana ability that has not made its mana yet.
#[derive(Clone, Copy)]
pub(super) struct Owed {
    by: usize,
    /// The event log's row the ability was activated at.
    since: u64,
    /// By colour, how often the case named it.
    said: [u32; 6],
    several: bool,
}

/// The colour asks of one mana ability: how many, and whether a colour given
/// once is offered again.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct ColourAsks {
    pub(super) n: usize,
    distinct: bool,
}

/// Combination `k` (from 1) of `n` of `colours`, counted in their order, with
/// repeats unless `distinct`; `None` when there are fewer.
fn combination(colours: &[u32], asks: ColourAsks, k: u32) -> Option<Vec<u32>> {
    let mut left = k.checked_sub(1)?;
    let mut picks: Vec<usize> = Vec::with_capacity(asks.n);
    fn walk(m: usize, from: usize, a: ColourAsks, left: &mut u32, picks: &mut Vec<usize>) -> bool {
        if picks.len() == a.n {
            if *left == 0 {
                return true;
            }
            *left -= 1;
            return false;
        }
        for i in from..m {
            picks.push(i);
            if walk(m, i + usize::from(a.distinct), a, left, picks) {
                return true;
            }
            picks.pop();
        }
        false
    }
    walk(colours.len(), 0, asks, &mut left, &mut picks)
        .then(|| picks.iter().map(|&i| colours[i]).collect())
}

fn colour_ask(p: &PendingChoice) -> bool {
    p.options == Some(Options::OneOf)
}

/// Whether the `choose` arguments `t` pick something: a word left empty picks nothing.
fn names_an_object(t: &[Arg]) -> bool {
    t.iter()
        .any(|a| !matches!(a, Arg::Word(w) if w == "done" || w == "no" || w.ends_with("list")))
}

impl Driver<'_> {
    /// Answers what the engine asks of the held activation now, in its order;
    /// stops at a payment and at a question the case names nothing for.
    pub(super) fn feed_held(&mut self) -> Result<(), Refusal> {
        for _ in 0..PASSES {
            let Some(held) = &self.held else {
                return Ok(());
            };
            let by = held.by;
            let others = held.costs.iter().filter(|h| **h != held.source).count();
            if self.pay_state()? != PaymentPending::None
                || !matches!(self.read()?.decision, Some((s, "choose")) if usize::from(s) == by)
            {
                return Ok(());
            }
            let Some(p) = self.pending_choice()? else {
                // "And any number of others": how many the case names (CR 107.1c, 602.2b).
                let many = vec![Arg::Int(others as i64)];
                let tried = (self.probe()).map(|mut p| p.apply(by, Verb::Choose, many.clone()));
                if others == 0 || !matches!(tried, Some(Ok(()))) {
                    return Ok(());
                }
                self.apply(by, Verb::Choose, many)?;
                continue;
            };
            let Some(answer) = self.held_answer(&p)? else {
                return Ok(());
            };
            for a in answer {
                self.apply(by, Verb::Choose, a)?;
            }
        }
        Ok(())
    }

    /// The held answers to `p`; `None` when the case holds none for it.
    fn held_answer(&mut self, p: &PendingChoice) -> Result<Option<Vec<Vec<Arg>>>, Refusal> {
        let cost = self.cost_stage_pending()?;
        let count = self.counting.is_some() && colour_ask(p);
        let next_number = self.next_number();
        let Some(held) = self.held.as_mut() else {
            return Ok(None);
        };
        if p.topic == "announce" {
            // The case's next number is the X; a mode or a share is still the activation's.
            if next_number.is_some() && self.eng.asks_x() {
                return Ok(None);
            }
            let n = if !held.modes.is_empty() {
                i64::from(held.modes.remove(0)) - 1
            } else if !held.shares.is_empty() {
                i64::from(held.shares.remove(0))
            } else {
                return Ok(None);
            };
            return Ok(Some(vec![vec![Arg::Int(n)]]));
        }
        if p.topic == "target" {
            if held.targets.is_empty() {
                return Ok(None);
            }
            return Ok(Some(vec![held.targets.remove(0)]));
        }
        if cost {
            let costs = held.costs.clone();
            let slots: Vec<_> = costs.iter().map(|h| self.eng.handle_slot(h)).collect();
            let at = slots
                .iter()
                .position(|s| s.is_some_and(|s| super::ordinals::offers(p, s)));
            return Ok(match (at, self.held.as_mut()) {
                (Some(i), Some(held)) => {
                    if i < held.from.len() {
                        held.from.remove(i);
                    }
                    Some(vec![vec![Arg::Handle(held.costs.remove(i))]])
                }
                _ => None,
            });
        }
        if !colour_ask(p) || held.modes.is_empty() {
            return Ok(None);
        }
        if count {
            return Ok(self.count_ask(p));
        }
        let modes = held.modes.clone();
        self.colours(p, &modes).map(Some)
    }

    /// The number a `choose` action right after this one answers, when it is one.
    fn next_number(&self) -> Option<u32> {
        match self.case.actions.get(self.at + 1) {
            Some(gx_oracle::vizier::case::Act::ChooseNumber { n, .. }) => u32::try_from(*n).ok(),
            _ => None,
        }
    }

    /// The colours a mana ability's modes name (CR 605.3b): with one mode for
    /// several mana, the mode numbers their combinations; with more modes,
    /// each is the colour of one mana and the last that of the rest. A colour
    /// the activation `producing` names is answered from the engine's own
    /// words of the ask, repeated for every unit while it is the only one.
    fn colours(&mut self, p: &PendingChoice, modes: &[u32]) -> Result<Vec<Vec<Arg>>, Refusal> {
        let one = |c: u32| vec![Arg::Int(i64::from(c))];
        if modes[0] & COLOUR_TAG != 0 {
            let of = |m: u32| -> Result<u32, Refusal> {
                let c = (m & !COLOUR_TAG).saturating_sub(1) as usize;
                let name = COLOURS.get(c).copied().unwrap_or("white");
                p.words
                    .iter()
                    .position(|w| *w == name)
                    .map(|i| i as u32)
                    .ok_or_else(|| Refusal::illegal("the ability makes another mana"))
            };
            let ask = if modes.len() == 1 {
                self.colour_asks().n.max(1)
            } else {
                1
            };
            let pick = of(modes[0])?;
            if let Some(held) = self.held.as_mut() {
                if modes.len() == 1 && ask > 1 {
                    held.modes.resize(ask, modes[0]);
                }
                held.modes.remove(0);
            }
            return Ok(vec![one(pick)]);
        }
        if let &[k] = modes {
            let asks = self.colour_asks();
            if asks.n > 1 {
                if let Some(held) = self.held.as_mut() {
                    held.modes.clear();
                }
                return combination(&p.choices, asks, k)
                    .map(|cs| cs.into_iter().map(one).collect())
                    .ok_or_else(|| Refusal::illegal(format!("no mana combination {k}")));
            }
        }
        if let Some(held) = self.held.as_mut() {
            held.modes.remove(0);
        }
        Ok(vec![one(modes[0].saturating_sub(1))])
    }

    /// What is held for the mana an activation says it makes, the colour of each (CR 106.1b): the
    /// colours as the modes that answer its colour asks, and the X they count where the case gives
    /// none and the ability has one (CR 107.3a).
    pub(super) fn each_mana(
        &mut self,
        (first, more): (&Option<String>, &[String]),
        modes: &[u32],
        (src, index): (&Arg, u8),
        x: Option<u32>,
    ) -> (Vec<u32>, Option<u32>) {
        if first.is_none() && more.is_empty() {
            return (modes.to_vec(), x);
        }
        let of = |c: &String| COLOURS.iter().position(|k| k == c).map(|i| i as u32 + 1);
        let mut each: Vec<u32> = first
            .iter()
            .chain(more)
            .filter_map(of)
            .map(|c| c | COLOUR_TAG)
            .collect();
        each.sort_unstable();
        if each.is_empty() {
            return (Vec::new(), x);
        }
        let counts = matches!(src, Arg::Handle(h) if self.eng.announces_x(h, index));
        let next = self.next_number();
        if each.len() == 1
            && let Some(n) = x.or(next).filter(|n| *n > 1)
        {
            each = vec![each[0]; n as usize];
        }
        let x = x.or_else(|| (counts && next.is_none()).then_some(each.len() as u32));
        (each, x)
    }

    /// The mana the ability makes is what the case says: every unit of the one
    /// colour named, or exactly the colours and count of several (CR 106.1b).
    pub(super) fn made_each(
        &mut self,
        (first, more): (&Option<String>, &[String]),
        by: usize,
        before: Option<(&[u32; 6], u64)>,
        unsaid: bool,
    ) -> Result<(), Refusal> {
        let Some((before, since)) = before else {
            return Ok(());
        };
        if first.is_none() && more.is_empty() {
            // The number was named and the colour it counts was for the case to choose.
            if unsaid {
                let now = self.pool_of(by)?;
                if (0..5).any(|i| now[i] > before[i]) {
                    return Err(Refusal::illegal(
                        "the ability makes a colour the case did not name",
                    ));
                }
            }
            return Ok(());
        }
        let mut said = [0u32; 6];
        for (i, k) in COLOURS.iter().enumerate() {
            said[i] = first.iter().chain(more).filter(|c| *c == k).count() as u32;
        }
        self.owed = Some(Owed {
            by,
            since,
            said,
            several: !more.is_empty(),
        });
        self.settle_owed()
    }

    /// Checks the colours named for a mana ability once its cost is paid and it
    /// has asked its last question.
    pub(super) fn settle_owed(&mut self) -> Result<(), Refusal> {
        let Some(owed) = self.owed else {
            return Ok(());
        };
        if self.cost_stage_pending()? || self.pending_choice()?.is_some() {
            return Ok(());
        }
        let mut made = [0u32; 6];
        for (key, n) in self.eng.last_made(owed.by, owed.since) {
            if let Some(m) = made.get_mut(usize::from(gx_state::event::mana::ty(key))) {
                *m += n;
            }
        }
        if made == [0; 6] {
            return Ok(());
        }
        self.owed = None;
        let same = if owed.several {
            made == owed.said
        } else {
            (0..6).all(|i| made[i] == 0 || owed.said[i] > 0)
        };
        if same {
            Ok(())
        } else {
            Err(Refusal::illegal("the ability makes other mana"))
        }
    }

    /// How many colours the ability under way asks: a fresh game driven to
    /// this action, with the first colour taken each time.
    #[cold]
    #[inline(never)]
    fn colour_asks(&mut self) -> ColourAsks {
        let Ok(mut probe) = self.fresh() else {
            return ColourAsks::default();
        };
        for (i, a) in self.case.actions[..=self.at].iter().enumerate() {
            if i == self.at {
                probe.counting = Some((ColourAsks::default(), Vec::new()));
            }
            if probe.act(i, a).is_err() {
                break;
            }
        }
        probe.counting.map_or_else(ColourAsks::default, |c| c.0)
    }

    fn count_ask(&mut self, p: &PendingChoice) -> Option<Vec<Vec<Arg>>> {
        let (asks, last) = self.counting.as_mut()?;
        let first = *p.choices.first()?;
        asks.distinct |= !last.is_empty() && p.choices.len() < last.len();
        asks.n += 1;
        last.clone_from(&p.choices);
        Some(vec![vec![Arg::Int(i64::from(first))]])
    }

    /// The slots of the objects still held for the cost: not to be tapped or
    /// sacrificed for its mana.
    pub(super) fn held_slots(&mut self) -> Vec<u16> {
        let Some(held) = &self.held else {
            return Vec::new();
        };
        held.costs
            .iter()
            .filter_map(|h| self.eng.handle_slot(h))
            .filter_map(|s| u16::try_from(s).ok())
            .collect()
    }

    /// The zones of the objects `handles`.
    pub(super) fn zones_named(&mut self, handles: &[String]) -> Result<Vec<Option<Zone>>, Refusal> {
        let read = self.read()?;
        let of = |h: &String| super::choice::zone_of(&read, h).map(|z| z.0);
        Ok(handles.iter().map(of).collect())
    }

    /// Once the activation is paid: what it held and nobody asked is illegal
    /// (CR 601.2h, 602.2b).
    pub(super) fn close_held(&mut self) -> Result<(), Refusal> {
        self.feed_held()?;
        if self
            .pending_choice()?
            .is_some_and(|p| p.topic == "announce")
        {
            return Ok(());
        }
        let Some(held) = self.held.take() else {
            return Ok(());
        };
        // "Sacrifice this" is paid with no question (CR 601.2h), and so is what leaves nothing to choose: the object
        // is no longer where it was.
        let now = self.zones_named(&held.costs)?;
        let there = |i: usize| held.from.get(i).is_none_or(|z| *z == now[i]);
        let left = (held.costs.iter().enumerate()).any(|(i, h)| *h != held.source && there(i));
        if self.counting.is_none() && left {
            return Err(Refusal::illegal("the cost takes no such object"));
        }
        // Nor does anything ask for one target more than the ability has (CR 601.2c, 115.1).
        let more = held.targets.iter().any(|t| names_an_object(t));
        if self.counting.is_none() && more {
            return Err(Refusal::illegal("too many targets"));
        }
        if held.named && self.singleton_self_cost(held.by, &held.source)? {
            let own = Arg::Handle(held.source.clone());
            self.apply(held.by, Verb::Choose, vec![own])?;
        }
        self.close_cost_stage(held.by, !held.named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_counted_in_the_order_of_the_colours() {
        let of = |n, distinct, k| combination(&[0, 1, 2, 3, 4], ColourAsks { n, distinct }, k);
        assert_eq!(of(2, false, 1), Some(vec![0, 0]));
        assert_eq!(of(2, false, 2), Some(vec![0, 1]));
        assert_eq!(of(2, false, 13), Some(vec![3, 3]));
        assert_eq!(of(2, false, 15), Some(vec![4, 4]));
        assert_eq!(of(2, false, 16), None);
        assert_eq!(of(5, false, 126), Some(vec![4; 5]));
        assert_eq!(of(5, false, 127), None);
        assert_eq!(of(2, true, 1), Some(vec![0, 1]));
        assert_eq!(of(2, true, 10), Some(vec![3, 4]));
        assert_eq!(of(2, true, 11), None);
        assert_eq!(of(2, false, 0), None);
    }
}
