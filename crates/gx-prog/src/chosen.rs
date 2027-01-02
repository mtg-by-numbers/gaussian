//! `gx-prog::chosen`: the one table of the values a permanent keeps because
//! its controller chose them as it entered (CR 607.2, 614.1c, 614.12), or a
//! spell or ability because one was chosen as it resolved (CR 608.2d).
//!
//! A kind is one [`Row`]: the link id its value is kept under, the question
//! that asks for it and so its candidates, and which values are a choice. The
//! question (`gx_core::control::choose`), the staged mark of an entering
//! permanent (`gx_core::act::entering::chosen`), the reader of the engine and
//! of the view (`gx_view::chars::chosen`) and the sweep of the links pool all
//! read this table: a new kind is a number in [`kind`] and a row in [`ROWS`].
//!
//! Every link id lies in the engine's object marks
//! (`gx_core::marks::link::ENGINE`), so the value goes with its object
//! (CR 400.7).
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::subtype_kinds::ty;

/// The kinds of kept value: the index of a row in [`ROWS`] plus 1.
pub mod kind {
    /// No choice.
    pub const NONE: u8 = 0;
    /// A creature type (CR 205.3m), or a land type of an entry that says so ([`super::land`]): its
    /// subtype id.
    pub const TYPE: u8 = 1;
    /// A colour (CR 105.1): its index W U B R G.
    pub const COLOUR: u8 = 2;
    /// One of two words with no rules meaning (CR 607.2f, 614.12b): its index.
    /// The abilities anchored to a word read it (CR 607.2m).
    pub const WORD: u8 = 3;
    /// One of two listed sizes (CR 208.2b, 614.12a): its index. It is the
    /// permanent's base power and toughness.
    pub const SIZE: u8 = 4;
    /// A player (CR 607.2d, 614.12): the seat.
    pub const PLAYER: u8 = 5;
    /// A card name (CR 201.4): its name id, one name also of a card with two (CR 201.4b).
    pub const NAME: u8 = 6;
    /// A number between two printed ones (CR 107.1, 607.2d, 614.12): the number.
    pub const NUMBER: u8 = 7;
    /// A card type (CR 205.2a): its bit number in a face's types ([`ty`](super::ty)).
    pub const CARD_TYPE: u8 = 8;
    /// Odd or even (CR 107.1): 0 is even, 1 is odd.
    pub const PARITY: u8 = 9;
    /// An object on the battlefield (CR 607.2d): its tag, its slot and the low bits of its incarnation
    /// ([`tag`](super::tag)). The row ends as that object leaves (CR 400.7).
    pub const OBJECT: u8 = 10;
}

/// What a [`kind::TYPE`] entry choice of a land type offers, for
/// [`Entry::except`](crate::enter::Entry::except): the basic land types of a mask (Plains, Island,
/// Swamp, Mountain, Forest are bits 0 to 4; CR 305.6), or every land type.
pub mod land {
    /// All five basic land types.
    pub const BASIC: u8 = 0x1F;
    /// Every land type (CR 205.3i).
    pub const ANY: u8 = 0x20;
    /// No land type: a creature type of the list of [`TYPE_LISTS`](super::TYPE_LISTS) with the number
    /// that follows.
    pub const LISTED: u8 = 0x40;
}

/// The lists of creature types that cards offer (CR 205.3m). A new one is a new row at the end.
pub const TYPE_LISTS: [&[&str]; 1] = [&[
    "Elemental",
    "Elf",
    "Faerie",
    "Giant",
    "Goblin",
    "Kithkin",
    "Merfolk",
    "Treefolk",
]];

/// The question a kind asks, which has its candidates and says what a value is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Question {
    /// A subtype that belongs to one of these card types (CR 205.3): its id.
    Subtype(u16),
    /// One of the five colours (CR 105.1): its index.
    Colour,
    /// One of this many listed options: its index.
    Option(u8),
    /// A player in the game (CR 102.1): the seat.
    Seat,
    /// The name of a card (CR 201.4) that a [`NameRule`] allows: its name id.
    Name,
    /// One of the basic land types of a mask ([`land`]): its subtype id.
    BasicLand(u8),
    /// One of the creature types of a list of [`TYPE_LISTS`]: its subtype id.
    Listed(u8),
    /// One of these card types, bits of a face's types (CR 205.2a): its bit number.
    CardType(u16),
    /// A number (CR 107.1) from the lowest to the highest the card prints ([`numbers`]), or the life paid
    /// ([`LIFE`]): itself.
    Number,
    /// An object, which no entry asks for: its tag, any number but [`MARK_NONE`].
    Object,
}

