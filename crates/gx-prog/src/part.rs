//! `gx-prog::part`: what each kind of cost part is (CR 118.1, 601.2h, 602.2b): what paying it
//! does, who or what is taken for it, from where, and where that goes.
//!
//! This is the one definition of a cost part. The rules code that pays a part, the question
//! whether it can be paid, the list of objects the player picks from and the search for a payment
//! read the same entry ([`of`]). So a kind is one line of the table below: the line makes both the
//! kind's number ([`crate::spell::leg`], [`crate::spell_legs`]) and its entry, and a kind cannot
//! be written without one. A number with no line is [`NONE`]: no one can pay it.
//!
//! What a mana ability does after its cost is no part of this: the instruction table says it
//! ([`crate::op`]).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md), "Cost parts".

/// What paying a part does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Does {
    /// No part at all: a number without a kind.
    Unknown,
    /// Nothing is paid: a limit on when, a change of the total, a note for the effect, another way to pay
    /// some of the mana.
    Nothing,
    /// Nothing is paid: a condition that has to hold as the activation begins (CR 602.5b).
    Test,
    /// One use is counted against a limit (CR 602.5b).
    Mark,
    /// Part of the mana total, announced before it is locked (CR 601.2b, 601.2f).
    Mana,
    /// Life is paid (CR 119.4).
    Life,
    /// Energy counters leave the payer (CR 107.14).
    Energy,
    /// Loyalty counters are put or removed, once a turn (CR 606.3, 606.4).
    Loyalty,
    /// What is taken becomes tapped (CR 701.26a).
    Tap,
    /// What is taken becomes untapped (CR 107.6).
    Untap,
    /// What is taken becomes unattached from what it is attached to, and stays (CR 701.3d).
    Unattach,
    /// What is taken is exerted (CR 701.43a).
    Exert,
    /// What is taken is shown to every player and stays (CR 701.4a, 701.20a).
    Show,
    /// Counters are put on what is taken (CR 122.6).
    Put,
    /// Counters are removed from what is taken (CR 122.8).
    Take,
    /// What is taken leaves its zone, for where [`Part::to`] says.
    Give,
}

/// Who or what a part takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Takes {
    /// No object.
    Nobody,
    /// The source of the ability.
    Source,
    /// The permanent the source is attached to.
    Host,
    /// Objects the payer picks, a fixed number of them ([`Part::picks`]).
    Pick,
    /// As many as the announced X (CR 107.3a): paid as the part [`Part::plain`] of that many.
    PickX,
    /// Any number of objects the payer picks whose power or mana value totals `n`; of a [`Does::Take`] part so many
    /// counters, any number off each.
    Sum,
    /// `n` objects the payer picks, every two of which stand in the relation of [`flag::TOGETHER`]
    /// that the part has.
    Group,
    /// `n` objects no one picks (CR 701.9b).
    Random,
    /// All of them at once; none at all pays it.
    All,
}

/// Where what a [`Does::Give`] part takes goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum To {
    /// Nowhere: it stays.
    Stays,
    /// Its owner's graveyard, sacrificed (CR 701.21a).
    Sacrificed,
    /// Its owner's graveyard, discarded (CR 701.9a).
    Discarded,
    /// Its owner's hand (CR 400.3).
    Hand,
    /// Exile (CR 406.2).
    Exile,
    /// The top of its owner's library.
    Library,
    /// The bottom of its owner's library.
    Bottom,
    /// A permanent is sacrificed, a card of the graveyard exiled (CR 701.61a).
    Forage,
}

/// The zones a part takes from or a test counts in, a bit set.
pub mod from {
    /// The battlefield.
    pub const FIELD: u8 = 1;
    /// The payer's hand.
    pub const HAND: u8 = 2;
    /// The payer's graveyard, or every player's ([`super::flag::ANYONE`]).
    pub const YARD: u8 = 4;
    /// The warped cards in exile that the payer owns (CR 702.185b).
    pub const WARPED: u8 = 8;
}

