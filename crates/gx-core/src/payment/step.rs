//! `gx-core::payment::step`: what one step of a payment needs and changes, on the packed records
//! ([`super::table`]). The mana is the caller's: which units pay a fee and which types are chosen is
//! the search's question.
//!
//! Whatever this says about a closed step is what the rules code does with it: every board of the
//! checks compares the two (`control::activate::rows`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::event::mana;

use super::table::{Goes, Row, Seat, Set, State, Zone, flag};

/// The bit of object `obj`.
pub const fn bit(obj: u8) -> Set {
    1 << (obj & 31)
}

/// `set` where `on`, else nothing.
const fn when(on: bool, set: Set) -> Set {
    if on { set } else { 0 }
}

/// Whether a step can be made, but for its mana cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    /// It can't.
    No,
    /// It can.
    Yes,
    /// The records do not tell.
    Unsure,
}

impl State {
    /// The objects in zone `z` now.
    pub const fn there(&self, z: Zone) -> Set {
        match z {
            Zone::Field => self.field,
            Zone::Hand => self.hand,
            Zone::Yard => self.yard,
        }
    }

    /// Adds the mana word `w` to the pool; `false` when no cell is left for its key.
    #[must_use]
    pub fn add(&mut self, w: u32) -> bool {
        if mana::count(w) == 0 {
            return true;
        }
        let mine = |c: &u32| mana::count(*c) != 0 && mana::key_of(*c) == mana::key_of(w);
        let free = |c: &u32| mana::count(*c) == 0;
        let at = self.pool.iter().position(mine);
        let at = at.or_else(|| self.pool.iter().position(free));
        let Some(c) = at.and_then(|i| self.pool.get_mut(i)) else {
            return false;
        };
        let n = mana::count(*c).saturating_add(mana::count(w));
        *c = u32::from(mana::key_of(w)) | u32::from(n) << 16;
        true
    }
}

impl Seat {
    /// The objects that still are what they were when the table was built: only they have rows.
    pub const fn same(&self, s: &State) -> Set {
        self.field & s.field | self.hand & s.hand | self.yard & s.yard
    }

    /// What the cost of `r` can pick now.
    pub fn can_pick(&self, r: &Row, s: &State) -> Set {
        let Some(i) = usize::from(r.pick).checked_sub(1) else {
            return 0;
        };
        let from = match self.from.get(i) {
            Some(1) => Zone::Hand,
            Some(2) => Zone::Yard,
            _ => Zone::Field,
        };
        let set = self.pick.get(i).copied().unwrap_or(0) & s.there(from);
        // A cost that taps takes untapped ones, and an object is tapped, or leaves, only once.
        match r.picked() {
            Goes::Stays => set & !s.tapped & !when(r.has(flag::TAP), bit(r.obj)),
            _ => set & !when(!matches!(r.own(), Goes::Stays), bit(r.obj)),
        }
    }

    /// Whether `r` can be used now but for its mana cost.
    pub fn can(&self, r: &Row, s: &State) -> bool {
        self.same(s) & bit(r.obj) != 0 && self.has(r, s)
    }

    /// Whether `r` can be used at this place of a payment but for its mana cost: now, or begun before
    /// its source left and paid for now. An ability with a mana cost is on its own once it is activated
    /// (CR 113.7a), and all that is done since can be done while its cost is paid (CR 602.2b, 605.3a);
    /// only a cost that needs the source itself is not paid without it. `first`: the battlefield when
    /// the payment began, for what was not there then was not begun either (CR 113.6).
    ///
    /// Such an ability is used once more, for it is not begun again before it has resolved (CR 605.3c),
    /// and not at all if a use of it, by whichever row, took its source away: [`Self::make`] marks its
    /// source in [`State::tapped`]. Of two such abilities the one paid for last was begun first, before either
    /// source left: it was not used since ([`State::again`]). No record says whether a row out of the
    /// records has a mana cost at all. A limit on its uses stays (CR 602.5b); counters left with the source (CR 122.2).
    pub fn may(&self, r: &Row, s: &State, first: Set) -> May {
        if !self.has(r, s) {
            May::No
        } else if self.same(s) & bit(r.obj) != 0 {
            May::Yes
        } else {
            self.late(r, s, first)
        }
    }

    /// [`Self::may`] for a source that has left, whatever else `r` needs.
    pub fn late(&self, r: &Row, s: &State, first: Set) -> May {
        let own = bit(r.obj);
        if !self.begun(r) || first & own == 0 {
            return May::No;
        }
        let used = s.tapped & first & !s.field;
        let mut mine = self.rows().iter().filter(|o| o.obj == r.obj);
        let mut alone = || mine.all(|o| !self.begun(o) || o.ability == r.ability);
        // Engine point (CR 605.3c): wrong, nobody knows which of two abilities was begun first.
        let order = !gx_state::mutant::on("mana-abilities-begun-in-any-order");
        let again = s.again & own != 0;
        if used & own != 0 {
            return if alone() { May::No } else { May::Unsure };
        }
        if r.fee != 0 && (used == 0 || !again && order) {
            return May::Yes;
        }
        // The only other one had left before this one was used again, and was paid for after it left.
        if again && order && used == self.early(s) & !own && used.is_power_of_two() && alone() {
            return May::No;
        }
        May::Unsure
    }

