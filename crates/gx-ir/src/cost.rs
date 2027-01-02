//! `gx-ir::cost`: the typed IR: costs (CR 118, 602.1a).
//!
//! A [`ManaCost`] is pips per colour, colourless, snow, generic and X (CR 107.4,
//! 202.1); a [`Cost`] is its parts in printed order (CR 118.1, 601.2h:
//! the player pays them in any order).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Counter;
use crate::filter::{Colour, Filter, ObjRef, ObjSet};
use crate::value::Value;

/// Maximum hybrid/Phyrexian symbols in one [`ManaCost`]'s side-list.
pub const MAX_FLEX: usize = 8;

/// One hybrid or Phyrexian mana symbol in a mana cost's optional side-list
/// (CR 107.4e, 107.4f, 202.3f, 202.3g).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlexPip {
    /// Two-colour hybrid `{a/b}` (CR 107.4e): 1 mana of either colour; MV 1.
    Hybrid(Colour, Colour),
    /// Monocoloured-two-generic hybrid `{2/c}` (CR 107.4e, 202.3f): `{2}` or 1 mana of `c`; MV 2.
    TwoGeneric(Colour),
    /// Single-colour Phyrexian `{c/P}` (CR 107.4f, 202.3g): 1 mana of `c` or 2 life; MV 1.
    Phyrexian(Colour),
    /// Hybrid Phyrexian `{a/b/P}` (CR 107.4f, 202.3g): 1 mana of `a`, `b`, or 2 life; MV 1.
    HybridPhyrexian(Colour, Colour),
}

impl FlexPip {
    /// Its mana value contribution (CR 202.3f, 202.3g).
    pub const fn mana_value(self) -> u8 {
        match self {
            Self::TwoGeneric(_) => 2,
            Self::Hybrid(..) | Self::Phyrexian(_) | Self::HybridPhyrexian(..) => 1,
        }
    }

    /// WUBRG colour bits this symbol contributes (CR 202.2, 105.2).
    pub const fn colour_mask(self) -> u8 {
        match self {
            Self::Hybrid(a, b) | Self::HybridPhyrexian(a, b) => (1 << a as u8) | (1 << b as u8),
            Self::TwoGeneric(c) | Self::Phyrexian(c) => 1 << c as u8,
        }
    }
}

/// Optional side-list of hybrid and Phyrexian mana symbols (`Copy`, empty for
/// ordinary costs; CR 107.4e, 107.4f).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlexList {
    items: [Option<FlexPip>; MAX_FLEX],
    len: u8,
}

impl FlexList {
    /// An empty side-list (ordinary cards).
    pub const EMPTY: Self = Self {
        items: [None; MAX_FLEX],
        len: 0,
    };

    /// Whether no hybrid or Phyrexian symbols are present.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of symbols in the side-list.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Appends one symbol; returns `false` when full.
    pub fn push(&mut self, pip: FlexPip) -> bool {
        let i = self.len as usize;
        let Some(slot) = self.items.get_mut(i) else {
            return false;
        };
        *slot = Some(pip);
        self.len += 1;
        true
    }

    /// Iterates over the present symbols in printed order.
    pub fn iter(&self) -> impl Iterator<Item = FlexPip> + '_ {
        self.items.iter().take(self.len as usize).flatten().copied()
    }

    /// Total mana value contributed by the side-list (CR 202.3f, 202.3g).
    pub fn mana_value(&self) -> u8 {
        self.iter()
            .fold(0u8, |a, p| a.saturating_add(p.mana_value()))
    }

    /// Combined WUBRG colour bits of the side-list (CR 202.2).
    pub fn colour_mask(&self) -> u8 {
        self.iter().fold(0u8, |m, p| m | p.colour_mask())
    }
}

/// A mana cost: one count per colour (WUBRG), colourless `{C}`, snow `{S}`,
/// generic, `{X}` symbols, and an optional side-list of hybrid/Phyrexian pips
/// (CR 107.3, 107.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaCost {
    /// Pips per type: W, U, B, R, G, then colourless `{C}`.
    pub pips: [u8; 6],
    /// Generic mana.
    pub generic: u8,
    /// `{X}` symbols.
    pub x: u8,
    /// Optional hybrid and Phyrexian symbols (empty for ordinary costs).
    pub flex: FlexList,
    /// Snow mana `{S}` symbols (CR 107.4h).
    pub snow: u8,
}

impl ManaCost {
    /// Its mana value with X as 0 (CR 202.3, 107.3, 107.4h, 202.3f, 202.3g).
    pub fn value(&self) -> u8 {
        self.pips
            .iter()
            .fold(self.generic, |a, &p| a.saturating_add(p))
            .saturating_add(self.snow)
            .saturating_add(self.flex.mana_value())
    }

