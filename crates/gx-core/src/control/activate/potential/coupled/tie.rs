//! `gx-core::control::activate::potential::coupled::tie`: the coupled mana
//! abilities of one source that share its `{T}` (CR 605.3a, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A source may have several coupled `{T}` abilities of different costs (one
//! generic for one colour, two generic for another): it activates any one of
//! them, never two, as one `{T}` pays one ability. `push_groups` holds each
//! such ability of a source ([`Held`]) and pushes them together: alone, as an
//! entry like any other; several, as entries of one tap group
//! (`mana::coupled::Coupled::tie`), so the search takes one use of each of them
//! when it activates one, and the source's other abilities stay counted. A
//! source's later abilities are the first a full supply gives up, and each
//! doubles the search's steps (`mana::coupled`), so a board without one
//! searches as before.

use gx_prog::spell::Pips;

use crate::mana::coupled::TIE_EXTRA;
use crate::mana::{COUPLED, COUPLED_WORDS, Coupled};

/// One coupled entry: its cost and hybrid half, words, forfeited words and
/// uses, and the classes its source admits (`Coupled::push_for`).
pub(super) type Entry = ((Pips, u8), [u32; COUPLED_WORDS], ([u32; 2], u8), u128);

/// Pushes `e` into `c` in the tap group `tie` (0: none); false when full.
fn push(c: &mut Coupled, (ch, words, forfeits, pays): Entry, tie: u8) -> bool {
    c.push_tied(ch, words, forfeits, (pays, tie))
}

/// The coupled `{T}` abilities of one source read so far.
#[derive(Default)]
pub(super) struct Held {
    at: [Option<Entry>; COUPLED],
    len: usize,
}

impl Held {
    /// Holds `e` when its ability taps the source (`tap`), else pushes it into
    /// `c` at once; false when there is no room.
    pub(super) fn add(&mut self, c: &mut Coupled, tap: bool, e: Entry) -> bool {
        if tap { self.hold(e) } else { push(c, e, 0) }
    }

    /// Holds `e` until the source's last ability is read; false when full.
    fn hold(&mut self, e: Entry) -> bool {
        // Engine point (CR 605.3a): only the source's first `{T}` ability is
        // counted, so a cast only another of them pays is not listed.
        if self.len > 0 && gx_state::mutant::on("coupled-tap-groups-first-only") {
            return true;
        }
        let Some(slot) = self.at.get_mut(self.len) else {
            return false;
        };
        (*slot, self.len) = (Some(e), self.len + 1);
        true
    }

    /// Pushes the held abilities into `c`, several as one tap group: a tag of
    /// their costs and words, so the abilities of sources of one shape merge,
    /// all but the first marked [`TIE_EXTRA`]. Returns how many did not fit.
    pub(super) fn push(&self, c: &mut Coupled) -> u32 {
        let held = || self.at.iter().take(self.len).flatten();
        let mix = |h: u32, e: &Entry| {
            let ((cost, half), [w0, w1]) = (e.0, e.1);
            let cost = cost
                .iter()
                .fold(u32::from(half), |m, &p| m << 3 ^ u32::from(p));
            (h ^ cost ^ w0 ^ w1.rotate_left(7)).wrapping_mul(0x9E37_79B1)
        };
        // Engine point (CR 605.3a): the abilities are counted as if each had a
        // `{T}` of its own, so one source pays two of them.
        let tie = if self.len < 2 || gx_state::mutant::on("coupled-tap-groups-untied") {
            0
        } else {
            (held().fold(0, mix) >> 24) as u8 % 127 + 1
        };
        // All but the first are `TIE_EXTRA`: a full supply gives them up first.
        let extra = |i: usize| if i > 0 && tie != 0 { TIE_EXTRA } else { 0 };
        let pushed = held().enumerate().map(|(i, &e)| push(c, e, tie | extra(i)));
        pushed.map(|ok| u32::from(!ok)).sum()
    }
}
