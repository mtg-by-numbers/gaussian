//! `gx-prog::filter::subs`: the subtype runs of a [`Filter`](super::Filter)
//! (CR 205.3). An [`atom::SUBTYPE_IN`](super::atom::SUBTYPE_IN) atom's value
//! is `start | len << 8` into `Filter.subs`: `EQ` holds when the candidate has
//! any id of the run, `NE` when it has none. Runs are sorted and
//! deduplicated, and two equal runs in one filter share one.

use super::Filter;

/// Subtype ids a filter's runs hold, at most.
pub const MAX_SUBS: usize = 24;

impl Filter {
    /// The run an atom `value` names; empty for a value that names none.
    pub fn subs_run(&self, value: i16) -> &[u16] {
        let (start, len) = ((value as u16 & 0xff) as usize, (value as u16 >> 8) as usize);
        self.subs
            .get(..usize::from(self.subs_n))
            .and_then(|used| used.get(start..start + len))
            .unwrap_or(&[])
    }

    /// Adds the run of `ids` (sorted, deduplicated) and returns the atom
    /// value naming it, reusing an equal run; `None` when the runs would pass
    /// [`MAX_SUBS`] ids or `ids` holds a 0 (the empty cell) or is empty.
    pub fn push_subs(&mut self, ids: &[u16]) -> Option<i16> {
        let mut buf = [0u16; MAX_SUBS];
        let sorted = buf.get_mut(..ids.len())?;
        sorted.copy_from_slice(ids);
        sorted.sort_unstable();
        let mut len = 0;
        for i in 0..sorted.len() {
            let x = *sorted.get(i)?;
            if len == 0 || sorted.get(len - 1) != Some(&x) {
                *sorted.get_mut(len)? = x;
                len += 1;
            }
        }
        let run = buf.get(..len)?;
        if run.first().is_none_or(|&id| id == 0) {
            return None;
        }
        let used = usize::from(self.subs_n);
        // An equal run already placed.
        if let Some(start) = self.subs.get(..used)?.windows(len).position(|w| w == run) {
            return Some((start | len << 8) as i16);
        }
        let dest = self.subs.get_mut(used..used + len)?;
        dest.copy_from_slice(run);
        self.subs_n = (used + len) as u8;
        Some((used | len << 8) as i16)
    }

    /// Whether any of `have` is in the run `value` names.
    pub(super) fn subs_hit(&self, value: i16, have: &[u16]) -> bool {
        self.subs_run(value).iter().any(|id| have.contains(id))
    }
}