/// What else holds for a part.
pub mod flag {
    /// The source is not taken (CR 109.2).
    pub const OTHER: u16 = 1;
    /// `n` is no count of objects: one object is taken, whatever `n` says.
    pub const ONE: u16 = 1 << 1;
    /// Whoever controls the permanents, or whose graveyard the cards are in, not the payer alone.
    pub const ANYONE: u16 = 1 << 2;
    /// The power of what is taken becomes the ability's X (CR 400.7j, 107.3a).
    pub const POWER: u16 = 1 << 3;
    /// Its toughness does.
    pub const TOUGHNESS: u16 = 1 << 4;
    /// Its mana value does.
    pub const MANA_VALUE: u16 = 1 << 5;
    /// A number the player announces or the payment reads (CR 107.3a), or what it taps to help
    /// (CR 701.67a), is kept on the ability's own stack object.
    pub const KEEPS_X: u16 = 1 << 6;
    /// Crew's bonus counts in the power (CR 702.122a), as it does for no other such part.
    pub const CREW: u16 = 1 << 7;
    /// Only a spell has such a part: an ability with it cannot be activated.
    pub const SPELL: u16 = 1 << 8;
    /// Whether what is taken can leave is not asked before it is offered (CR 614.17b). A gap in
    /// the rules code as it stands, written here so that it is seen; no kind should have it.
    pub const UNASKED: u16 = 1 << 9;
    /// The cost stage of a cast pays it as an additional cost (CR 601.2h).
    pub const CAST: u16 = 1 << 10;
    /// No two of a [`super::Takes::Group`] have a name in common, and each has one (CR 201.2b).
    pub const DIFFERENT_NAMES: u16 = 1 << 11;
    /// Every two have a name in common (CR 201.2a).
    pub const SAME_NAME: u16 = 1 << 12;
    /// Every two have one owner: the cards of a single graveyard (CR 404.2).
    pub const ONE_OWNER: u16 = 1 << 13;
    /// The relations of a group.
    pub const TOGETHER: u16 = DIFFERENT_NAMES | SAME_NAME | ONE_OWNER;
}

/// A cost part's kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Part {
    /// Its number, `gx_prog::spell::Leg::kind`.
    pub kind: u8,
    /// What paying it does.
    pub does: Does,
    /// Who or what it takes.
    pub takes: Takes,
    /// From where, [`from`] bits.
    pub from: u8,
    /// Where that goes.
    pub to: To,
    /// The kind a [`Takes::PickX`] part is paid as once X is known; its own number otherwise.
    pub plain: u8,
    /// [`flag`] bits.
    pub flags: u16,
}

const _: () = assert!(size_of::<Part>() == 8);

impl Part {
    /// Whether it has every bit of `flags`.
    #[inline]
    #[must_use]
    pub const fn has(self, flags: u16) -> bool {
        self.flags & flags == flags
    }

    /// Whether it takes something the payer picks: its candidates decide whether it can be paid.
    #[inline]
    #[must_use]
    pub const fn picked(self) -> bool {
        matches!(self.takes, Takes::Pick | Takes::Sum | Takes::Group)
    }

    /// Whether it takes a fixed number of objects the payer picks, and does more than tap them.
    #[inline]
    #[must_use]
    pub const fn chosen(self) -> bool {
        matches!(self.takes, Takes::Pick | Takes::Group) && !matches!(self.does, Does::Tap)
    }

    /// Whether what pays it depends on the objects together: their total, or how they stand to one another.
    #[inline]
    #[must_use]
    pub const fn joint(self) -> bool {
        matches!(self.takes, Takes::Sum | Takes::Group)
    }

    /// Whether an ability's X is announced for it (CR 107.3a, 602.2b): it is paid as [`Part::plain`] of that X.
    #[inline]
    #[must_use]
    pub const fn announced(self) -> bool {
        matches!(self.takes, Takes::PickX) && !self.has(flag::SPELL)
    }

    /// Whether it taps what the payer picks.
    #[inline]
    #[must_use]
    pub const fn taps(self) -> bool {
        self.picked() && matches!(self.does, Does::Tap)
    }

    /// Whether it takes one thing the payer picks and only shows or names it (CR 701.4a, 701.20a).
    #[inline]
    #[must_use]
    pub const fn picks_to_show(self) -> bool {
        matches!((self.does, self.takes), (Does::Show, Takes::Pick))
    }

    /// Whether what it takes leaves its zone.
    #[inline]
    #[must_use]
    pub const fn gives(self) -> bool {
        matches!(self.does, Does::Give)
    }