    /// The objects that have left and have an ability that can be begun before that.
    fn early(&self, s: &State) -> Set {
        let left = self.field & !s.field;
        if left == 0 {
            return 0;
        }
        let rows = self.rows().iter().filter(|r| self.begun(r));
        rows.fold(0, |set, r| set | bit(r.obj)) & left
    }

    /// Whether `r` can be begun and be paid for after its source has left, as far as the records tell.
    pub const fn begun(&self, r: &Row) -> bool {
        self.field & bit(r.obj) != 0
            && (r.fee != 0 || r.has(flag::OPEN))
            && !r.has(flag::TAP)
            && matches!(r.own(), Goes::Stays)
            && !self.counters(r)
    }

    /// Whether `r` takes counters from its source.
    pub const fn counters(&self, r: &Row) -> bool {
        r.cell != 0 && !r.has(flag::ENERGY) && self.turns >> ((r.cell - 1) & 31) & 1 == 0
    }

    /// Whether the ability of `r` can be begun so by one of its rows.
    fn begins(&self, r: &Row) -> bool {
        let mut mine = self.rows().iter().filter(|o| o.obj == r.obj);
        mine.any(|o| o.ability == r.ability && self.begun(o))
    }

    /// Whether there is all that `r` needs besides its source and its mana cost.
    fn has(&self, r: &Row, s: &State) -> bool {
        let cell = usize::from(r.cell).checked_sub(1);
        let left = match cell {
            _ if r.has(flag::ENERGY) => s.energy,
            Some(i) => s.left.get(i).copied().unwrap_or(0).into(),
            None => u16::MAX,
        };
        !(r.has(flag::TAP) && s.tapped & bit(r.obj) != 0)
            && (r.has(flag::HURTS) || r.life == 0 || i32::from(r.life) <= s.life)
            && u16::from(r.uses) <= left
            && self.can_pick(r, s).count_ones() >= u32::from(r.n)
    }

    /// Whether the rules code has to make this step: its row is open, or a tap or a leaving in it is, or what it
    /// does to others.
    pub fn open(&self, r: &Row, picks: Set) -> bool {
        let own = bit(r.obj);
        let stays = |g: Goes| matches!(g, Goes::Stays);
        let taps = r.taps(picks);
        let goes = when(!stays(r.own()), own) | when(!stays(r.picked()), picks);
        r.has(flag::OPEN) || r.far() || self.tap_open & taps != 0 || self.go_open & goes != 0
    }

    /// Makes the step in `s`, but for its mana: one that [`Self::may`] allows, with `picks` of
    /// [`Self::can_pick`], and that is not [`Self::open`].
    pub fn make(&self, r: &Row, picks: Set, s: &mut State) {
        let own = bit(r.obj);
        // One whose source had left is not begun again before that, nor is one that takes it away itself.
        let late = self.field & own & !s.field;
        let gives = when(!matches!(r.own(), Goes::Stays), own)
            | when(!matches!(r.picked(), Goes::Stays), picks & own);
        let gives = self.field & s.field & gives;
        let used =
            when(late != 0 && self.begun(r), late) | when(gives != 0 && self.begins(r), gives);
        s.tapped |= when(r.has(flag::TAP), own);
        s.life = s.life.saturating_sub(r.takes());
        let cell = usize::from(r.cell).checked_sub(1);
        if r.has(flag::ENERGY) {
            s.energy = s.energy.saturating_sub(r.uses.into());
        } else if let Some(c) = cell.and_then(|i| s.left.get_mut(i))
            && *c != u8::MAX
        {
            *c = c.saturating_sub(r.uses);
        }
        self.goes(r.own(), own, s);
        match r.picked() {
            // One that is tapped and gives itself up too is gone, and that says nothing of its abilities.
            Goes::Stays => s.tapped |= picks & !gives,
            to => self.goes(to, picks, s),
        }
        s.tapped |= used;
        // What is used while another waits to be paid for was not begun before that one's source left.
        let waits = self.field & !s.field & !s.tapped != 0 && self.early(s) & !s.tapped != 0;
        s.again = match waits {
            true => s.again | when(late == 0 && self.begins(r), own),
            false => 0,
        };
    }

    /// Moves `set`: a card the payer owns is then where `to` says, any other object in no zone.
    pub fn goes(&self, to: Goes, set: Set, s: &mut State) {
        if matches!(to, Goes::Stays) {
            return;
        }
        // What moved is another object: nothing about the old one holds (CR 400.7).
        s.tapped &= !(set & s.field);
        (s.field, s.hand, s.yard) = (s.field & !set, s.hand & !set, s.yard & !set);
        match to {
            Goes::Yard => s.yard |= set & self.card,
            Goes::Hand => s.hand |= set & self.card,
            _ => {}
        }
    }
}
