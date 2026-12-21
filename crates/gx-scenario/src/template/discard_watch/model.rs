//! `template::discard_watch::model`: the rule the discard templates expect from, and the
//! one mistake of each of their wrong engines (CR 701.9a, 702.29c, 702.29d, 113.6b, 603.2).

use super::Play;

/// Whose discards an ability hears, relative to its controller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    You,
    Opponent,
    Any,
}

impl Who {
    /// Whether a discard by seat `d` is one a controller at seat `c` hears.
    pub fn hears(self, c: usize, d: usize) -> bool {
        match self {
            Who::You => c == d,
            Who::Opponent => c != d,
            Who::Any => true,
        }
    }
}

/// What the trigger does, as a fact the scenario can read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Out {
    /// Its controller's life total changes by this much.
    Life(i64),
    /// The player who discarded loses this much life.
    That(i64),
    /// Each opponent of its controller loses this much life.
    Each(i64),
    /// The watcher's own power rises by this much (until end of turn, or by counters).
    Power(i64),
    /// Its controller creates this many creature tokens.
    Tokens(i64),
    /// One target creature (`foes`: one an opponent of its controller controls) gets this
    /// much power and toughness, until end of turn or by counters.
    Aimed {
        power: i64,
        toughness: i64,
        foes: bool,
    },
}

/// A discard trigger: who it hears, whether only a cycled card, whether only its own card,
/// what it does, and whether its controller may decline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Heard {
    pub who: Who,
    pub cycled: bool,
    pub own: bool,
    pub out: Out,
    pub may: bool,
}

/// How the card reaches the graveyard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// Discarded to pay its own cycling cost.
    Cycled,
    /// Discarded by a spell's effect.
    Spell,
    /// Discarded to pay the cost of a permanent's ability.
    Cost,
    /// Put there from a library: no discard.
    Milled,
    /// Discarded while a replacement effect exiles it instead (a card that hears itself
    /// only): cycled when it has cycling, else to pay the cost of a permanent's ability.
    Exiled,
}

impl Way {
    pub const ALL: [Way; 5] = [Way::Cycled, Way::Spell, Way::Cost, Way::Milled, Way::Exiled];

    pub(super) fn word(self) -> &'static str {
        match self {
            Way::Cycled => "cycled",
            Way::Spell => "spell",
            Way::Cost => "cost",
            Way::Milled => "milled",
            Way::Exiled => "exiled",
        }
    }

    /// Whether the card, with cycling or without, is discarded to pay a cycling cost.
    pub fn cycles(self, cycling: bool) -> bool {
        self == Way::Cycled || (self == Way::Exiled && cycling)
    }

    /// Whether the card is discarded to pay the cost of the outlet's ability.
    pub(super) fn outlet(self, cycling: bool) -> bool {
        self == Way::Cost || (self == Way::Exiled && !cycling)
    }

    /// The seat that controls the exiling permanent of [`Way::Exiled`]: it moves round the
    /// table with the owner's seat `c` and the turn's seat `t`, and is the owner's once in four.
    pub(super) fn exiler(self, c: usize, t: usize) -> Option<usize> {
        (self == Way::Exiled).then_some((c + t) % 4 + 1)
    }
}

/// How a discard trigger is decided: the rule, or the one mistake of a wrong engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// CR 701.9a, 702.29c, 702.29d, 113.6b, 603.2.
    Right,
    /// The row names no seat: any player's discard is heard (`DiscardRowAnySeat`).
    AnySeat,
    /// A "cycle" row has no mark: any discard is heard (`CycleRowHearsAnyDiscard`).
    AnyDiscard,
    /// A card that hears itself is listed on the battlefield, never where the discard
    /// put it (`OwnDiscardRowOnBattlefield`).
    OwnOnBattlefield,
    /// Every card put into a graveyard is heard as discarded by its owner
    /// (`DiscardHearsAnyCause`).
    AnyCause,
    /// A card that hears itself is listed from a graveyard only
    /// (`OwnDiscardHeardFromGraveyardOnly`).
    YardOnly,
}

impl Heard {
    /// Whether the trigger triggers when seat `d` loses a card `way`, its controller (for its
    /// own card, its owner) at seat `c`. A card with a trigger on its own cycling has cycling.
    pub fn fires(&self, c: usize, d: usize, way: Way) -> bool {
        way != Way::Milled && self.who.hears(c, d) && (!self.cycled || way.cycles(true))
    }

    /// How many times the trigger triggers in play `p` when it is decided by `rule`; the
    /// card has cycling when `cycling`. By the rule it is [`Heard::fires`], once. A wrong
    /// rule is one change to that: `AnyCause` also hears the card milled and, for a watcher,
    /// the resolved spell put into the graveyard of the seat whose turn it is.
    pub fn triggers(&self, rule: Rule, p: &Play, cycling: bool) -> u32 {
        let Play { c, d, t, way, .. } = *p;
        let who = |seat| rule == Rule::AnySeat || self.who.hears(c, seat);
        let kind = |cycled: bool| !self.cycled || cycled || rule == Rule::AnyDiscard;
        let deaf = self.own
            && (rule == Rule::OwnOnBattlefield || (rule == Rule::YardOnly && way == Way::Exiled));
        if deaf {
            return 0;
        }
        let mut n = u32::from(way != Way::Milled && who(d) && kind(way.cycles(cycling)));
        if rule == Rule::AnyCause && kind(false) {
            n += u32::from(way == Way::Milled && who(d));
            n += u32::from(way == Way::Spell && !self.own && who(t));
        }
        n
    }

    pub(super) fn cites(&self) -> &'static str {
        match (self.own, self.cycled) {
            (true, true) => "702.29c 113.6b 701.9a",
            (true, false) => "701.9a 113.6b",
            (false, true) => "702.29c 702.29a 603.2",
            (false, false) => "701.9a 702.29d 603.2",
        }
    }
}
