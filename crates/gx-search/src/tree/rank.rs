//! `gx-search::tree::rank`: the order of the other candidates at a target
//! decision (`Config::cand_order`, design: docs/search-bot.md).
//!
//! The key order ([`super::key`]) keeps the five smallest keys after the base
//! answer: at a target decision those are whichever permanents have low card
//! numbers, the seat's own included. [`Rank`](CandOrder::Rank) and
//! [`Side`](CandOrder::Side) order a `Choose` decision with `Topic::Target`
//! by what the answering seat can read instead, and nothing else:
//!
//! 1. the lead's side first (a seat is its own side against the others; an
//!    object's side is its current controller, own or opposing, relative to
//!    the answering seat);
//! 2. when the lead is opposing and an opposing seat is listed, the live one
//!    with the lowest life right after the lead (ties: the lowest seat
//!    relative to the answerer);
//! 3. objects by `max(power, 0) + max(toughness, 0) + mana value`, highest
//!    first, then the other seats, then everything unreadable (an object the
//!    answerer does not see, or a pull that failed);
//! 4. every tie by edge key, as before.
//!
//! `Side` also leaves out the other side when the lead's side has at least two
//! candidates. Neither order removes the lead. An object the answerer does not
//! see is never read.

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Buffer, View};
use gx_view::seat_view;

use crate::determinise::{Dv, St};
use crate::sim::leaf::live;
use crate::sim::{CandOrder, SEATS};

use super::key::key;
use super::pay::Ask;

/// What a target is, as far as the answering seat can read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// An object it sees: its controller (a seat) and its size.
    Object { controller: u8, size: u32 },
    /// A seat that is listed.
    Seat(u8),
    /// An object it does not see, or one the pull did not give.
    Blind,
}

