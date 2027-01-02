//! `gx-core::payment::table`: the packed records of a payment. Types only.
//!
//! | Record | Size | Lives | Holds |
//! |---|---|---|---|
//! | [`Row`] | 10 B | in a [`Seat`] | one mana ability of one object, as one way to use it |
//! | [`Seat`] | 832 B | with the seat's cached supply | objects, rows, what rows pick, add and cost |
//! | [`State`] | 124 B | on the stack, one a position | what paying changes, and nothing else |
//! | [`Play`] | | on the stack, one a question | what is to be paid at the end ([`Board`] holds one with its table) |
//!
//! **Objects** are numbered 0 to 31 and stand for one bit in every set. An object is in the table
//! when a row or the play uses it for more than its plain mana: it is the source of a row, or a
//! cost can take it. Every other source is in [`Play::plain`], added up.
//!
//! **Closed and open.** A row, a tap or a leaving is closed when a [`State`] holds all that it
//! changes. All others are open: [`flag::OPEN`], [`Seat::tap_open`], [`Seat::go_open`]. An open step
//! says nothing about what comes of it; the rules code makes it ([`Real`]).
//!
//! **What a table is good for.** It holds until something moves that its key names. Taps, the pool
//! and life are no part of it: they are in the [`State`], so the taps of one payment reuse it.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::board::Board;
use super::search::{Ask, Move, Use};

/// Objects of a table.
pub const OBJS: usize = 32;
/// Rows of a table.
pub const ROWS: usize = 48;
/// Different pick sets of a table.
pub const PICKS: usize = 12;
/// Different yields of a table.
pub const YIELDS: usize = 12;
/// Different mana costs of a table's rows.
pub const FEES: usize = 4;
/// Counter cells of a [`State`].
pub const CELLS: usize = 26;
/// Kinds of plain mana of a [`Play`].
pub const PLAIN: usize = 24;
/// Parts of the play's own cost that take objects.
pub const OWN: usize = 4;

/// A set of objects, a bit each.
pub type Set = u32;

/// Where an object is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Zone {
    /// On the battlefield, controlled by the payer unless the part takes anybody's.
    #[default]
    Field,
    /// A card in the payer's hand.
    Hand,
    /// A card in the payer's graveyard.
    Yard,
}

/// What a cost does with an object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Goes {
    /// It stays. What is picked becomes tapped (CR 701.26a); the own source's `{T}` is
    /// [`flag::TAP`].
    #[default]
    Stays,
    /// Into its owner's graveyard: a sacrifice, a discard (CR 701.21a, 701.9a).
    Yard,
    /// Away, into exile or a library (CR 406.2).
    Away,
    /// Into its owner's hand.
    Hand,
}

impl Goes {
    /// From the two bits a [`Row`] keeps.
    pub const fn of(bits: u8) -> Self {
        match bits & 3 {
            0 => Self::Stays,
            1 => Self::Yard,
            2 => Self::Away,
            _ => Self::Hand,
        }
    }
}

/// Bits of [`Row::flags`].
pub mod flag {
    /// The cost has `{T}`: the source has to be untapped and becomes tapped.
    pub const TAP: u8 = 1 << 0;
    /// The row says only whose ability it is and what picks it has: the rules code makes the step.
    /// [`super::Row::add`] is then 0 and says nothing.
    pub const OPEN: u8 = 1 << 1;
    /// [`super::Row::life`] is taken or given by the effect and is no cost: it has not to be there
    /// (CR 119.4), and is lost all the same.
    pub const HURTS: u8 = 1 << 2;
    /// [`super::Row::uses`] is energy ([`super::State::energy`]); [`super::Row::cell`] is 0.
    pub const ENERGY: u8 = 1 << 3;
    /// Two bits from here: where the cost puts the source ([`super::Goes`]).
    pub const OWN: u32 = 4;
    /// Two bits from here: where the cost puts what is picked ([`super::Goes`]); where it picks nothing, one of
    /// [`far`].
    pub const PICKED: u32 = 6;
    /// What the effect does to the life of each other player, where a condition looks at that: the rules code
    /// makes the step ([`super::Row::far`]).
    pub mod far {
        /// Each gets 1.
        pub const GETS: u8 = 1 << super::PICKED;
        /// Each loses 1.
        pub const LOSES: u8 = 2 << super::PICKED;
        /// The bits.
        pub const BITS: u8 = 3 << super::PICKED;
    }
}

