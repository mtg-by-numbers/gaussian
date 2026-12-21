//! `gx-core::mana::coupled::tap`: a source's tap-pay unit and its coupled
//! mana ability share one `{T}` (CR 702.51a, 702.126a, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! An artifact that improvises (or a creature that convokes) and also has a
//! coupled mana ability (`{1}, {T}, sacrifice: add one mana`) is two things
//! one `{T}` can do. Its tap-pay unit is one `Multi` alternative; its entry
//! in [`Coupled`] forfeits that unit (a word with bits `24..32` set, see
//! [`super::tap_forfeit`]) when activated, so the source never both pays
//! the spell and makes the mana.
//! [`forfeit`] takes out what an activated entry gives up: that unit, or
//! the word its source's cost-free `{T}` ability made (CR 605.3a).

use gx_state::event::mana;

use super::{COUPLED, Coupled, REPEAT, RETURNED, TIE_EXTRA};
use crate::mana::{Supply, TYPE_BITS};

/// Runs `$f` on each of a [`Coupled`]'s parallel arrays.
macro_rules! for_each_field {
    ($c:expr, |$a:ident| $body:block) => {{
        let c = &mut *$c;
        {
            let $a = &mut c.cost;
            $body
        }
        {
            let $a = &mut c.words;
            $body
        }
        {
            let $a = &mut c.free;
            $body
        }
        {
            let $a = &mut c.helper;
            $body
        }
        {
            let $a = &mut c.count;
            $body
        }
        {
            let $a = &mut c.half;
            $body
        }
        {
            let $a = &mut c.pays;
            $body
        }
        {
            let $a = &mut c.uses;
            $body
        }
        {
            let $a = &mut c.tie;
            $body
        }
    }};
}

impl Coupled {
    /// Replaces, for each entry of `mine` (one source's abilities, each
    /// forfeiting a tap-pay word), one equal entry of `self` that forfeits
    /// nothing, so a source's `{T}` pays the ability or the spell's own cost
    /// (CR 702.126a, 605.3a). `false`, with `self` unspecified (callers work on
    /// a copy), when an entry has no equal one to replace or there is no room.
    pub(crate) fn swap_for_tap(&mut self, mine: &Self) -> bool {
        let n = usize::from(mine.len).min(COUPLED);
        (0..n).all(|j| self.swap_one(mine, j))
    }

    /// Takes out of `self`, for each entry of `mine` (one source's abilities,
    /// read as `self` was), its count from one equal entry. `false`, with
    /// `self` unspecified (callers work on a copy or only shrink), when an
    /// entry has no equal one.
    pub(crate) fn remove_like(&mut self, mine: &Self) -> bool {
        let n = usize::from(mine.len).min(COUPLED);
        (0..n).all(|j| self.take_one(mine, j, true))
    }

    fn swap_one(&mut self, o: &Self, j: usize) -> bool {
        if !self.take_one(o, j, false) {
            return false;
        }
        let k = o.count.get(j).copied().unwrap_or(0);
        let (Some(&cost), Some(&words), Some(&free), Some(&half)) =
            (o.cost.get(j), o.words.get(j), o.free.get(j), o.half.get(j))
        else {
            return false;
        };
        let (pays, uses, tie) = (
            o.pays.get(j).copied().unwrap_or(0),
            o.uses.get(j).copied().unwrap_or(0),
            o.tie.get(j).copied().unwrap_or(0),
        );
        let pays = u128::from(pays) << 64 | u128::from(uses);
        self.push_tied((cost, half), words, ([free, 0], k), (pays, tie))
    }

