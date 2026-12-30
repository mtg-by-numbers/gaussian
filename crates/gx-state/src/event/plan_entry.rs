//! `gx-state::event::plan_entry`: the turn plan's added phases and steps (CR 500.8 to 500.10).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md) ("The turn's plan");
//! layout [04-turn-plan](../../../../docs/hld/layouts/04-turn-plan.toml).
//!
//! An entry is two bytes: the id of the added step or phase, and the id it follows. Both ids use
//! bits 0 to 3 and 7 alone; bits 4 to 6 of the two bytes hold how many **more** times the entry
//! waits, so equal entries that wait next to each other are one entry with a number (at most
//! [`MORE_MAX`] more). The plan holds eight entries: what is over is taken out of it ([`Edit::Drop`]),
//! and one use of a repeated entry becomes an entry of its own as it begins ([`Edit::Split`]).
//!
//! The two ids are all an entry says, so equal entries are the same phase. What an
//! effect says of one added combat phase alone (only some creatures attack in it) stands in its own record,
//! which names the phase by how many wait (`ce::dur::DURING_ADDED_COMBAT`).
//!
//! `AddStep` carries all three edits ([`edit`]). Which entries are over or have begun stands in the
//! `Turn` frame, so `gx-core::control::turn` decides; the functions here only move the bytes.

/// `AddStep` flag: `c` is an entry index and, in bits 8 to 15, 1 or 2 entries ([`Edit::Split`]).
pub const SPLIT: u8 = 1;
/// `AddStep` flag: `c` is a mask of entries that are over ([`Edit::Drop`]).
pub const DROP: u8 = 2;
/// The most an entry waits for beside the once.
pub const MORE_MAX: u8 = 63;

/// The bits of an id.
const ID: u8 = 0x8f;
/// The entries the plan holds.
const CAP: usize = 8;

/// What an `AddStep` does to the plan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    /// Adds `id`, following `after`; with `then` not 0, a second entry `then` that follows `id` and
    /// waits for it alone. `join` names the entry or pair that takes the number when it is equal
    /// ([`joined`]), or is 0.
    Add {
        /// The added step or phase.
        id: u8,
        /// What it follows.
        after: u8,
        /// The second entry's id, or 0.
        then: u8,
        /// The byte of [`joined`].
        join: u8,
    },
    /// Takes one use off the `k` entries from `e` on, as entries of their own just after them.
    Split {
        /// The first entry.
        e: u8,
        /// 1, or 2 for a pair.
        k: u8,
    },
    /// Takes the entries of the mask out; the later ones move down.
    Drop(u8),
}

/// The edit an `AddStep` of these flags, this `c` and this `b` stands for; `None` for bits it does
/// not use.
#[must_use]
pub fn edit(flags: u8, c: u32, b: u32) -> Option<Edit> {
    let [x, y, z, _] = c.to_le_bytes();
    match flags {
        0 if (x | y | z) & !ID == 0 && b <= 0xff => Some(Edit::Add {
            id: x,
            after: y,
            then: z,
            join: b as u8,
        }),
        SPLIT if c <= 0xffff && usize::from(x) < CAP && matches!(y, 1 | 2) => {
            Some(Edit::Split { e: x, k: y })
        }
        DROP if c <= 0xff => Some(Edit::Drop(x)),
        _ => None,
    }
}

/// The `join` byte for an entry added while the newest entry that waits is `e` of `n`: `e + 1`, and
/// `n` above it. Entries added since then make it void, so what is newer is never passed.
#[must_use]
pub const fn joined(e: u8, n: u8) -> u8 {
    (e + 1) | n << 4
}

/// Entry `e`: its id, the id it follows, and how many more times it waits.
#[must_use]
#[inline]
pub fn get(plan: &[u8; 16], e: u8) -> (u8, u8, u8) {
    let i = 2 * usize::from(e);
    let at = |i: usize| plan.get(i).copied().unwrap_or(0);
    let (a, b) = (at(i), at(i + 1));
    (a & ID, b & ID, (a >> 4 & 7) | (b >> 4 & 7) << 3)
}

fn put(plan: &mut [u8; 16], e: usize, (id, after, more): (u8, u8, u8)) {
    if let Some([a, b]) = plan.get_mut(2 * e..2 * e + 2) {
        *a = id | (more & 7) << 4;
        *b = after | (more >> 3 & 7) << 4;
    }
}

/// Applies `edit` to the first `n` entries of `plan`; the new number of entries, or `Err` with the
/// number it needs when the plan has no room (nothing is written).
///
/// # Errors
/// The number of entries needed, over eight.
pub fn apply(plan: &mut [u8; 16], n: u8, edit: Edit) -> Result<u8, u8> {
    let n = n.min(CAP as u8);
    match edit {
        Edit::Add {
            id,
            after,
            then,
            join,
        } => add(plan, n, [(id, after), (then, id)], join),
        Edit::Split { e, k } => split(plan, n, e, k),
        Edit::Drop(mask) => {
            let mut to = 0;
            for e in (0..n).filter(|e| mask & (1 << e) == 0) {
                let x = get(plan, e);
                put(plan, to, x);
                to += 1;
            }
            (to..usize::from(n)).for_each(|e| put(plan, e, (0, 0, 0)));
            Ok(to as u8)
        }
    }
}

/// Appends the entry, or the pair when the second id is not 0; or gives the one `join` names, or
/// the pair it ends, one more.
fn add(plan: &mut [u8; 16], n: u8, new: [(u8, u8); 2], join: u8) -> Result<u8, u8> {
    let k = if new[1].0 == 0 { 1 } else { 2 };
    let new = new.get(..usize::from(k)).unwrap_or(&[]);
    let last = join & 0x0f;
    if let (true, Some(from)) = (last != 0 && join >> 4 == n, last.checked_sub(k)) {
        let more = get(plan, from).2;
        let same = (from..last)
            .zip(new)
            .all(|(e, &(id, after))| get(plan, e) == (id, after, more));
        if same && more < MORE_MAX {
            for (e, &(id, after)) in (from..last).zip(new) {
                put(plan, usize::from(e), (id, after, more + 1));
            }
            return Ok(n);
        }
    }
    if usize::from(n + k) > CAP {
        return Err(n + k);
    }
    for (e, &(id, after)) in (n..n + k).zip(new) {
        put(plan, usize::from(e), (id, after, 0));
    }
    Ok(n + k)
}

fn split(plan: &mut [u8; 16], n: u8, e: u8, k: u8) -> Result<u8, u8> {
    if usize::from(n + k) > CAP {
        return Err(n + k);
    }
    for j in (e + k..n).rev() {
        let x = get(plan, j);
        put(plan, usize::from(j + k), x);
    }
    for j in e..e + k {
        let (id, after, more) = get(plan, j);
        put(plan, usize::from(j), (id, after, more.saturating_sub(1)));
        put(plan, usize::from(j + k), (id, after, 0));
    }
    Ok(n + k)
}