/// One way to use one mana ability of one object. An ability has more than one row where its uses
/// differ in more than the types of units a [`Yield`] can leave open; one that shares a row with the next
/// ability has no other. The rows of one object stand together, by ability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Row {
    /// The source.
    pub obj: u8,
    /// The ability's index on the source. Abilities next to each other that differ in the type of
    /// their one mana alone are one row: this is the first of them, for the lowest type of its
    /// [`Yield`]'s mask, and each next type is the next ability.
    pub ability: u8,
    /// The mana it adds: a place in [`Seat::add`], counted from 1; 0 for none.
    pub add: u8,
    /// The mana it costs: a place in [`Seat::fee`], counted from 1; 0 for none.
    pub fee: u8,
    /// What its cost picks: a place in [`Seat::pick`], counted from 1; 0 for nothing. The set has
    /// what fits; for "another" the source is left out.
    pub pick: u8,
    /// How many objects it picks, all different.
    pub n: u8,
    /// The life it costs; with [`flag::HURTS`] an `i8`: what its effect takes, below 0 what it gives
    /// ([`Self::takes`]).
    pub life: u8,
    /// The cell that limits it: a place in [`State::left`], counted from 1; 0 for none. Counters of
    /// one kind on one object, or the uses left of an ability with a limit (CR 602.5b). Rows that
    /// draw on the same thing have the same cell.
    pub cell: u8,
    /// How much one use takes from the cell, or how much energy ([`flag::ENERGY`]).
    pub uses: u8,
    /// [`flag`].
    pub flags: u8,
}

impl Row {
    /// Whether it has the bit `f`.
    pub const fn has(&self, f: u8) -> bool {
        self.flags & f != 0
    }

    /// The life that one use takes from the payer; below 0 what it gives.
    pub const fn takes(&self) -> i32 {
        if self.has(flag::HURTS) {
            self.life as i8 as i32
        } else {
            self.life as i32
        }
    }

    /// Whether it changes one thing that a [`State`] does not hold, the life of others ([`flag::far`]). All else
    /// that the row says holds.
    pub const fn far(&self) -> bool {
        self.pick == 0 && self.flags & flag::far::BITS != 0
    }

    /// [`Self::flags`] without that.
    pub const fn near_flags(&self) -> u8 {
        if self.far() {
            self.flags & !flag::far::BITS
        } else {
            self.flags
        }
    }

    /// Where its cost puts its source.
    pub const fn own(&self) -> Goes {
        Goes::of(self.flags >> flag::OWN)
    }

    /// Where its cost puts what it picks.
    pub const fn picked(&self) -> Goes {
        Goes::of(self.flags >> flag::PICKED)
    }

    /// The objects that it taps where its cost picks `picks`, its source among them.
    pub const fn taps(&self, picks: Set) -> Set {
        let own = if self.has(flag::TAP) {
            super::step::bit(self.obj)
        } else {
            0
        };
        own | if matches!(self.picked(), Goes::Stays) {
            picks
        } else {
            0
        }
    }

    /// Whether `{T}` is its whole cost, so that whoever plays by hand can use it at any time
    /// (a payment of taps only uses no other row).
    pub const fn only_taps(&self) -> bool {
        self.has(flag::TAP)
            && self.fee | self.pick | self.uses == 0
            && matches!(self.own(), Goes::Stays)
            && (self.life == 0 || self.has(flag::HURTS))
    }
}

