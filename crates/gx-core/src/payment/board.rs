//! `gx-core::payment::board`: a question with everything it borrows, for whoever fills one from a
//! game or gets a new one after a step that the records do not hold ([`super::table::Real`]).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::table::{
    CELLS, FEES, OWN, Own, PLAIN, Plain, Play, ROWS, Row, Seat, Set, Split, State, Zone,
};
use crate::payment::table::Goes;

/// The rows of a seat, its position and a play: [`super::search::Ask`] with nothing borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    /// The rows.
    pub seat: Seat,
    /// The position.
    pub state: State,
    /// [`Play::total`].
    pub total: Pips,
    /// [`Play::admit`].
    pub admit: u128,
    /// [`Play::fees`].
    pub fees: [u128; FEES],
    /// [`Play::plain`]; the first [`Self::plains`] count.
    pub plain: [Plain; PLAIN],
    /// How many kinds of plain mana.
    pub plains: u8,
    /// [`Play::life`].
    pub life: u16,
    /// [`Play::energy`].
    pub energy: u16,
    /// [`Play::own`]; the first [`Self::owns`] count.
    pub own: [Own; OWN],
    /// How many parts of its own cost.
    pub owns: u8,
    /// [`Play::split`].
    pub split: Option<Split>,
    /// [`Play::delve`].
    pub delve: Set,
    /// [`Play::help`].
    pub help: u64,
    /// [`Play::keep`].
    pub keep: Set,
    /// The rows of what is still to be paid for a mana ability under way, a bit each: one of them is used
    /// next, and once.
    pub rest: u64,
    /// Whether the way of the play's card to the stack could change what is here (CR 601.2a): the seat
    /// was read with the card there, though it is not there yet.
    pub moved: bool,
}

impl Board {
    /// Nothing to pay and nothing there.
    pub const NONE: Self = Self {
        seat: Seat::NONE,
        state: State {
            tapped: 0,
            field: 0,
            hand: 0,
            yard: 0,
            life: 0,
            pool: [0; mana::CELLS],
            spent: [0; PLAIN],
            left: [0; CELLS],
            energy: 0,
        },
        total: [0; 8],
        admit: 0,
        fees: [0; FEES],
        plain: [Plain {
            key: 0,
            mask: 0,
            n: 0,
        }; PLAIN],
        plains: 0,
        life: 0,
        energy: 0,
        own: [Own {
            set: 0,
            from: Zone::Field,
            n: 0,
            goes: Goes::Stays,
        }; OWN],
        owns: 0,
        split: None,
        delve: 0,
        help: 0,
        keep: 0,
        rest: 0,
        moved: false,
    };

    /// Leaves out the rows that `keep` says no to.
    pub fn keep_rows(&mut self, mut keep: impl FnMut(&Row) -> bool) {
        let (all, help, rest) = (self.seat.row, self.help, self.rest);
        (self.seat.row, self.help, self.rest) = ([Row::default(); ROWS], 0, 0);
        let rows = all.iter().take(usize::from(self.seat.rows)).enumerate();
        let mut to = self.seat.row.iter_mut().enumerate();
        self.seat.rows = 0;
        for (i, r) in rows.filter(|(_, r)| keep(r)) {
            let Some((n, at)) = to.next() else {
                return;
            };
            *at = *r;
            self.help |= (help >> i & 1) << n;
            self.rest |= (rest >> i & 1) << n;
            self.seat.rows += 1;
        }
    }

    /// The play.
    pub fn play(&self) -> Play<'_> {
        Play {
            total: self.total,
            admit: self.admit,
            fees: self.fees,
            plain: self.plain.get(..self.plains.into()).unwrap_or(&[]),
            life: self.life,
            energy: self.energy,
            own: self.own.get(..self.owns.into()).unwrap_or(&[]),
            split: self.split,
            delve: self.delve,
            help: self.help,
            keep: self.keep,
        }
    }
}
