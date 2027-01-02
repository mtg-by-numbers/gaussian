//! The abilities of `payment_window_search` that also cost something of their own beside mana
//! (CR 602.2b): their source tapped or given up, an object sacrificed, a creature tapped, life.

use std::fmt;

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs::{MOVE_SELF, MOVE_SELF_EXILE};

use super::engine::of;
use super::player::{Ask, At, Bill, Move};
use super::{CARDS, Cost, Mode, counters, ty};

/// A part of the cost besides its mana and {T}.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Sac(u16),
    Tap,
    Life,
    SelfSac,
    SelfExile,
    SelfReturn,
    /// Remove this many counters from the source.
    Counters(u8),
}

/// The cost besides the mana: {T} or not, and the parts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub tap: bool,
    pub parts: &'static [Part],
}

impl fmt::Debug for Own {
    /// The parts joined by `+`: a row of `known` has no comma of its own.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tap = self.tap.then(|| "{T}".to_owned());
        let parts = self.parts.iter().map(|p| format!("{p:?}"));
        f.write_str(&tap.into_iter().chain(parts).collect::<Vec<_>>().join("+"))
    }
}

pub static PARTS: [&[Part]; 11] = [
    &[],
    &[Part::SelfSac],
    &[Part::SelfExile],
    &[Part::SelfReturn],
    &[Part::Tap],
    &[Part::Sac(ty::CREATURE)],
    &[Part::Sac(ty::ARTIFACT)],
    &[Part::Life],
    &[Part::SelfSac, Part::Sac(ty::CREATURE)],
    &[Part::Sac(ty::CREATURE), Part::Sac(ty::CREATURE)],
    &[Part::SelfSac, Part::Tap],
];

/// The cards that can have the ability: after their mana abilities.
pub const SOURCES: [&str; 6] = ["S_ART", "S_CRE", "S_CRET", "S_LANT", "S_ARTL", "S_CREZ"];

/// Whether the card `name` can have the ability.
pub fn is_source(name: &str) -> bool {
    SOURCES.contains(&name) || counters::MARKED.contains(&name)
}

impl Own {
    pub fn legs(self) -> Vec<Leg> {
        let leg = |p: &Part| match *p {
            Part::Sac(t) => of(leg::SACRIFICE, 1, t),
            Part::Tap => of(leg::TAP_UNTAPPED, 1, ty::CREATURE),
            Part::Life => of(leg::LIFE, 2, 0),
            Part::SelfSac => of(leg::SACRIFICE_SELF, 1, 0),
            Part::SelfExile => of(MOVE_SELF_EXILE, 0, 0),
            Part::SelfReturn => of(MOVE_SELF, 0, 0),
            Part::Counters(n) => of(leg::REMOVE_COUNTERS_SELF, counters::word(n), 0),
        };
        self.parts.iter().map(leg).collect()
    }
    /// The parts that take an object the player chooses. They come before those of the source,
    /// the order that pays the most (CR 601.2h: any order).
    fn picks(self) -> impl Iterator<Item = Part> {
        let pick = |p: &Part| matches!(p, Part::Sac(_) | Part::Tap);
        self.parts.iter().copied().filter(pick)
    }
}

impl Bill<'_> {
    /// The place of the permanent whose ability is paid for.
    pub fn source(&self) -> u8 {
        let is = |&p: &u8| is_source(CARDS[self.cards[usize::from(p)]].name);
        self.all().find(is).unwrap()
    }
    /// The position and the question after the mana is paid.
    pub fn own_begun(&self, mut at: At, o: Own) -> Option<(At, Ask)> {
        let me = 1 << self.source();
        if o.tap {
            if (at.tapped | at.gone) & me != 0 {
                return None;
            }
            at.tapped |= me;
        }
        self.own_after(at, o, 0)
    }
    /// The position once the picks before `k` are paid: the next pick, or the source's own parts
    /// and the life. `None` where they cannot be.
    fn own_after(&self, mut at: At, o: Own, k: u8) -> Option<(At, Ask)> {
        if o.picks().nth(k.into()).is_some() {
            return Some((at, Ask::Own(k)));
        }
        let me = 1 << self.source();
        for p in o.parts {
            match p {
                Part::Life => at.life = at.life.checked_sub(2)?,
                Part::Counters(n) => {
                    if at.gone & me != 0 {
                        return None;
                    }
                    at.marks = at.marks.checked_sub(*n)?;
                }
                Part::SelfSac | Part::SelfExile | Part::SelfReturn => {
                    if at.gone & me != 0 {
                        return None;
                    }
                    at.gone |= me;
                }
                Part::Sac(_) | Part::Tap => {}
            }
        }
        Some((at, Ask::Paid))
    }
    /// How many objects are picked at pick `k` and still there: sacrifices are one action, paid
    /// after the last pick (CR 602.2b, 603.2c).
    pub fn waiting(&self, k: u8) -> u32 {
        let Mode::Own(o) = self.mode else { return 0 };
        let mut picks = o.picks().take(usize::from(k) + 1);
        if picks.all(|p| matches!(p, Part::Sac(_))) { k.into() } else { 0 }
    }
    /// The answers to pick `k`.
    pub fn own_moves(&self, at: At, k: u8) -> Vec<(Move, At, Ask)> {
        let Mode::Own(o) = self.mode else {
            unreachable!()
        };
        let part = o.picks().nth(k.into()).unwrap();
        let cost = match part {
            Part::Sac(t) => Cost::Sacrifice(t),
            _ => Cost::Tap(1),
        };
        let mut out = vec![];
        for q in self.payers(at, cost) {
            let mut s = at;
            match part {
                Part::Sac(_) => (s.gone, s.yard) = (s.gone | 1 << q, s.yard + 1),
                _ => s.tapped |= 1 << q,
            }
            if let Some((s, a)) = self.own_after(s, o, k + 1) {
                out.push((Move::Permanent(q), s, a));
            }
        }
        out
    }
}