/// How the units of [`Yield::mask`] are chosen: its two high bits.
pub mod how {
    /// Each of the units on its own.
    pub const EACH: u8 = 0;
    /// All of one type.
    pub const SAME: u8 = 1 << 6;
    /// All of different types.
    pub const DIFFERENT: u8 = 2 << 6;
    /// No mana: a way to help pay the total (CR 702.51a, 702.126a). One unit pays one generic pip or
    /// one pip of a type in the mask, is never in the pool and pays no fee.
    pub const HELP: u8 = 3 << 6;
    /// The [`super::Yield::key`] of such a way that only a part of the play's cost allows: it pays a
    /// generic pip, and all of them together no more than [`super::Play::most`] (CR 701.67b).
    pub const CAPPED: u16 = 1;
    /// The bits.
    pub const BITS: u8 = 3 << 6;
}

/// The mana one use adds: up to two fixed words and `n` units whose type is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Yield {
    /// Fixed mana words (`gx_state::event::mana`), 0 for none.
    pub words: [u32; 2],
    /// The key of the `n` units, their type left 0. Of a way to help: 0, or [`how::CAPPED`].
    pub key: u16,
    /// Bits 0 to 5: the types a unit can have (W, U, B, R, G, C); bits 6 and 7: [`how`].
    pub mask: u8,
    /// The units.
    pub n: u8,
}

/// The mana one use costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Fee {
    /// Its pips.
    pub pips: Pips,
    /// One more pip that any of these types pays (CR 107.4e); 0 for none.
    pub either: u8,
    /// 0.
    pub spare: u8,
}

/// The rows of one seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Seat {
    /// The stamp of what it was built from; 0 for never.
    pub key: u32,
    /// How many objects are in use.
    pub objs: u8,
    /// How many rows.
    pub rows: u8,
    /// How many pick sets.
    pub picks: u8,
    /// How many yields.
    pub yields: u8,
    /// How many fees.
    pub fees: u8,
    /// How many cells of [`State::left`].
    pub cells: u8,
    /// The seat.
    pub seat: u8,
    /// Not 0: something did not fit, and every question that needs a row has the answer "limit".
    pub full: u8,
    /// The [`Zone`] each pick set takes from. An object counts for it only while it is there.
    pub from: [u8; PICKS],
    /// The cells that hold the uses left of an ability with a limit (CR 602.5b), a bit each. These
    /// stay when the source leaves; the others hold counters, which go with it (CR 122.2).
    pub turns: u32,
    /// The slot of each object.
    pub slots: [u16; OBJS],
    /// The objects on the battlefield when the table was built. The rows of an object are those it
    /// has in the zone it was in then: one that moved has none.
    pub field: Set,
    /// Those in the payer's hand then.
    pub hand: Set,
    /// Those in the payer's graveyard then.
    pub yard: Set,
    /// The cards the payer owns: one that leaves is then in the payer's graveyard or hand. Any other
    /// object that leaves is in no zone of the [`State`].
    pub card: Set,
    /// The objects whose tapping does more than a [`State`] holds.
    pub tap_open: Set,
    /// The objects whose leaving does more than a [`State`] holds, of those that a row can make leave.
    pub go_open: Set,
    /// Whether an open row looks at the table as it is begun: then no object is like another, and none
    /// leaves for nothing.
    pub heeds: bool,
    /// The rows.
    pub row: [Row; ROWS],
    /// The objects each pick set may take. One in another zone than [`Self::from`] says is one that
    /// would fit there once a cost has put it there.
    pub pick: [Set; PICKS],
    /// The yields.
    pub add: [Yield; YIELDS],
    /// The fees.
    pub fee: [Fee; FEES],
}

