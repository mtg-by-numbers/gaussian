//! `gx-core::payment::board`: a question with everything it borrows, for whoever fills one from a
//! game or gets a new one after a step that the records do not hold ([`super::table::Real`]).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::search::{Ask, Move};
use super::step::bit;
use super::table::{
    CELLS, FEES, Fee, Goes, Near, OBJS, OWN, Own, PLAIN, Plain, Play, ROWS, Row, Seat, Set, Split,
    State, Sum, Zone, flag,
};

/// The rows of a seat, its position and a play: [`super::search::Ask`] with nothing borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    /// [`Play::sum`].
    pub sum: Option<Sum>,
    /// [`Play::near`].
    pub near: Option<Near>,
    /// [`Play::split`].
    pub split: Option<Split>,
    /// [`Play::delve`].
    pub delve: Set,
    /// Whether delve can wait for the other parts.
    pub late: bool,
    /// [`Play::help`].
    pub help: u64,
    /// [`Play::most`].
    pub most: u8,
    /// [`Play::keep`].
    pub keep: Set,
    /// The rows of what is still to be paid for a mana ability under way, a bit each: one of them is used
    /// next, and once.
    pub rest: u64,
    /// The slot and the face of the card that the play still has to put on the stack (CR 601.2a).
    pub card: Option<(u16, u8)>,
}

/// The rows `set`, a bit each, once a row is put at place `at` ([`Board::put_row`]).
pub const fn shifted(set: u64, at: usize) -> u64 {
    let below = (1 << at) - 1;
    set & below | (set & !below) << 1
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
            again: 0,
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
        sum: None,
        near: None,
        split: None,
        delve: 0,
        late: false,
        help: 0,
        most: u8::MAX,
        keep: 0,
        rest: 0,
        card: None,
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

    /// Puts `r` at place `at` of the rows, and those from there on one further ([`shifted`]); `None` where
    /// there is no room.
    pub fn put_row(&mut self, at: usize, r: Row) -> Option<()> {
        let after = self.seat.row.get_mut(at..=usize::from(self.seat.rows))?;
        after.rotate_right(1);
        *after.first_mut()? = r;
        self.seat.rows += 1;
        (self.help, self.rest) = (shifted(self.help, at), shifted(self.rest, at));
        Some(())
    }

    /// Adds what can have been begun before its source left on the way `steps` from `from` to this board, and
    /// be paid for now ([`Seat::may`]): the source is in [`Seat::field`] and not in [`State::field`]. Nothing
    /// where one of them does not fit, or is not told: whether one was used says something of the others.
    pub fn begun_before(&mut self, from: &Ask, steps: &[Move]) {
        let mut s = *from.state;
        for m in steps {
            if let Some(r) = from.seat.row.get(usize::from(m.row)) {
                from.seat.make(r, m.picks, &mut s);
            }
        }
        let mut to = *self;
        if to.adds_begun(from, &s).is_some() {
            *self = to;
        }
    }

    /// [`Self::begun_before`] with `s`, what the way comes to in the records of `from`; `None` where not all
    /// is added.
    fn adds_begun(&mut self, from: &Ask, s: &State) -> Option<()> {
        // The new places, counted from 1.
        let (mut objs, mut cells) = ([0u8; OBJS], [0u8; CELLS]);
        let left = from.seat.field & !s.field;
        let begun = |r: &&Row| left & bit(r.obj) != 0 && from.seat.begun(r);
        for r in from.seat.rows().iter().filter(begun) {
            if r.pick != 0 || r.has(flag::OPEN) {
                return None;
            }
            let obj = objs.get_mut(usize::from(r.obj))?;
            if *obj == 0 {
                let new = self.seat.objs;
                *self.seat.slots.get_mut(usize::from(new))? =
                    *from.seat.slots.get(usize::from(r.obj))?;
                self.seat.objs += 1;
                self.seat.field |= bit(new);
                self.state.tapped |= Set::from(s.tapped & bit(r.obj) != 0) << new;
                *obj = new + 1;
            }
            let mut cell = 0;
            if let Some(c) = usize::from(r.cell).checked_sub(1) {
                let to = cells.get_mut(c)?;
                if *to == 0 {
                    let new = self.seat.cells;
                    *self.state.left.get_mut(usize::from(new))? = *s.left.get(c)?;
                    self.seat.turns |= 1 << new;
                    self.seat.cells += 1;
                    *to = new + 1;
                }
                cell = *to;
            }
            let add = match from.seat.adds(r) {
                Some(y) => self.seat.yields_at(y)?,
                None => 0,
            };
            let admits = from.play.fees.get(usize::from(r.fee).checked_sub(1)?)?;
            let fee = self.fee_at(from.seat.costs(r)?, *admits)?;
            *self.seat.row.get_mut(usize::from(self.seat.rows))? = Row {
                obj: *obj - 1,
                add,
                fee,
                cell,
                ..*r
            };
            self.seat.rows += 1;
        }
        // Which of them were used since, by what they are here.
        for x in (0..OBJS).filter(|x| s.again >> x & 1 != 0) {
            let slot = from.seat.slots.get(x)?;
            let mut here = self.seat.slots.iter().take(self.seat.objs.into());
            self.state.again |= here.position(|s| s == slot).map_or(0, |y| 1 << y);
        }
        Some(())
    }

    /// The place of `fee` that `admits` this restricted mana ([`Row::fee`]), a new one if no row costs it
    /// yet; `None` where there is no room.
    fn fee_at(&mut self, fee: &Fee, admits: u128) -> Option<u8> {
        let n = usize::from(self.seat.fees);
        let mut held = self.seat.fee.iter().zip(&self.fees).take(n);
        let at = held.position(|f| f == (fee, &admits)).unwrap_or(n);
        *self.seat.fee.get_mut(at)? = *fee;
        *self.fees.get_mut(at)? = admits;
        self.seat.fees = self.seat.fees.max(at as u8 + 1);
        Some(at as u8 + 1)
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
            sum: self.sum.as_ref(),
            near: self.near,
            split: self.split,
            delve: self.delve,
            late: self.late,
            help: self.help,
            most: self.most,
            keep: self.keep,
        }
    }
}