    /// Takes entry `j` of `o`'s count out of one entry of `self` equal to it:
    /// with `same`, in every field; else in all but the forfeited words, which
    /// must be 0 in `self` (an entry [`Self::swap_for_tap`] replaces).
    fn take_one(&mut self, o: &Self, j: usize, same: bool) -> bool {
        let n = usize::from(self.len).min(COUPLED);
        let Some(i) = (0..n).find(|&i| {
            self.cost.get(i) == o.cost.get(j)
                && self.words.get(i) == o.words.get(j)
                && self.free.get(i) == if same { o.free.get(j) } else { Some(&0) }
                && self.helper.get(i) == if same { o.helper.get(j) } else { Some(&0) }
                && self.half.get(i) == o.half.get(j)
                && self.pays.get(i) == o.pays.get(j)
                && self.uses.get(i) == o.uses.get(j)
        }) else {
            return false;
        };
        let k = o.count.get(j).copied().unwrap_or(0);
        match self.count.get_mut(i) {
            Some(c) if *c != REPEAT && *c > k => *c -= k,
            Some(c) if (*c != REPEAT && *c == k) || (same && *c == REPEAT) => self.remove(i),
            _ => return false,
        }
        true
    }

    /// Takes out the last entry of a source's later `{T}` ability
    /// ([`TIE_EXTRA`]); false when there is none.
    pub(super) fn evict_extra(&mut self) -> bool {
        let n = usize::from(self.len).min(COUPLED);
        let extra = |i: &usize| self.tie.get(*i).is_some_and(|t| t & TIE_EXTRA != 0);
        let Some(i) = (0..n).rev().find(extra) else {
            return false;
        };
        self.remove(i);
        true
    }

    /// Takes out entry `i`, the last entry taking its place.
    fn remove(&mut self, i: usize) {
        let Some(last) = usize::from(self.len).min(COUPLED).checked_sub(1) else {
            return;
        };
        for_each_field!(self, |a| {
            if let Some(&v) = a.get(last)
                && let Some(d) = a.get_mut(i)
            {
                *d = v;
            }
        });
        self.len -= 1;
    }
}

/// `sup` less the tap-pay unit `w` names (its key, and its mask in bits `24..32`),
/// or `None` when the supply no longer holds it.
fn forfeit_tap(sup: &Supply, w: u32) -> Option<Supply> {
    let (k, m) = ([super::mana::key_of(w)], [(w >> 24) as u8]);
    let mut out = *sup;
    let gone =
        gx_state::mutant::on("improvise-and-ability-both") || out.multi.remove_one(&k, &[1], &m);
    gone.then_some(out)
}

/// `sup` less the word `w` a coupled source's cost-free `{T}` ability merged
/// into its cells (CR 605.3a: activating the coupled ability taps the source
/// instead), or the helper unit [`Coupled::helper`] names (a cell word or one
/// flexible unit), or None when the supply no longer holds it. Units of one
/// key are fungible, so which source's unit leaves does not matter.
pub(super) fn forfeit(sup: &Supply, w: u32) -> Option<Supply> {
    let n = mana::count(w);
    if n == 0 {
        return Some(*sup);
    }
    let key = mana::key_of(w);
    if w >> 24 != 0 && mana::ty(key) == mana::NO_TYPE {
        // A helper's flexible unit ([`flex_word`]).
        let mut out = *sup;
        return out
            .flex
            .remove_one(key, (w >> 24) as u8 & TYPE_BITS)
            .then_some(out);
    }
    if w >> 24 != 0 {
        return forfeit_tap(sup, w);
    }
    let mut out = *sup;
    let c = out
        .cells
        .iter_mut()
        .find(|c| mana::count(**c) >= n && mana::key_of(**c) == key)?;
    *c = u32::from(key) | u32::from(mana::count(*c) - n) << 16;
    Some(out)
}

/// `sup` less an entry's [`Coupled::helper`] `h` ([`forfeit`]), and the word its
/// yield adds back: a [`RETURNED`] one, when the cells hold it; else it is
/// left (a unit of an alternative the walk merged may still pay the cost).
pub(super) fn helper(sup: &Supply, h: u32) -> Option<(Supply, u32)> {
    if h & RETURNED == 0 {
        return forfeit(sup, h).map(|s| (s, 0));
    }
    Some(forfeit(sup, h & !RETURNED).map_or((*sup, 0), |s| (s, h & !RETURNED)))
}