/// What paying changes: a position of the search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct State {
    /// The objects that are tapped; of one that has left the battlefield, that an ability of it which
    /// can be begun before that is used up, or took it away itself ([`Seat::may`]).
    pub tapped: Set,
    /// The objects on the battlefield now. One that is in none of the three zones is gone.
    pub field: Set,
    /// Those in the payer's hand now.
    pub hand: Set,
    /// Those in the payer's graveyard now.
    pub yard: Set,
    /// The objects with an ability that can be begun before its source leaves, used since one that still can be
    /// paid for so had left: it was not begun before that ([`Seat::may`]).
    pub again: Set,
    /// The life the payer has to pay with: 0 at the start for one who cannot pay life. Below 0 when
    /// an effect took more ([`flag::HURTS`]).
    pub life: i32,
    /// The mana pool (`gx_state::event::mana` cells).
    pub pool: [u32; mana::CELLS],
    /// The units used so far of each kind of plain mana ([`Play::plain`]). Tapping a plain source
    /// early changes nothing else, so its unit is used where it is needed.
    pub spent: [u8; PLAIN],
    /// What is left in each cell ([`Row::cell`]); 255 for that or more.
    pub left: [u8; CELLS],
    /// The payer's energy counters.
    pub energy: u16,
}

/// Units of plain mana of one kind: what sources add of which nothing else is of interest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Plain {
    /// The key of the units, their type left 0.
    pub key: u16,
    /// The types each unit can have, on its own.
    pub mask: u8,
    /// How many units.
    pub n: u8,
}

/// One part of the play's own cost that takes objects. The source's `{T}` and its own leaving are
/// parts too, with a set of one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Own {
    /// What fits.
    pub set: Set,
    /// The zone it is taken from.
    pub from: Zone,
    /// How many, all different.
    pub n: u8,
    /// What becomes of them.
    pub goes: Goes,
}

/// A part of the play's own cost that takes any number of objects with enough of a number together: it taps
/// creatures by their power (CR 702.194a), or exiles cards of the graveyard by their mana value (CR 701.59a). Or one
/// that takes so many objects which go together, as with different names: each adds 1, and [`Self::with`] says which.
/// Or one that takes so many counters off permanents, which stay as they are: what a mana ability spends of those is
/// read from the position ([`Self::cell`]), at each end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sum {
    /// What fits.
    pub set: Set,
    /// The zone it is taken from.
    pub from: Zone,
    /// What becomes of it.
    pub goes: Goes,
    /// Whether it is tapped for it.
    pub taps: bool,
    /// The total that it asks for.
    pub need: u16,
    /// What each object adds to it; nothing for one below 0, which is left out (CR 107.1b).
    pub of: [u8; OBJS],
    /// The objects that can pay it beside each: all of them for a total.
    pub with: [Set; OBJS],
    /// The cell ([`State::left`]) with more that each object adds, counted from 1; 0 for none.
    pub cell: [u8; OBJS],
}

impl Own {
    /// A part that nothing pays, whatever step is made, an open one too: the play is not paid for.
    pub const NEVER: Self = Self {
        set: 0,
        from: Zone::Field,
        n: u8::MAX,
        goes: Goes::Stays,
    };

    /// Whether it takes cards out of the graveyard.
    pub const fn digs(&self) -> bool {
        !matches!(self.goes, Goes::Stays) && matches!(self.from, Zone::Yard)
    }

    /// The cards that it can put into the graveyard.
    pub const fn puts(&self, seat: &Seat) -> Set {
        if matches!(self.goes, Goes::Yard) && !matches!(self.from, Zone::Yard) {
            self.set & seat.card
        } else {
            0
        }
    }
}

impl Sum {
    /// Whether it takes cards out of the graveyard.
    pub const fn digs(&self) -> bool {
        matches!(self.from, Zone::Yard)
    }

    /// Whether it does nothing to an object but to take its counters: the object can pay for something else too.
    pub const fn spares(&self) -> bool {
        matches!(self.goes, Goes::Stays) && !self.taps
    }

    /// What can pay it in `s`.
    pub const fn there(&self, s: &State) -> Set {
        let there = self.set & s.there(self.from);
        if self.taps { there & !s.tapped } else { there }
    }