/// How many card types there are (CR 205.2a), one bit each.
pub const CARD_TYPES: u16 = 15;

/// The lists of card types that cards offer; an entry holds the place in it as its
/// [`Entry::except`](crate::enter::Entry::except), 0 for any. A new one is a new row at the end.
pub const CARD_TYPE_LISTS: [u16; 5] = [
    (1 << CARD_TYPES) - 1,
    ty::ARTIFACT | ty::CREATURE | ty::ENCHANTMENT | ty::INSTANT | ty::SORCERY,
    ty::ARTIFACT | ty::ENCHANTMENT | ty::INSTANT | ty::SORCERY | ty::PLANESWALKER,
    ((1 << CARD_TYPES) - 1) & !(ty::CREATURE | ty::LAND),
    ((1 << CARD_TYPES) - 1) & !ty::CREATURE,
];

/// What an entry choice of kind `k` asks, by the entering face's
/// [`Entry::except`](crate::enter::Entry::except) less 1, `None` for a face that says nothing.
pub fn asked(k: u8, except: Option<u8>) -> Option<Question> {
    let ask = row(k)?.ask;
    match (k, except) {
        (kind::TYPE, Some(land::ANY)) => Some(Question::Subtype(ty::LAND)),
        (kind::TYPE, Some(of)) if of >= land::LISTED => Some(Question::Listed(of - land::LISTED)),
        (kind::TYPE, Some(of)) => Some(Question::BasicLand(of)),
        (kind::CARD_TYPE, Some(at)) => {
            (CARD_TYPE_LISTS.get(usize::from(at))).map(|&of| Question::CardType(of))
        }
        (kind::SIZE, Some(n)) if n >= PAIR => Some(Question::Option(n)),
        _ => Some(ask),
    }
}

/// How many colours a colour choice lists (CR 105.1).
pub const COLOURS: u8 = 5;

/// How many options a choice of words or of sizes lists (CR 607.2f, 208.2b).
pub const PAIR: u8 = 2;

/// How many seats a player choice numbers.
pub const SEATS: u8 = 8;

/// The value of a choice that was never made (its chooser left the game,
/// CR 800.4a): past every subtype id and option.
pub const MARK_NONE: u16 = 0xFFFE;

impl Question {
    /// How many options it lists, numbered from 0; `None` for subtype and name
    /// ids, which the program numbers.
    pub const fn options(self) -> Option<u16> {
        match self {
            Question::Subtype(_)
            | Question::BasicLand(_)
            | Question::Listed(_)
            | Question::Name
            | Question::Object => None,
            Question::CardType(_) => Some(CARD_TYPES),
            Question::Colour => Some(COLOURS as u16),
            Question::Option(n) => Some(n as u16),
            Question::Seat => Some(SEATS as u16),
            Question::Number => Some(crate::op::ANY_MOST as u16 + 1),
        }
    }

    /// The value the stored `v` is; `None` when no choice was made.
    pub const fn read(self, v: u16) -> Option<u16> {
        let made = match self.options() {
            Some(n) => v < n,
            // The tag of the first slot is 0 at every sixteenth zone change.
            None if matches!(self, Question::Object) => v != MARK_NONE,
            None => v != 0 && v < MARK_NONE,
        };
        if made { Some(v) } else { None }
    }
}

/// One kind of kept value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Row {
    /// The link id of its row in the links pool.
    pub link: u16,
    /// What is asked.
    pub ask: Question,
    /// Whether an ability on the stack reads it from its source, so that one
    /// made while the choice was unlinked says so (CR 607.5a). A size is no
    /// ability's; an anchored ability asks its word where it is read.
    pub on_stack: bool,
}