/// Where the facts of an object come from.
pub enum Facts<'a> {
    /// The world's `chars` view (pulled current).
    Chars(View<'a>),
    /// A caller's own reader: `(controller, size)` of a slot.
    Given(&'a dyn Fn(u16) -> Option<(u8, u32)>),
    /// The net's policy logit of each listed code, by index ([`CandOrder::Net`]).
    Logits(&'a [i32]),
}

/// A candidate order bound to one decision's facts.
pub struct Ranker<'a> {
    mode: CandOrder,
    facts: Facts<'a>,
}

/// Pulls `chars` when `order` and `dec` call for a ranking: `false` leaves the
/// key order (not a target decision, `Key`, or a failed pull).
pub fn pull(
    order: CandOrder,
    dec: &Decision,
    g: &St,
    d: &mut Dv,
    program: &dyn Program,
    x: &mut Scratch,
) -> bool {
    targets(order, dec) && chars::pull(g, d, &program, x).is_ok()
}

/// Whether `order` ranks the candidates of `dec`.
fn targets(order: CandOrder, dec: &Decision) -> bool {
    matches!(order, CandOrder::Rank | CandOrder::Side)
        && dec.kind == DecisionKind::Choose
        && dec.topic == Topic::Target
}

impl<'a> Ranker<'a> {
    /// The ranker over `d`'s pulled `chars`; `None` for the key order.
    pub fn new(order: CandOrder, dec: &Decision, d: &'a Dv) -> Option<Self> {
        targets(order, dec).then(|| Self {
            mode: order,
            facts: Facts::Chars(d.view()),
        })
    }

    /// A ranker over the caller's own facts.
    pub fn given(order: CandOrder, read: &'a dyn Fn(u16) -> Option<(u8, u32)>) -> Self {
        Self {
            mode: order,
            facts: Facts::Given(read),
        }
    }

    /// A ranker over the net's policy logits of the listed codes.
    pub fn scored(logits: &'a [i32]) -> Self {
        Self {
            mode: CandOrder::Net,
            facts: Facts::Logits(logits),
        }
    }

    /// What `code` names, as `answerer` reads it in `g`.
    pub fn look(&self, g: &St, answerer: u8, code: u32) -> Look {
        let Action::Choose { n } = decode(code) else {
            return Look::Blind;
        };
        let slot = match target(n) {
            Ref::Seat(t) => return Look::Seat(t),
            Ref::Object(s) => s,
        };
        if !seat_view::sees_at(&g.slots, usize::from(slot), answerer, SEATS) {
            return Look::Blind;
        }
        let read = match &self.facts {
            Facts::Chars(v) => chars::get(v, usize::from(slot)).map(|e| {
                let size = |x: Option<i16>| u32::try_from(x.unwrap_or(0).max(0)).unwrap_or(0);
                let sz = size(chars::power(v, usize::from(slot)))
                    + size(chars::toughness(v, usize::from(slot)))
                    + u32::from(e.mana_value);
                (e.controller(), sz)
            }),
            Facts::Given(f) => f(slot),
            Facts::Logits(_) => None,
        };
        match read {
            Some((controller, size)) if usize::from(controller) < SEATS => {
                Look::Object { controller, size }
            }
            _ => Look::Blind,
        }
    }

    /// The order of one point: its lead's side and the weakest listed
    /// opposing seat.
    pub fn plan(&self, g: &St, ask: &Ask<'_>, lead: u32) -> Plan {
        let (dec, codes, searching) = (ask.dec, ask.codes, ask.searching);
        if self.mode == CandOrder::Net {
            return Plan::default();
        }
        let me = dec.answerer;
        let own = |l: Look| match l {
            Look::Object { controller, .. } => Some(controller == me),
            Look::Seat(t) => Some(t == me),
            Look::Blind => None,
        };
        let lead_own = own(self.look(g, me, lead));
        let mut weakest: Option<(i64, u8, u8)> = None;
        if lead_own == Some(false) {
            let alive = live(g);
            for &c in codes {
                let Look::Seat(t) = self.look(g, me, c) else {
                    continue;
                };
                let (Some(s), true) = (g.seats.get(usize::from(t)), alive >> t & 1 == 1) else {
                    continue;
                };
                let w = (i64::from(s.life), super::key::rel(t, me), t);
                if t != me && weakest.is_none_or(|b| (w.0, w.1) < (b.0, b.1)) {
                    weakest = Some(w);
                }
            }
        }
        let lead_key = key(g, dec, searching, lead, ask.edge_state).0;
        // A second candidate on the lead's side, whichever its key.
        let two = lead_own.is_some_and(|lo| {
            codes.iter().any(|&c| {
                own(self.look(g, me, c)) == Some(lo)
                    && key(g, dec, searching, c, ask.edge_state).0 != lead_key
            })
        });
        Plan {
            lead_own,
            weakest: weakest.map(|w| w.2),
            drop_other: self.mode == CandOrder::Side && two,
        }
    }

    /// The code at list index `at`'s place after the lead: smaller is first,
    /// `None` is left out.
    pub fn rank(&self, g: &St, dec: &Decision, plan: &Plan, at: usize, code: u32) -> Option<u64> {
        if let Facts::Logits(l) = &self.facts {
            // Highest logit first; a code the net gave no row sorts last.
            let up = |x: i32| u64::from((i64::from(x) - i64::from(i32::MIN)) as u32);
            return Some(l.get(at).map_or(u64::MAX, |&x| u64::from(u32::MAX) - up(x)));
        }
        let me = dec.answerer;
        let look = self.look(g, me, code);
        let (own, inner, size) = match look {
            Look::Blind => return Some(2 << 40 | 3 << 32),
            Look::Seat(t) if plan.weakest == Some(t) => (t == me, 0, 0),
            Look::Seat(t) => (t == me, 2, 0),
            Look::Object { controller, size } => (controller == me, 1, size),
        };
        let tier = match plan.lead_own {
            Some(lo) if lo != own => {
                if plan.drop_other {
                    return None;
                }
                1
            }
            _ => 0,
        };
        Some(tier << 40 | inner << 32 | u64::from(u32::MAX - size))
    }
}

/// One point's order, computed once by [`Ranker::plan`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Plan {
    /// Whether the lead is on the answerer's side; `None` when unreadable.
    pub lead_own: Option<bool>,
    /// The live opposing seat with the lowest life that is listed.
    pub weakest: Option<u8>,
    /// Whether the other side is left out.
    pub drop_other: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slots 0 and 1 are seat 0's, 2 and 3 seat 1's (sizes 1, 5, 2, 7).
    fn facts(s: u16) -> Option<(u8, u32)> {
        [(0, 1), (0, 5), (1, 2), (1, 7)]
            .get(usize::from(s))
            .copied()
    }

    fn code(slot: u32) -> u32 {
        gx_core::legal::code(gx_core::legal::class::CHOOSE, 16 + slot)
    }

    #[test]
    fn the_lead_side_then_the_larger_object() {
        let mut g = Box::new(St::EMPTY);
        for i in 0..4 {
            let s = &mut g.slots[i];
            s.zone = gx_state::zone::battlefield(SEATS);
            s.known = 0xFF;
        }
        let dec = Decision {
            seat: 0,
            answerer: 0,
            kind: DecisionKind::Choose,
            topic: Topic::Target,
            frame: 0,
            count: 2,
            tag: 0,
        };
        let read = |s| facts(s);
        let r = Ranker::given(CandOrder::Rank, &read);
        let codes = [code(0), code(1), code(2), code(3)];
        let p = Plan {
            lead_own: Some(true),
            weakest: None,
            drop_other: false,
        };
        let at = |c| r.rank(&g, &dec, &p, 0, c).unwrap();
        assert!(at(codes[1]) < at(codes[2]), "own side before the other");
        assert!(at(codes[3]) < at(codes[2]), "larger first on a side");
        let side = Plan {
            drop_other: true,
            ..p
        };
        assert_eq!(r.rank(&g, &dec, &side, 0, codes[2]), None);
        assert!(r.rank(&g, &dec, &side, 0, codes[1]).is_some());
    }
}