    /// Whether the objects `x` and `y` can pay it beside the same others.
    pub fn alike(&self, x: usize, y: usize) -> bool {
        let with = |x: usize| self.with.get(x).copied().unwrap_or(0);
        (with(x) ^ with(y)) & !(1 << x | 1 << y) == 0
    }

    /// Whether the objects `set`, which go together, pay it.
    pub fn pays(&self, set: Set) -> bool {
        let all = self.of.iter().enumerate();
        let sum: u32 = all.map(|(x, &n)| (set >> x & 1) * u32::from(n)).sum();
        sum >= self.need.into()
    }

    /// Whether what is there in `s` pays it, whatever else the mana takes: objects that go together have enough with
    /// what is left in their cells.
    pub fn met(&self, s: &State) -> bool {
        if !self.spares() {
            return self.pays(self.there(s));
        }
        let there = self.there(s);
        let of = |x: usize| {
            let cell = self.cell.get(x).map_or(0, |&c| usize::from(c));
            let left = cell.checked_sub(1).and_then(|c| s.left.get(c));
            let n = self.of.get(x).copied().unwrap_or(0);
            u32::from(n) + left.map_or(0, |&n| u32::from(n))
        };
        let beside = |x: usize| there & (self.with.get(x).copied().unwrap_or(0) | 1 << x);
        let all = |set: Set| (0..OBJS).filter(|y| set >> y & 1 != 0).map(of).sum::<u32>();
        let mut each = (0..OBJS).filter(|x| there >> x & 1 != 0);
        self.need == 0 || each.any(|x| all(beside(x)) >= self.need.into())
    }
}

/// Two parts of its own cost that pay for one thing: permanents, or cards of the graveyard (CR 701.61a,
/// 702.167a). Each part has the most it may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Split {
    /// The place of the part that takes permanents; the next one takes the cards.
    pub at: u8,
    /// One of the two pays it all: not some of each.
    pub either: bool,
    /// How many permanents pay it, in a question about one way to divide it; `None`: about all of them.
    pub field: Option<u8>,
}

/// Objects of which so many still have to be on the battlefield or in the hand once the mana is made: a part of the
/// play's own cost shows them, puts counters on them or untaps them (CR 701.4a, 701.68a, 701.26b).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Near {
    /// Those that it can pick as they are.
    pub now: Set,
    /// Those that it can pick once they are tapped.
    pub tapped: Set,
    /// How many it picks.
    pub n: u8,
}

impl Near {
    /// Whether enough of them are there in `s`, with those of `tapped` tapped.
    pub const fn met(&self, s: &State, tapped: Set) -> bool {
        let there = self.now & (s.field | s.hand) | self.tapped & tapped & s.field;
        there.count_ones() >= self.n as u32
    }
}

/// What is to be paid at the end: after every mana ability (CR 601.2g, 601.2h), in any order.
#[derive(Clone, Copy, Debug)]
pub struct Play<'a> {
    /// The locked mana total (CR 601.2f).
    pub total: Pips,
    /// The restricted mana the total admits (CR 106.6).
    pub admit: u128,
    /// The restricted mana each fee of the table admits.
    pub fees: [u128; FEES],
    /// The plain mana.
    pub plain: &'a [Plain],
    /// The life its own cost takes (CR 119.4).
    pub life: u16,
    /// The energy its own cost takes.
    pub energy: u16,
    /// What its own cost takes. No object pays for two parts, but one can be tapped for a part and
    /// given up for another.
    pub own: &'a [Own],
    /// Its part that asks for a total, if there is one.
    pub sum: Option<&'a Sum>,
    /// Its part that does something to objects which stay where they are, if there is one.
    pub near: Option<Near>,
    /// Those of its parts that can be divided, if there are any.
    pub split: Option<Split>,
    /// Cards that each pay one generic pip if they are in the graveyard then (CR 702.66a).
    pub delve: Set,
    /// Whether it still has delve after the other parts of its cost, which can take what gives it delve (CR 601.2h).
    pub late: bool,
    /// The rows that may help it ([`how::HELP`]), a bit each: a seat's table can have rows for a
    /// play with convoke that help no other (CR 702.51a).
    pub help: u64,
    /// The most generic pips that rows with [`how::CAPPED`] pay together; the largest number where
    /// nothing limits them.
    pub most: u8,
    /// Objects of the battlefield that still have to be there: its own cost does something to them
    /// that takes them nowhere (CR 118.3), as the tap of its source.
    pub keep: Set,
}