/// Every kind, in the order of [`kind`].
pub const ROWS: [Row; 10] = [
    Row {
        link: 0x7F46,
        ask: Question::Subtype(ty::CREATURE | ty::KINDRED),
        on_stack: true,
    },
    Row {
        link: 0x7F47,
        ask: Question::Colour,
        on_stack: true,
    },
    Row {
        link: 0x7F48,
        ask: Question::Option(PAIR),
        on_stack: false,
    },
    Row {
        link: 0x7F49,
        ask: Question::Option(PAIR),
        on_stack: false,
    },
    Row {
        link: 0x7F90,
        ask: Question::Seat,
        on_stack: true,
    },
    Row {
        link: 0x7FB5,
        ask: Question::Name,
        on_stack: true,
    },
    Row {
        link: 0x7F93,
        ask: Question::Number,
        on_stack: true,
    },
    Row {
        link: 0x7FBE,
        ask: Question::CardType(CARD_TYPE_LISTS[0]),
        on_stack: true,
    },
    Row {
        link: 0x7FBF,
        ask: Question::Option(PAIR),
        on_stack: true,
    },
    Row {
        link: 0x7FCA,
        ask: Question::Object,
        on_stack: true,
    },
];

/// The bits of a number range's code that hold the highest number.
const HIGHEST: u8 = crate::op::NUMBER_MOST;

/// The code of the numbers from `lo` to `hi` that an entering permanent's text offers, for
/// [`Entry::except`](crate::enter::Entry::except); `None` for a range with no code.
pub const fn number_code(lo: u8, hi: u8) -> Option<u8> {
    // The code plus 1 is a byte too.
    if lo < hi && hi <= HIGHEST && lo < u8::MAX / (HIGHEST + 1) {
        Some(lo * (HIGHEST + 1) + hi)
    } else {
        None
    }
}

/// The code, past every one of [`number_code`], of an entry that asks for any amount of life: a number from 0
/// to the life the chooser can pay, who pays it as it enters (CR 119.4, 614.1c, 614.12).
pub const LIFE: u8 = u8::MAX - 1;

/// The lowest and the highest number of the code `c` ([`number_code`]).
pub const fn numbers(c: u8) -> (u8, u8) {
    (c / (HIGHEST + 1), c & HIGHEST)
}

/// The row [`given::LINK`] of a choice kept for the abilities a copy effect gives (CR 607.5).
pub mod given {
    /// The link id (`gx-core::marks::link::GIVEN_CHOICE`).
    pub const LINK: u16 = 0x7FC8;
    /// The low bits that hold the choice; the kind is in as many above it, and the number of the
    /// effect in the rest.
    const BITS: u32 = 4;

    /// The value of the row for the choice `v` of kind `k` under the effect `by`; `None` for one that
    /// does not fit.
    pub fn pack(k: u8, v: u16, by: u16) -> Option<u16> {
        let fits = k >> BITS == 0 && v >> BITS == 0 && by >> (2 * BITS) == 0;
        fits.then_some(by << (2 * BITS) | u16::from(k) << BITS | v)
    }

    /// The kind, the choice and the number of the effect in the value `row`.
    pub fn read(row: u16) -> (u8, u16, u16) {
        ((row >> BITS & 15) as u8, row & 15, row >> (2 * BITS))
    }
}

/// Whether `ops` hold a `DESIGNATE` that has a permanent keep a choice (CR 607.2d;
/// [`DESIGNATE_KEEP_CHOICE`](crate::enter::DESIGNATE_KEEP_CHOICE)).
pub fn keeps(ops: &[crate::op::d02_ir_program_filters::Op]) -> bool {
    ops.iter().any(|w| {
        w.opcode == crate::op::Opcode::Designate as u8
            && crate::op::Instr::decode(*w).is_ok_and(|i| {
                matches!(i.args[1], crate::op::Arg::Imm(id)
                    if id as u8 == crate::enter::DESIGNATE_KEEP_CHOICE)
            })
    })
}

/// What a [`kind::OBJECT`] row holds of the object `obj`, an `ObjRef::to_u32`: `gx_state`'s tag of a link row,
/// which `gx-view` checks it equals.
pub const fn tag(obj: u32) -> u16 {
    (obj & 0x0FFF | obj >> 16 << 12) as u16
}

