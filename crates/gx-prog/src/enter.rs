//! `gx-prog::enter`: how a face's permanent enters the battlefield (CR
//! 614.1c, 614.1d, 614.12), as the entering path reads it
//! (`gx_view::ce::part::Program::entry`).
//!
//! An [`Entry`] is the face's own entry modifiers: it enters tapped
//! ([`flags::TAPPED`]) and with up to two kinds of counters, each a fixed
//! amount or the X its spell was cast with ([`flags::X0`], [`flags::X1`];
//! CR 107.3m). A counter pair with amount 0 and no X flag is none. With
//! [`flags::TAPPED_IF`] it enters tapped when both [`Entry::conds`] hold
//! ("enters tapped unless you control ...", CR 614.1c, 614.12).

use crate::spell::Cond;

/// The bits of [`Entry::flags`].
pub mod flags {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u8 = 1;
    /// Counter pair 0's amount is the entering spell's X (CR 107.3m).
    pub const X0: u8 = 2;
    /// Counter pair 1's amount is the entering spell's X.
    pub const X1: u8 = 4;
    /// It enters tapped when both of the entry's conditions hold (CR
    /// 614.1c, 614.12), read as the permanent would enter.
    pub const TAPPED_IF: u8 = 8;
}

/// One face's entry: what its own replacement effects change as it enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// [`flags`] bits; 0 for none.
    pub flags: u8,
    /// Up to two (counter id, amount) pairs it enters with (CR 122.6);
    /// the amount is ignored when the pair's X flag is set.
    pub counters: [(u8, u8); 2],
    /// The two tests [`flags::TAPPED_IF`] reads, both of which must hold
    /// ([`Cond::NONE`] holds): "unless you control A or B" is "no A and no
    /// B". Both [`Cond::NONE`] when the flag is clear.
    pub conds: [Cond; 2],
}

impl Default for Entry {
    fn default() -> Self {
        Self::NONE
    }
}

impl Entry {
    /// Nothing changes as it enters.
    pub const NONE: Entry = Entry {
        flags: 0,
        counters: [(0, 0); 2],
        conds: [Cond::NONE; 2],
    };

    /// Whether anything changes as it enters.
    pub const fn any(&self) -> bool {
        let [(_, a), (_, b)] = self.counters;
        self.flags != 0 || a != 0 || b != 0
    }

    /// Counter pair `i`'s id and amount, `x` standing for the X flag's
    /// amount; `None` for an empty pair or `i` past 1.
    pub fn counter(&self, i: usize, x: u8) -> Option<(u8, u8)> {
        let (id, n) = *self.counters.get(i)?;
        let bit = if i == 0 { flags::X0 } else { flags::X1 };
        let n = if self.flags & bit != 0 { x } else { n };
        (n != 0).then_some((id, n))
    }
}