/// Whether a card that one part of the play's own cost puts into the graveyard can pay for something else of it
/// after that (CR 601.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feeds {
    /// None can.
    None,
    /// One for another part: the places of the two.
    One(usize, usize),
    /// One for generic pips (CR 702.66a): its place.
    Delve(usize),
    /// In more ways than the search holds: without them, that nothing pays is not known.
    More,
}

impl Play<'_> {
    /// Whether only delve takes cards of the graveyard, and there is room for one more part.
    fn delve_alone(&self) -> bool {
        self.sum.is_none() && !self.own.iter().any(Own::digs) && self.own.len() < OWN
    }

    /// What its own parts leave for one another in `seat`.
    pub fn feeds(&self, seat: &Seat) -> Feeds {
        if self.own.is_empty() {
            return Feeds::None;
        }
        let mut out = Feeds::None;
        let sum = self.sum.filter(|p| p.digs());
        let untold = if sum.is_some() || self.own.iter().any(Own::digs) {
            // What such a card is there is for the rules code to say.
            seat.go_open
        } else {
            0
        };
        let more = sum.map_or(0, |p| p.set) | untold;
        for (i, set) in self.own.iter().map(|p| p.puts(seat)).enumerate() {
            if set & more != 0 {
                return Feeds::More;
            }
            let digs = |q: &(usize, &Own)| q.1.digs() && q.1.set & set != 0;
            let digs = self.own.iter().enumerate().filter(digs);
            let digs = digs.map(|(j, _)| (self.own.len() < OWN).then_some(Feeds::One(i, j)));
            let delve = set & self.delve != 0 && self.late && !delves_first();
            let delve = delve.then(|| self.delve_alone().then_some(Feeds::Delve(i)));
            for way in digs.chain(delve) {
                out = match (out, way) {
                    (Feeds::None, Some(way)) => way,
                    _ => return Feeds::More,
                };
            }
        }
        out
    }
}

/// Engine point (CR 601.2h, 702.66a): wrong, delve exiles its cards before the other parts are paid.
fn delves_first() -> bool {
    gx_state::mutant::on("delve-before-the-other-costs")
}

/// What became of a step that the rules code was to make ([`Real::make`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// It was made, and the board after it is told.
    Yes,
    /// It cannot be made in this way; in the next one perhaps.
    Fails,
    /// There is no such way, nor any after it.
    NoWay,
    /// Nobody may look at what comes of it (CR 734.1), or there is no room to tell.
    Unseen,
}

/// What the plain mana that is not made yet can be to an open step ([`Real::last`]).
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// How many kinds of [`Play::plain`] have sources, which are still to be tapped, on the boards before and
    /// after it. Those after them are in the pool, their type open.
    pub sources: [usize; 2],
    /// Whether it does the same whatever mana is made and whatever is tapped, where no tap is open.
    pub fixed: bool,
}

impl Step {
    /// All of it may be still to make, and may matter.
    pub const UNKNOWN: Self = Self {
        sources: [PLAIN; 2],
        fixed: false,
    };
}