/// The row of kind `k`; `None` for [`kind::NONE`] and a number past the last.
#[inline]
pub fn row(k: u8) -> Option<Row> {
    ROWS.get(usize::from(k).checked_sub(1)?).copied()
}

/// The link id of kind `k`, for a constant: fails to compile for no kind.
pub const fn link(k: u8) -> u16 {
    let (mut rest, mut i, mut id): (&[Row], u8, u16) = (&ROWS, 1, 0);
    while let [r, tail @ ..] = rest {
        if i == k {
            id = r.link;
        }
        (rest, i) = (tail, i + 1);
    }
    assert!(id != 0, "no kind of chosen value");
    id
}

/// The high byte of every link id of the table.
const PAGE: u16 = {
    let [first, ..] = &ROWS;
    first.link & 0xFF00
};

/// The kind of each link id of [`PAGE`], by its low byte; [`kind::NONE`] for an id of none.
static KIND_OF: [u8; 256] = {
    let mut out = [kind::NONE; 256];
    let (mut cells, mut id): (&mut [u8], u16) = (&mut out, PAGE);
    while let [cell, tail @ ..] = cells {
        let (mut rows, mut k): (&[Row], u8) = (&ROWS, 1);
        while let [r, more @ ..] = rows {
            assert!(r.link & 0xFF00 == PAGE, "a link id off the page");
            if r.link == id {
                *cell = k;
            }
            (rows, k) = (more, k + 1);
        }
        (cells, id) = (tail, id + 1);
    }
    out
};

/// The kind kept under link id `link`, if it is one of the table's: one read, however many kinds there are.
#[inline]
pub fn of_link(link: u16) -> Option<u8> {
    let k = *KIND_OF.get(usize::from(link.checked_sub(PAGE)?))?;
    (k != kind::NONE).then_some(k)
}

/// A set of kinds, bit `k` for kind `k` ([`one`]): what a reader wants of an
/// object, so a walk over the link rows stops once it has them.
pub type Kinds = u16;

/// The set of kind `k` alone.
pub const fn one(k: u8) -> Kinds {
    1 << k
}

/// The kinds a filter's atoms compare an object with.
pub const FILTER: Kinds = one(kind::TYPE)
    | one(kind::COLOUR)
    | one(kind::PLAYER)
    | one(kind::NAME)
    | one(kind::CARD_TYPE)
    | one(kind::PARITY)
    | one(kind::OBJECT);

/// The kinds an ability on the stack reads from its source ([`Row::on_stack`]).
pub const ON_STACK: Kinds = {
    let (mut rest, mut k, mut set): (&[Row], u8, Kinds) = (&ROWS, 1, 0);
    while let [r, tail @ ..] = rest {
        if r.on_stack {
            set |= one(k);
        }
        (rest, k) = (tail, k + 1);
    }
    set
};

/// The values one object keeps, at most one of each kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Marks([u16; ROWS.len()]);

impl Default for Marks {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Marks {
    /// No choice made: the source never chose, or its controller left before
    /// answering (CR 800.4a).
    pub const EMPTY: Self = Self([MARK_NONE; ROWS.len()]);

    /// The marks with the stored value `v` of kind `k`; the first one stays.
    #[must_use]
    pub fn with(mut self, k: u8, v: u16) -> Self {
        if let Some(r) = row(k)
            && let Some(at) = self.0.get_mut(usize::from(k) - 1)
            && *at == MARK_NONE
            && let Some(v) = r.ask.read(v)
        {
            *at = v;
        }
        self
    }

    /// The value of kind `k`.
    pub fn get(&self, k: u8) -> Option<u16> {
        let v = *self.0.get(usize::from(k).checked_sub(1)?)?;
        (v != MARK_NONE).then_some(v)
    }

    /// The chosen creature or land type's id, 0 for none.
    pub fn ty(&self) -> u16 {
        self.get(kind::TYPE).unwrap_or(0)
    }

    /// The chosen colour's index, `None` for none (0 is white, CR 105.1).
    pub fn col(&self) -> Option<u8> {
        self.get(kind::COLOUR).map(|v| v as u8)
    }

    /// The chosen player's seat, `None` for none.
    pub fn seat(&self) -> Option<u8> {
        self.get(kind::PLAYER).map(|v| v as u8)
    }

