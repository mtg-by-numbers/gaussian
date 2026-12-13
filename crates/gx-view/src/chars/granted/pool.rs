//! The rewrite of the grant pool (CR 113.10, 613.1f; design:
//! [06-layers.md](../../../../docs/hld/06-layers.md), "Granted abilities").
//!
//! The walk's table holds the records of R alone. A slot outside R keeps its
//! chain in the pool, and the rewrite moves that chain inside the pool bytes:
//! no copy of it is staged, so a game's grants are bounded by the pool and a
//! walk's by the table (#4865).

use super::{
    ENTRY, Refresh, Runs, SLOT_MASK, chain_entries, derive, entry_at, grants_at, len, put_entry,
    put_word, take_run, write_chain,
};

/// The records of `slot` in a table sorted by slot, among the first `end`
/// records; moves `end` before them. Called for slots in descending order, it
/// reads each record once.
fn take_run_back<'t>(table: &'t [u32], end: &mut usize, slot: usize) -> &'t [u32] {
    let want = (slot as u32) << 16 & SLOT_MASK;
    let rest = table.get(1..1 + *end).unwrap_or(&[]);
    let n = rest
        .iter()
        .rev()
        .take_while(|&&x| x & SLOT_MASK == want)
        .count();
    *end -= n;
    rest.get(*end..*end + n).unwrap_or(&[])
}

/// Moves the `n` entries of a slot outside R from `head` to `to`, relinks them
/// and gives the slot its new head.
fn relocate(r: &mut Refresh<'_, '_, '_>, si: usize, (head, to): (usize, usize), n: usize) {
    let (src, dst) = (ENTRY * head..ENTRY * (head + n), ENTRY * to);
    if src.end > r.parts.chars_spill.len() || dst + ENTRY * n > r.parts.chars_spill.len() {
        return;
    }
    r.parts.chars_spill.copy_within(src, dst);
    for j in 0..n {
        let next = if j + 1 < n { (to + j + 1) as u16 } else { 0 };
        if let Some(e) = r.parts.chars_spill.get_mut(ENTRY * (to + j)..) {
            put_word(e, 0, next);
        }
    }
    let mut e = entry_at(r.parts.chars, si);
    e.spill = to as u16;
    put_entry(r.parts.chars, si, &e);
}

/// The entries slot `si` takes in the new pool, reading the records forward:
/// its walk records when it is in R, else the chain it has.
fn entries_at(r: &Refresh<'_, '_, '_>, si: usize, at: &mut usize) -> usize {
    if derive::has(r.work.sets, si) {
        return Runs(take_run(r.work.grants, at, si)).count();
    }
    chain_entries(r.parts.chars_spill, grants_at(r.parts.chars, si))
}

/// [`entries_at`], reading the records from the back.
fn entries_back(r: &Refresh<'_, '_, '_>, si: usize, end: &mut usize) -> usize {
    if derive::has(r.work.sets, si) {
        return Runs(take_run_back(r.work.grants, end, si)).count();
    }
    chain_entries(r.parts.chars_spill, grants_at(r.parts.chars, si))
}

/// Writes the chains in ascending slot order and every slot's head and count.
/// A chain outside R moves inside the pool: first the ones that move down, in
/// ascending order, then the ones that move up, in descending order, so no
/// move writes over a chain still to move. The chains of R are written last,
/// from the walk's records. Every byte past the new high-water mark goes back
/// to zero, so a pool that just emptied is all zero again. The records are
/// sorted; `used` is the entries the new pool takes.
pub(super) fn write_pool(r: &mut Refresh<'_, '_, '_>, hi: usize, (old_hw, used): (usize, usize)) {
    let hw = if used > 0 { used + 1 } else { 0 };
    let (mut at, mut next) = (0, 1usize);
    for si in 0..hi {
        let n = entries_at(r, si, &mut at);
        let head = usize::from(grants_at(r.parts.chars, si).0);
        if !derive::has(r.work.sets, si) && n != 0 && next < head {
            relocate(r, si, (head, next), n);
        }
        next += n;
    }
    let (mut back, mut end) = (len(r.work.grants), hw.max(1));
    for si in (0..hi).rev() {
        let n = entries_back(r, si, &mut back);
        end -= n;
        let head = usize::from(grants_at(r.parts.chars, si).0);
        if !derive::has(r.work.sets, si) && n != 0 && end > head {
            relocate(r, si, (head, end), n);
        }
    }
    let (mut at, mut next) = (0, 1usize);
    for si in 0..hi {
        if !derive::has(r.work.sets, si) {
            next += entries_at(r, si, &mut at);
            continue;
        }
        let run = take_run(r.work.grants, &mut at, si);
        let head = if run.is_empty() { 0 } else { next as u16 };
        let count = run.len().min(u8::MAX as usize) as u8;
        let (old_head, old_count) = grants_at(r.parts.chars, si);
        if old_head != head || old_count != count {
            let mut e = entry_at(r.parts.chars, si);
            e.spill = head;
            e.granted = count;
            put_entry(r.parts.chars, si, &e);
        }
        next = write_chain(r.parts.chars_spill, run, next);
    }
    let from = ENTRY * hw;
    let to = (ENTRY * old_hw).min(r.parts.chars_spill.len());
    if from < to
        && let Some(tail) = r.parts.chars_spill.get_mut(from..to)
    {
        tail.fill(0);
    }
    if let Some(h) = r.parts.chars_spill.get_mut(..2) {
        h.copy_from_slice(&(hw as u16).to_le_bytes());
    }
}
