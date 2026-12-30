//! `gx-core::control::question::mixed`: a part of the play's own cost that is paid from two zones.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! Craft exiles `n` materials, each a permanent of the seat or a card in its graveyard (CR 702.167a). A
//! forage exiles three cards from the graveyard or sacrifices a Food (CR 701.61a). The judge takes a
//! part of a cost from one zone ([`How`]), so the question holds two parts, and is asked once for each
//! way to divide the cost between them: a yes to any is a yes, and only a no to all is a no.

use gx_prog::spell_legs;

use super::*;
use crate::payment::table::Split;

/// The two parts of such a cost among the play's own: that at `at` takes permanents, the next one
/// graveyard cards, and each holds the most it could owe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mixed {
    at: u8,
    /// One of the two pays it all: not some of each.
    either: bool,
}

impl Mixed {
    /// The same for the packed search, whose play has its parts in the same order.
    pub(super) const fn split(self) -> Split {
        Split {
            at: self.at,
            either: self.either,
            field: None,
        }
    }
}

/// What a cost of kind `k` that is paid from two zones does to a permanent; `None` for any other.
pub(in crate::control) fn field(k: u8) -> Option<How> {
    // Engine point (wrong): the judge does not hold such a cost, and what loses it is listed.
    if gx_state::mutant::on("judge-mixed-cost-unread") {
        return None;
    }
    match k {
        spell_legs::CRAFT_EXILE => Some(How::Exile),
        spell_legs::FORAGE => Some(How::Leave),
        _ => None,
    }
}

/// Whether a cost part of kind `k` takes objects that a mana ability could take or need too (CR 118.3,
/// 601.2g).
pub(in crate::control) fn takes(k: u8) -> bool {
    how(k).is_some() || field(k).is_some() || part::of(k).takes == part::Takes::Sum
}

impl Asked {
    /// Adds the cost part of kind `k` that `t` holds with all it may take, `yard` those of them in the
    /// graveyard ([`field`]).
    pub(in crate::control) fn add_mixed(&mut self, k: u8, t: Take, yard: u32) -> Result<(), Skip> {
        let how = field(k).filter(|_| self.mixed.is_none() && t.n != 0);
        let how = how.ok_or(Skip::Leg(k))?;
        let either = k == spell_legs::FORAGE;
        self.mixed = Some(Mixed {
            at: self.m as u8,
            either,
        });
        self.add_own(Take {
            from: t.from & !yard,
            n: if either { 1 } else { t.n },
            how,
        })?;
        self.add_own(Take {
            from: t.from & yard,
            n: t.n,
            how: How::Yard,
        })
    }

    /// The play's own cost with `n` permanents in its mixed part `m`.
    fn split(&self, m: Mixed, n: u8) -> [Take; OWN] {
        let (mut own, at) = (self.own, usize::from(m.at));
        if let Some([field, yard]) = own.get_mut(at..at + 2) {
            yard.n = if m.either && n != 0 {
                0
            } else {
                yard.n - n.min(yard.n)
            };
            field.n = n;
        }
        own
    }

    /// The play's own cost as `plan` pays it.
    pub(super) fn own_in(&self, plan: &Plan) -> [Take; OWN] {
        let Some(m) = self.mixed else {
            return self.own;
        };
        let took = plan.own.get(usize::from(m.at)).copied().unwrap_or(0);
        self.split(m, took.count_ones() as u8)
    }

    /// `c` with the play's own cost paid as `own` says, where it can be paid in more ways than one.
    pub(super) fn paid_by<'q>(&self, c: &Change<'q>, own: &'q [Take; OWN]) -> Change<'q> {
        Change {
            own: self.mixed.and_then(|_| own.get(..self.m)),
            ..*c
        }
    }

    /// The answer after `c`, `m` being the part that can be divided. All ways together may take the
    /// work of one question, each as much, so that no answer depends on which is asked first.
    #[cold]
    #[inline(never)]
    pub(super) fn any_split(&self, m: Mixed, c: &Change<'_>, plan: &mut Plan) -> Answer {
        let part = |i: u8| {
            self.own
                .get(usize::from(m.at + i))
                .copied()
                .unwrap_or_default()
        };
        let (field, yard) = (part(0), part(1));
        // More cards could come only where the question says so ([`Question::fed`]).
        let fits = |n: &u8| {
            let cards = if m.either && *n != 0 {
                0
            } else {
                yard.n - n.min(&yard.n)
            };
            u32::from(*n) <= field.from.count_ones()
                && (self.q.fed || u32::from(cards) <= yard.from.count_ones())
        };
        let ways = || (0..=field.n).filter(fits);
        let asked = self.share(ways().count() as u32);
        let none = if self.left == 0 {
            Answer::No
        } else {
            Answer::Unknown(Why::More)
        };
        let (mut said, mut nodes) = (none, 0u32);
        for n in ways() {
            let own = self.split(m, n);
            *plan = Plan::NONE;
            let a = asked.whole(&self.paid_by(c, &own), plan);
            nodes = nodes.saturating_add(plan.nodes);
            if a == Answer::Yes {
                plan.nodes = nodes;
                return a;
            }
            // That the work ran out says more than what else is not known.
            if a != Answer::No && said != Answer::Unknown(Why::Budget) {
                said = a;
            }
        }
        *plan = Plan::NONE;
        plan.nodes = nodes;
        said
    }
}