    /// Whether it gives the ability's own source up.
    #[inline]
    #[must_use]
    pub const fn gives_source(self) -> bool {
        self.gives() && matches!(self.takes, Takes::Source)
    }

    /// Whether a number of what it takes becomes the ability's X.
    #[inline]
    #[must_use]
    pub const fn records(self) -> bool {
        self.flags & (flag::POWER | flag::TOUGHNESS | flag::MANA_VALUE) != 0
    }

    /// Whether a payer has nothing to pay for it: a test, a limit or a change of the total.
    #[inline]
    #[must_use]
    pub const fn unpaid(self) -> bool {
        matches!(self.does, Does::Nothing | Does::Test | Does::Mark)
    }

    /// How many objects a part of number `n` takes by pick.
    #[inline]
    #[must_use]
    pub const fn picks(self, n: u16) -> u16 {
        if self.has(flag::ONE) { 1 } else { n }
    }

    /// The total that a [`Takes::Sum`] part of number `n` asks for: one that takes counters has their kind there too.
    #[inline]
    #[must_use]
    pub const fn total(self, n: u16) -> u16 {
        if matches!(self.does, Does::Take) {
            n & 0xff
        } else {
            n
        }
    }

    /// Whether it takes counters off several permanents, so many in all, however the payer divides them.
    #[inline]
    #[must_use]
    pub const fn among(self) -> bool {
        matches!((self.does, self.takes), (Does::Take, Takes::Sum))
    }

    /// Whether it takes counters off permanents the payer picks: one of them, or several together.
    #[inline]
    #[must_use]
    pub const fn uncounts(self) -> bool {
        self.picked() && matches!(self.does, Does::Take)
    }

    /// Whether what pays it is counted and not picked as a whole, so that a mana ability of the same payment could
    /// take some of it: life, counters, or mana that life can stand for (CR 118.3, 119.4, 107.4f).
    #[inline]
    #[must_use]
    pub const fn vies(self) -> bool {
        match self.does {
            Does::Life | Does::Take => true,
            Does::Mana => !self.has(flag::KEEPS_X),
            _ => false,
        }
    }

    /// Whether it takes objects from any zone of `from`.
    #[inline]
    #[must_use]
    pub const fn draws(self, from: u8) -> bool {
        self.from & from != 0
    }
}

/// The entry of a number that names no kind.
pub const NONE: Part = Part {
    kind: 0,
    does: Does::Unknown,
    takes: Takes::Nobody,
    from: 0,
    to: To::Stays,
    plain: 0,
    flags: 0,
};

/// One line per kind: `NAME = number: does, takes, from, to[, flags][, as KIND];`.
macro_rules! parts {
    ($($name:ident = $n:literal: $does:ident $takes:ident $from:expr, $to:ident, $flags:expr
        $(, as $plain:ident)?;)*) => {
        $(
            #[doc = concat!("The kind [`", stringify!($name), "`]: see where it is named.")]
            pub const $name: u8 = $n;
        )*

        /// The entries by number, 0 and every number not given out being [`NONE`].
        pub static PARTS: [Part; COUNT] = {
            let mut t = [NONE; COUNT];
            $(
                assert!(t[$n].kind == 0, "two kinds have one number");
                t[$n] = Part {
                    kind: $n,
                    does: Does::$does,
                    takes: Takes::$takes,
                    from: $from,
                    to: To::$to,
                    plain: parts!(@plain $name $($plain)?),
                    flags: $flags,
                };
            )*
            t
        };
    };
    (@plain $name:ident) => { $name };
    (@plain $name:ident $plain:ident) => { $plain };
}

/// One more than the highest number given out.
pub const COUNT: usize = 90;

use flag::{
    ANYONE, CAST, CREW, DIFFERENT_NAMES, KEEPS_X, MANA_VALUE, ONE, ONE_OWNER, OTHER, POWER,
    SAME_NAME, SPELL, TOUGHNESS, UNASKED,
};
use from::{FIELD, HAND, WARPED, YARD};