/// The rules code, for the steps that records do not hold.
pub trait Real {
    /// Makes `steps` on the real board of the question `from`: those since the last call that is not
    /// taken back, the last of them open. `uses` says what mana pays their fees, and which plain
    /// sources are tapped for it. What the open step asks besides that is answered in the `way`-th
    /// way, counted from 0. `to` is then what is there: a new table, its objects numbered anew, the
    /// real pool, and the units of `steps` whose type nothing settled as plain mana beside it. Of the abilities
    /// under way the first `owe` still are, and have there the rows that `from` has for them. Uses at
    /// [`Use::FLOAT`] pay for nothing: these units are made just before the open step, and one of a
    /// source with several types is such a unit whose type is open, whatever type its word names.
    /// Objects that `to` has in [`Seat::field`] and not in [`State::field`] are those that left on the way,
    /// whose abilities can have been begun before that ([`Board::begun_before`]).
    /// Only after [`Made::Yes`] there is something to take back.
    fn make(
        &mut self,
        from: &Ask,
        path: (&[Move], &[Use]),
        way: u16,
        owe: u8,
        to: &mut Board,
    ) -> Made;
    /// Takes back what the last call of [`Self::make`] did that is not taken back.
    fn back(&mut self);
    /// A name for the game as it is after a [`Self::make`] that said [`Made::Yes`], with all that the board does
    /// not say: two games of one name and one board go on alike. 0: it has none, and nothing is remembered of it.
    fn mark(&mut self) -> u64 {
        0
    }
    /// What is known of the last step made, which is taken back.
    fn last(&self) -> Step {
        Step::UNKNOWN
    }
}

const _: () = {
    assert!(size_of::<Row>() == 10 && size_of::<Yield>() == 12 && size_of::<Fee>() == 10);
    assert!(size_of::<Seat>() == 832 && size_of::<State>() == 124);
    // A set has a bit for each object, and [`Seat::turns`] one for each cell; a row counts its places from 1.
    assert!(
        OBJS == Set::BITS as usize
            && CELLS <= 32
            && ROWS < 255
            && PICKS < 255
            && YIELDS < 255
            && FEES < 255
    );
};

impl Seat {
    /// A table with nothing in it.
    pub const NONE: Self = Self {
        key: 0,
        objs: 0,
        rows: 0,
        picks: 0,
        yields: 0,
        fees: 0,
        cells: 0,
        seat: 0,
        full: 0,
        from: [0; PICKS],
        turns: 0,
        slots: [0; OBJS],
        field: 0,
        hand: 0,
        yard: 0,
        card: 0,
        tap_open: 0,
        go_open: 0,
        heeds: false,
        row: [Row {
            obj: 0,
            ability: 0,
            add: 0,
            fee: 0,
            pick: 0,
            n: 0,
            life: 0,
            cell: 0,
            uses: 0,
            flags: 0,
        }; ROWS],
        pick: [0; PICKS],
        add: [Yield {
            words: [0; 2],
            key: 0,
            mask: 0,
            n: 0,
        }; YIELDS],
        fee: [Fee {
            pips: [0; 8],
            either: 0,
            spare: 0,
        }; FEES],
    };

    /// Its rows.
    pub fn rows(&self) -> &[Row] {
        self.row.get(..usize::from(self.rows)).unwrap_or(&[])
    }

    /// The mana row `r` adds, if any.
    pub fn adds(&self, r: &Row) -> Option<&Yield> {
        self.add.get(usize::from(r.add).checked_sub(1)?)
    }

    /// The place of `y` among what rows add ([`Row::add`]), a new one if no row adds it yet; `None` where
    /// there is no room.
    pub fn yields_at(&mut self, y: &Yield) -> Option<u8> {
        let n = usize::from(self.yields);
        let held = self.add.iter().take(n).position(|a| a == y);
        let at = held.unwrap_or(n);
        *self.add.get_mut(at)? = *y;
        self.yields = self.yields.max(at as u8 + 1);
        Some(at as u8 + 1)
    }

    /// The mana row `r` costs, if any.
    pub fn costs(&self, r: &Row) -> Option<&Fee> {
        self.fee.get(usize::from(r.fee).checked_sub(1)?)
    }
}