    /// Combined WUBRG colour bits of fixed pips and side-list (CR 202.2).
    pub fn colour_mask(&self) -> u8 {
        let fixed = self
            .pips
            .iter()
            .take(5)
            .enumerate()
            .filter(|(_, p)| **p > 0)
            .fold(0u8, |m, (i, _)| m | 1 << i);
        fixed | self.flex.colour_mask()
    }
}

/// Whose cost a [`CostPart::TapPower`] is: who "crews" and who "saddles" a permanent is told by it
/// (CR 702.122b, 702.171c), and a bonus to crewing Vehicles counts to crew's alone (CR 702.122a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PowerTap {
    /// Crew's (CR 702.122a).
    Crew,
    /// Saddle's (CR 702.171a).
    Saddle,
    /// An ability's that is neither.
    Neither,
}

/// One part of a cost (CR 118, 602.1a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CostPart {
    /// Mana (CR 118.1).
    Mana(ManaCost),
    /// `{T}`: tap the source (CR 107.5).
    Tap,
    /// `{Q}`: untap the source (CR 107.6).
    Untap,
    /// Sacrifice `count` objects of a set (CR 701.21); `One(Source)` is
    /// "sacrifice this".
    Sacrifice {
        /// The objects chosen from.
        set: ObjSet,
        /// How many.
        count: u8,
    },
    /// Discard `count` cards that pass `filter` (CR 701.9).
    Discard {
        /// How many.
        count: u8,
        /// What each card must be.
        filter: Filter,
        /// At random (CR 701.9b).
        random: bool,
    },
    /// Pay life (CR 119.4).
    PayLife(Value),
    /// Remove counters from an object, or from among the objects of a set, as many off each as the
    /// payer chooses (CR 118.3, 122.8).
    RemoveCounters {
        /// The object, or the set.
        from: ObjSet,
        /// The kind (None: any).
        counter: Option<Counter>,
        /// How many.
        count: Value,
    },
    /// Tap `count` untapped objects of the set (CR 602.2b).
    TapUntapped {
        /// How many.
        count: u8,
        /// The objects chosen from.
        set: ObjSet,
    },
    /// Tap any number of untapped objects of the set with total power `power`
    /// or more (CR 702.122a, 702.171a).
    TapPower {
        /// The total power.
        power: u8,
        /// The objects chosen from.
        set: ObjSet,
        /// Which keyword's cost it is.
        of: PowerTap,
    },
    /// Not paid: this ability costs `by` mana less, or `more` (CR 601.2f, 602.2b, 118.7), a number
    /// counted as the total is determined: generic mana, or mana of `colour`, of which what the cost has
    /// no more of comes off its generic mana (CR 118.7c). A change under a condition is
    /// [`Value::When`](crate::value::Value::When): the amount while the condition holds, else 0.
    ManaChange {
        /// Whether the cost goes up.
        more: bool,
        /// The colour of a mana that comes off; `None` for generic mana.
        colour: Option<crate::effect::Mana>,
        /// How much mana it changes by.
        by: crate::value::Value,
    },
    /// Not paid: only mana of this colour may be spent on the {X} of this ability's cost (CR 107.3a, 106.6).
    XOf(crate::effect::Mana),
    // M1S-1 (seam M1-IR2)
    /// Move `count` objects of `set` to `to`, its owner's zone (CR 118.3,
    /// 400.3); the activator picks which (CR 602.2b).
    Move {
        /// The objects chosen from.
        set: ObjSet,
        /// How many.
        count: u8,
        /// Where they go.
        to: crate::effect::Destination,
    },
    /// Put `count` counters of `kind` on the source as a cost (CR 118.3,
    /// 602.2b).
    PutCountersOnSource {
        /// The counter kind.
        kind: Counter,
        /// How many, 1 to 255.
        count: u8,
    },
    // M1P-0b (seam M1P)
    /// Put (positive) or remove (negative) this many loyalty counters
    /// (CR 606.4).
    Loyalty(i8),
    /// Remove X loyalty counters (CR 606.4).
    LoyaltyX,
    /// Pay any one of these costs (CR 118.8).
    OneOf(Vec<Cost>),
    /// Behold this many different objects that pass the filter: permanents you control and cards you reveal from
    /// your hand (CR 701.4a).
    Behold(Filter, u8),
    // M1c pay-any (D-LABEL)
    /// Pay this mana cost any number of times, the number picked as the
    /// payment is made ("pay any amount of {R}", CR 107.1b, 118.1).
    ManaAnyNumberOfTimes(ManaCost),
    /// Discard every card in the payer's hand at once; an empty hand pays it
    /// (CR 118.3, 701.9a).
    DiscardHand,
    // #4986 (D-LABEL append)
    /// Pay this many energy: the payer removes that many energy counters from
    /// themselves, and cannot pay with fewer (CR 107.14, 118.3).
    PayEnergy(u8),
    /// Pay one energy for each unit of a number the payer picks as the
    /// payment is made, from none up to what they hold ("pay any amount of
    /// {E}", CR 107.14, 107.1b, 118.12).
    PayEnergyAnyAmount,
    // SIGN: #5159 list 096 PR a, appended
    /// Pay this mana cost with the `{X}` the payer picks as the payment is
    /// made, from 0 up to what they can pay ("you may pay {X}{R}", CR 107.3f,
    /// 118.1, 118.12): the X is the payment's number, not an announced one.
    ManaChosenX(ManaCost),
    // SIGN: #5223 PR 2 (collect evidence), appended
    /// Collect evidence N: exile any number of cards from the payer's graveyard
    /// with total mana value N or greater (CR 701.59a); a graveyard whose
    /// cards total less cannot pay it (CR 701.59b).
    CollectEvidence(u8),
    // SIGN: #5223 PR 1, appended
    /// Blight `n`: the payer puts `n` -1/-1 counters on one creature they
    /// control, their choice (CR 701.68a); a cost, or a step a reflexive
    /// trigger may follow (CR 701.68c).
    Blight(u8),
    // SIGN: #2394 (exert as a cost), appended
    /// Exert the source (CR 701.43a, 602.2b): it does not untap during its
    /// controller's next untap step; an exerted permanent exerts again at no
    /// extra cost (701.43b).
    Exert,
    // SIGN: gx-d99c #5159 list 098 batch e, appended
    /// Remove `count` counters (of `counter`, `None` for any kind) from one
    /// permanent that passes `filter`, the payer's choice (CR 118.3, 602.2b,
    /// 122.8). Only a permanent the payer controls is offered, and only one
    /// holding the counters.
    RemoveCountersFrom {
        /// What the chosen permanent must be.
        filter: Filter,
        /// The kind (None: any).
        counter: Option<Counter>,
        /// How many, 1 to 255.
        count: u8,
    },
    // SIGN: #2729 (tap the permanent the source is attached to), appended
    /// Tap the permanent the source is attached to, "tap enchanted creature"
    /// (CR 602.2b, 701.26a, 303.4): no decision, and no summoning sickness
    /// test, as it is no `{T}` of that permanent (CR 302.6). Unpayable while
    /// the source is attached to nothing or the host is already tapped.
    TapHost,
    // SIGN: gx-c4b2 #5626 (reveal your hand as a casting cost), appended
    /// Reveal every card in the payer's hand at once (CR 118.3, 118.9,
    /// 601.2b, 701.16a); an empty hand pays it.
    RevealHand,
    // SIGN: gx-d99c #6278 (the mana cost of an object as a cost), appended
    /// Pay the mana cost of the object (CR 118.6, 202.1, 602.1a); an object
    /// with no mana cost makes the cost unpayable (CR 118.6).
    ManaCostOf(ObjRef),
    // SIGN: gx-d99c #6859 (a sacrifice of a whole set), appended
    /// Sacrifice every object of the set (CR 602.2b, 701.21a): nothing is
    /// chosen, and an empty set pays it.
    SacrificeAll {
        /// The objects, all of them.
        set: ObjSet,
    },
    // SIGN: gx-d99c #6982 (an energy payment that is at least one), appended
    /// [`PayEnergyAnyAmount`](Self::PayEnergyAnyAmount) of at least one ("pay
    /// one or more {E}", CR 107.14, 118.12): a payer who pays nothing declines.
    PayEnergyOneOrMore,
    // SIGN: gx-c05d #7301 PR 1 (a counted mana payment), appended
    /// Pay this mana cost with every `{X}` symbol being the value `x`, read
    /// once, when the payment is made (CR 107.3c, 608.2h, 118.12): "{X}, where
    /// X is its power", "{2} plus an additional {1} for each ..." (one `{X}`
    /// beside two generic). A payment made as something resolves only.
    ManaCounted {
        /// The symbols, `{X}` at least once.
        mana: ManaCost,
        /// What each `{X}` is; below 0 is 0 (CR 107.1b).
        x: Value,
    },
    /// Reveal cards of the payer's hand (CR 701.20a), so many of them or, without a number, any number. A
    /// price as a permanent enters ([`crate::enter::Price`]) is the only cost without a number.
    RevealCards {
        /// How many; `None` for any number.
        count: Option<u8>,
        /// What each card must be.
        filter: Filter,
    },
    /// Pay `mana`; for each generic mana in it the payer may tap an untapped permanent they control that
    /// passes `by` in place of that mana, and in place of no other mana of the whole cost (waterbend, CR
    /// 701.67a, 701.67b).
    Helped {
        /// The mana.
        mana: ManaCost,
        /// What each permanent must be.
        by: Filter,
    },
    /// `part`, written with a count of one, as many times as the number announced with the spell or
    /// ability, which no mana symbol shows (CR 107.3a, 601.2b, 602.2b): "sacrifice X creatures",
    /// "discard X cards", "sacrifice any number of creatures".
    Announced {
        /// Which number it is.
        many: Many,
        /// What is paid that many times.
        part: Box<CostPart>,
    },
    // SIGN: gx-d99c (cost parts, first cut), appended
    /// Put `count` counters on one permanent that passes `filter`, the payer's choice among those they
    /// control (CR 118.3, 602.2b, 122.6).
    PutCountersOn {
        /// What the chosen permanent must be.
        filter: Filter,
        /// The kind.
        counter: Counter,
        /// How many, 1 to 255.
        count: u8,
    },
    /// The payer gets `count` counters of a kind a player can have (CR 118.3, 122.1f, 122.6).
    GetCounters {
        /// The kind.
        counter: Counter,
        /// How many, 1 to 255.
        count: u8,
    },
    /// Untap `count` tapped objects of the set (CR 602.2b, 701.26b), each picked by the payer. No `{Q}`: it
    /// asks nothing about summoning sickness (CR 302.6).
    UntapTapped {
        /// How many.
        count: u8,
        /// The objects chosen from.
        set: ObjSet,
    },
    /// Move every object of the set to `to`, its owner's zone (CR 118.3, 602.2b): nothing is chosen, and an
    /// empty set pays it.
    MoveAll {
        /// The objects, all of them.
        set: ObjSet,
        /// Where they go.
        to: crate::effect::Destination,
    },
    /// The X the rest of the cost announces is this at least: "X can't be 0" (CR 107.3a, 601.2b, 602.2b).
    LeastX(u8),
    /// Pay energy for each unit of the number, read once as the payment is made ("an amount of {E} equal to its mana
    /// value", CR 107.14, 608.2c). A payment made as something resolves only.
    PayEnergyValue(Value),
    /// The object becomes unattached and stays (CR 118.3, 602.2b, 701.3d). It cannot be paid while the object is
    /// attached to nothing; who controls the object is not asked.
    Unattach(ObjRef),
    /// `part`, paid with objects that go together so: "with different names", "from a single graveyard".
    Together {
        /// What is paid.
        part: Box<CostPart>,
        /// How the objects go together.
        how: Together,
    },
    /// [`CollectEvidence`](Self::CollectEvidence) of an X that the payer picks as the payment is made, from 0 up to
    /// the total mana value of their graveyard (CR 107.3f, 701.59b): the payment's number, whatever is exiled for it.
    CollectEvidenceX,
    /// [`ManaAnyNumberOfTimes`](Self::ManaAnyNumberOfTimes), this many times at most (CR 118.12, 603.12a).
    ManaUpToTimes(ManaCost, u8),
    /// Choose one permanent you control, or one warped card you own in exile (CR 702.185b), that passes the filter; it
    /// stays where it is.
    OwnOrWarped(Filter),
}

/// What the objects of a [`CostPart::Together`] have in common, or add up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Together {
    /// Each has a name, and no two have one in common (CR 201.2b).
    DifferentNames,
    /// They have a name in common (CR 201.2a).
    SameName,
    /// They have one owner: cards of a single graveyard (CR 404.2).
    OneOwner,
    /// Their total mana value is this at least (CR 202.3).
    ManaValue(u8),
}

/// The number of a [`CostPart::Announced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Many {
    /// The X announced, which the rest of the cost and the text may name too (CR 107.3a).
    X,
    /// A number of its own, this at least ("any number of", "one or more").
    Least(u8),
    /// All there are as the part is paid, which no one announces ("remove all charge counters").
    All,
}

impl CostPart {
    /// `part`, X times (CR 107.3a).
    pub fn times_x(part: CostPart) -> CostPart {
        CostPart::Announced {
            many: Many::X,
            part: Box::new(part),
        }
    }
}

/// A cost: its parts in printed order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cost {
    /// The parts.
    pub parts: Vec<CostPart>,
}