parts! {
    SACRIFICE_SELF = 1: Give Source FIELD, Sacrificed, 0;
    SACRIFICE = 2: Give Pick FIELD, Sacrificed, CAST;
    DISCARD = 3: Give Pick HAND, Discarded, CAST;
    LIFE = 4: Life Nobody 0, Stays, CAST;
    SACRIFICE_OTHER = 5: Give Pick FIELD, Sacrificed, OTHER;
    LOYALTY_ADD = 6: Loyalty Source FIELD, Stays, 0;
    LOYALTY_REMOVE = 7: Loyalty Source FIELD, Stays, 0;
    ONCE_PER_TURN = 8: Mark Nobody 0, Stays, 0;
    INSTANT_ONLY = 9: Nothing Nobody 0, Stays, 0;
    REQUIRES_CONTROL = 10: Test Nobody FIELD, Stays, 0;
    LIFE_IDENTITY = 11: Life Nobody 0, Stays, 0;
    SACRIFICE_OTHER_POWER = 12: Give Pick FIELD, Sacrificed, OTHER | POWER | KEEPS_X;
    TAP_UNTAPPED = 13: Tap Pick FIELD, Stays, CAST;
    TAP_POWER = 14: Tap Sum FIELD, Stays, OTHER | CREW;
    MANA_CHANGE = 15: Nothing Nobody 0, Stays, 0;
    ADD_COUNTERS_SELF = 16: Put Source FIELD, Stays, ONE;
    REMOVE_COUNTERS_SELF = 17: Take Source FIELD, Stays, ONE;
    MOVE = 18: Give Pick FIELD, Hand, UNASKED | CAST;
    MOVE_EXILE = 19: Give Pick FIELD, Exile, CAST;
    REQUIRES_SAME_NAME = 20: Test Nobody FIELD, Stays, 0;
    FLEX_PIP = 21: Mana Nobody 0, Stays, 0;
    X_MANA = 22: Mana Nobody 0, Stays, KEEPS_X;
    DISCARD_RANDOM = 23: Give Random HAND, Discarded, CAST, as DISCARD;
    SACRIFICE_POWER = 24: Give Pick FIELD, Sacrificed, POWER | KEEPS_X;
    SACRIFICE_TOUGHNESS = 25: Give Pick FIELD, Sacrificed, TOUGHNESS | KEEPS_X;
    SACRIFICE_OTHER_TOUGHNESS = 26: Give Pick FIELD, Sacrificed,
        OTHER | TOUGHNESS | KEEPS_X;
    SACRIFICE_MANA_VALUE = 27: Give Pick FIELD, Sacrificed, MANA_VALUE | KEEPS_X;
    MOVE_SELF = 28: Give Source FIELD, Hand, 0;
    MOVE_SELF_EXILE = 29: Give Source FIELD, Exile, 0;
    EXILE_FROM_GRAVEYARD = 30: Give Pick YARD, Exile, CAST;
    UNTAP_SELF = 31: Untap Source FIELD, Stays, 0;
    LOYALTY_REMOVE_X = 32: Loyalty Source FIELD, Stays, KEEPS_X;
    BEHOLD = 33: Show Pick FIELD | HAND, Stays, CAST;
    LIFE_HALF = 34: Life Nobody 0, Stays, 0;
    ONCE_EVER = 35: Mark Nobody 0, Stays, 0;
    SACRIFICE_OTHER_MANA_VALUE = 36: Give Pick FIELD, Sacrificed,
        OTHER | MANA_VALUE | KEEPS_X;
    RETURN_FROM_GRAVEYARD = 37: Give Pick YARD, Hand, UNASKED | CAST;
    EXILE_FROM_HAND = 38: Give Pick HAND, Exile, CAST;
    LESS_BY_OWN_COST = 39: Nothing Nobody 0, Stays, 0;
    RECORD_PAID = 40: Nothing Nobody 0, Stays, KEEPS_X;
    DISCARD_HAND = 41: Give All HAND, Discarded, 0;
    COULD_PRODUCE = 42: Test Nobody FIELD, Stays, ANYONE;
    TAP_UNTAPPED_X = 43: Tap PickX FIELD, Stays, KEEPS_X, as TAP_UNTAPPED;
    REQUIRES_POWER_SUM = 44: Test Nobody FIELD, Stays, 0;
    REQUIRES_POWERS = 45: Test Nobody FIELD, Stays, 0;
    REQUIRES_YARD = 46: Test Nobody YARD, Stays, 0;
    PAY_ENERGY = 47: Energy Nobody 0, Stays, CAST;
    SACRIFICE_X = 48: Give PickX FIELD, Sacrificed, KEEPS_X, as SACRIFICE;
    COLLECT_EVIDENCE = 49: Give Sum YARD, Exile, CAST;
    BLIGHT = 50: Put Pick FIELD, Stays, ONE | CAST;
    FORAGE = 51: Give Pick FIELD | YARD, Forage, CAST;
    EXERT_SELF = 52: Exert Source FIELD, Stays, 0;
    REMOVE_COUNTERS_FROM = 53: Take Pick FIELD, Stays, ONE;
    MAX_PER_TURN = 54: Mark Nobody FIELD, Stays, 0;
    TAP_HOST = 55: Tap Host FIELD, Stays, 0;
    TAP_POWER_SADDLE = 56: Tap Sum FIELD, Stays, OTHER;
    LIFE_VALUE = 57: Life Nobody 0, Stays, 0;
    DISCARD_X = 58: Give PickX HAND, Discarded, SPELL, as DISCARD;
    EXILE_GY_X = 59: Give PickX YARD, Exile, KEEPS_X, as EXILE_FROM_GRAVEYARD;
    REVEAL_HAND = 60: Show All HAND, Stays, SPELL | CAST;
    PUT_FROM_HAND_TOP = 61: Give Pick HAND, Library, UNASKED;
    CRAFT_EXILE = 62: Give Pick FIELD | YARD, Exile, 0;
    MANA_COST_OF_SOURCE = 63: Mana Nobody 0, Stays, 0;
    REQUIRES_OPPONENT = 64: Test Nobody FIELD, Stays, 0;
    SACRIFICE_ALL = 65: Give All FIELD, Sacrificed, 0;
    TAP_POWER_PLAIN = 66: Tap Sum FIELD, Stays, OTHER | CAST;
    REVEAL = 67: Show Pick HAND, Stays, CAST;
    EXILE_FROM_ANY_GRAVEYARD = 68: Give Pick YARD, Exile, ANYONE;
    UNTAP = 69: Untap Pick FIELD, Stays, 0;
    EXILE_GRAVEYARD = 70: Give All YARD, Exile, 0;
    HELPED = 71: Nothing Nobody 0, Stays, KEEPS_X | CAST;
    REMOVE_COUNTERS_SELF_X = 72: Take Source FIELD, Stays, KEEPS_X, as REMOVE_COUNTERS_SELF;
    BEHOLD_EXILE = 73: Give Pick FIELD | HAND, Exile, CAST;
    REVEAL_X = 74: Show PickX HAND, Stays, KEEPS_X, as REVEAL;
    PAY_ENERGY_X = 75: Energy PickX 0, Stays, KEEPS_X, as PAY_ENERGY;
    DISCARD_DIFFERENT = 76: Give Group HAND, Discarded, DIFFERENT_NAMES;
    DISCARD_SAME = 77: Give Group HAND, Discarded, SAME_NAME;
    SACRIFICE_DIFFERENT = 78: Give Group FIELD, Sacrificed, DIFFERENT_NAMES;
    EXILE_FROM_ONE_GRAVEYARD = 79: Give Group YARD, Exile, ANYONE | ONE_OWNER;
    EXILE_GY_VALUE = 80: Give Sum YARD, Exile, 0;
    CRAFT_EXILE_X = 81: Give PickX FIELD | YARD, Exile, KEEPS_X, as CRAFT_EXILE;
    UNATTACH = 82: Unattach Pick FIELD, Stays, ANYONE;
    REMOVE_COUNTERS_AMONG = 83: Take Sum FIELD, Stays, CAST;
    MOVE_SELF_BOTTOM = 86: Give Source FIELD, Bottom, 0;
    BLIGHT_X = 88: Put PickX FIELD, Stays, KEEPS_X | SPELL, as BLIGHT;
    GET_COUNTERS = 87: Put Nobody 0, Stays, 0;
    OWN_OR_WARPED = 89: Show Pick FIELD | WARPED, Stays, CAST;
    LIFE_X = 84: Life PickX 0, Stays, KEEPS_X, as LIFE;
    HELPED_X = 85: Nothing PickX 0, Stays, KEEPS_X, as HELPED;
}

/// The entry of kind `k`; [`NONE`] for a number that names none.
#[inline]
#[must_use]
pub fn of(k: u8) -> Part {
    PARTS.get(usize::from(k)).copied().unwrap_or(NONE)
}
