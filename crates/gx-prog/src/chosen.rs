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
    /// A creature type (CR 205.3m): its subtype id.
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
}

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
    /// How many options it lists, numbered from 0; `None` for subtype ids,
    /// which the program numbers.
    pub const fn options(self) -> Option<u16> {
        match self {
            Question::Subtype(_) => None,
            Question::Colour => Some(COLOURS as u16),
            Question::Option(n) => Some(n as u16),
            Question::Seat => Some(SEATS as u16),
        }
    }

    /// The value the stored `v` is; `None` when no choice was made.
    pub const fn read(self, v: u16) -> Option<u16> {
        let made = match self.options() {
            Some(n) => v < n,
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
pub const ROWS: [Row; 5] = [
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
];

/// The row of kind `k`; `None` for [`kind::NONE`] and a number past the last.
pub const fn row(k: u8) -> Option<Row> {
    let (mut rest, mut i): (&[Row], u8) = (&ROWS, 1);
    while let [r, tail @ ..] = rest {
        if i == k {
            return Some(*r);
        }
        (rest, i) = (tail, i + 1);
    }
    None
}

/// The link id of kind `k`, for a constant: fails to compile for no kind.
pub const fn link(k: u8) -> u16 {
    let r = row(k);
    assert!(r.is_some(), "no kind of chosen value");
    match r {
        Some(r) => r.link,
        None => 0,
    }
}

/// The kind kept under link id `link`, if it is one of the table's.
#[inline]
pub const fn of_link(link: u16) -> Option<u8> {
    let (mut rest, mut k): (&[Row], u8) = (&ROWS, 1);
    while let [r, tail @ ..] = rest {
        if r.link == link {
            return Some(k);
        }
        (rest, k) = (tail, k + 1);
    }
    None
}

/// A set of kinds, bit `k` for kind `k` ([`one`]): what a reader wants of an
/// object, so a walk over the link rows stops once it has them.
pub type Kinds = u8;

/// The set of kind `k` alone.
pub const fn one(k: u8) -> Kinds {
    1 << k
}

/// The kinds a filter's atoms compare an object with.
pub const FILTER: Kinds = one(kind::TYPE) | one(kind::COLOUR);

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

    /// The chosen creature type's id, 0 for none.
    pub fn ty(&self) -> u16 {
        self.get(kind::TYPE).unwrap_or(0)
    }

    /// The chosen colour's index, `None` for none (0 is white, CR 105.1).
    pub fn col(&self) -> Option<u8> {
        self.get(kind::COLOUR).map(|v| v as u8)
    }

    /// Whether an ability on the stack reads one of them from its source
    /// ([`ON_STACK`]).
    pub fn on_stack(&self) -> bool {
        (1..=ROWS.len() as u8).any(|k| ON_STACK & one(k) != 0 && self.get(k).is_some())
    }
}