    /// The chosen card name's id, 0 for none.
    pub fn name(&self) -> u32 {
        self.get(kind::NAME).map_or(0, u32::from)
    }

    /// Whether an ability on the stack reads one of them from its source
    /// ([`ON_STACK`]).
    pub fn on_stack(&self) -> bool {
        (1..=ROWS.len() as u8).any(|k| ON_STACK & one(k) != 0 && self.get(k).is_some())
    }
}

/// The names a player may choose from ("choose a nonland card name", CR 201.4a): what the card
/// with the name must be by its own characteristics, whatever is in play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NameRule {
    /// Card types it must have, all of them.
    pub every: u16,
    /// Card types it must not have, none of them.
    pub none: u16,
    /// Whether a basic land card is left out (CR 205.4c).
    pub no_basic_land: bool,
}

impl NameRule {
    const fn of(every: u16, none: u16, no_basic_land: bool) -> Self {
        Self {
            every,
            none,
            no_basic_land,
        }
    }

    /// Whether it allows the name of a card with these card types that is `basic` or not.
    pub const fn allows(&self, types: u16, basic: bool) -> bool {
        types & self.every == self.every
            && types & self.none == 0
            && !(self.no_basic_land && basic && types & ty::LAND != 0)
    }

    /// The number a program stores for this rule: its place in [`NAME_RULES`].
    pub fn code(&self) -> Option<u8> {
        let at = NAME_RULES.iter().position(|r| r == self)?;
        u8::try_from(at).ok()
    }
}

/// Every rule a card's text gives for the name it has chosen, 0 for any name. A new one is a new
/// row at the end: a saved game holds the number.
pub const NAME_RULES: [NameRule; 9] = [
    NameRule::of(0, 0, false),
    NameRule::of(0, ty::LAND, false),
    NameRule::of(ty::CREATURE, 0, false),
    NameRule::of(0, 0, true),
    NameRule::of(ty::LAND, 0, false),
    NameRule::of(ty::LAND, 0, true),
    NameRule::of(ty::ARTIFACT, 0, false),
    NameRule::of(0, ty::ARTIFACT | ty::LAND, false),
    NameRule::of(0, ty::CREATURE | ty::LAND, false),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::choose::{name_choice, name_rule};

    /// Each rule has one number, and its choice immediate names it alone (CR 201.4a).
    #[test]
    fn each_name_rule_has_one_choice_immediate() {
        for (i, r) in NAME_RULES.iter().enumerate() {
            assert_eq!(r.code(), Some(i as u8), "row {i} twice");
            assert_eq!(name_rule(name_choice(i as u8)), Some(i as u8));
        }
        assert_eq!(name_rule(crate::op::CHOICE_TYPE), None);
        assert_eq!(name_rule(name_choice(NAME_RULES.len() as u8)), None);
        assert_eq!(name_rule(crate::op::OPTION_BASE), None);
    }

    /// CR 107.1: a range has one code, and a range that can't be told in one has none.
    #[test]
    fn a_number_range_has_one_code() {
        for (lo, hi) in [(0, 10), (1, 10), (0, 13), (6, 31)] {
            let c = number_code(lo, hi).expect("a code");
            assert!(c < LIFE);
            assert_eq!(numbers(c), (lo, hi));
        }
        for (lo, hi) in [(3, 3), (4, 2), (0, 32), (7, 31)] {
            assert_eq!(number_code(lo, hi), None);
        }
    }

    /// CR 201.4a: the words are read against the card's types; an artifact land is both.
    #[test]
    fn a_name_rule_reads_the_types_of_the_card() {
        let of = |every, none, basic| NameRule::of(every, none, basic);
        assert!(!of(0, ty::LAND, false).allows(ty::LAND | ty::ARTIFACT, false));
        assert!(of(ty::ARTIFACT, 0, false).allows(ty::LAND | ty::ARTIFACT, false));
        assert!(!of(0, 0, true).allows(ty::LAND, true));
        assert!(of(0, 0, true).allows(ty::LAND, false));
        assert!(!of(ty::LAND, 0, true).allows(ty::CREATURE, false));
    }
}
