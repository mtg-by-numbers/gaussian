//! What `ce` checks of the live records between builds (06 "Incremental
//! behaviour"): a per-record hash carried in each record entry, and the
//! header's checksum of what that hash and the dirty bits do not cover.
//!
//! A record entry's `filter` and `value` bytes, unused by a record entry
//! (`chars` reads `value` only for a hone static), hold an FNV-1a hash of its
//! record's bytes (regs, controller, flags, scope, timestamp). The entry
//! comparison ([`super::delta`]) then sees a record that changed in place as
//! its entry gone and a new one added. A locked set's members are not hashed:
//! every write to one sets dirty a `chars` input on each slot whose bit it
//! moves (a zone move takes the moved slot out, CR 400.7; a rollback dirties
//! the slots it flips, gx-state `marks.rs`), so `chars` walks them anyway.
//!
//! The header's checksum ([`super::head::SUM`]) covers the rest, so that
//! `chars` walks every slot an entry can reach whenever a sum of the whole list
//! would have moved:
//! every record whose entries cannot change narrowly ([`narrow_part`]), with
//! its locked set; and while [`RISKY`] bits are set, every record and locked
//! set. The [`RISKY`] state itself is folded in, so a change of it walks
//! those slots too.

use super::head::special as sp;
use super::part::{Op, Part, Program};
use super::{part_of, record_parts};
use crate::derive::Facts;
use gx_state::event::emit::{ce_scope, record_to_bytes};
use gx_state::store::d06_layers::CeRecord;

/// [`flag::OFF_FIELD`](super::flag::OFF_FIELD) when the locked set of `rec`
/// holds an object off the battlefield, else 0.
pub(super) fn off_field(f: &Facts<'_>, rec: &CeRecord) -> u8 {
    let Some(set) = ce_scope::set(rec.scope) else {
        return 0;
    };
    let w = f.locked.len() / ce_scope::SETS as usize;
    let bf = gx_state::zone::battlefield(f.n);
    let off = crate::derive::members(f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]))
        .any(|si| f.slots.get(si).is_some_and(|s| s.zone != bf));
    if off { super::flag::OFF_FIELD } else { 0 }
}

/// The FNV-1a offset basis.
pub(super) const FNV: u32 = 0x811c_9dc5;

/// Header bits under which a record change is wide, as before the
/// narrow record path: a layer dependency (CR 613.8a), a removal of abilities
/// (613.1f), a copy (613.2a) or a layer-2 control entry (613.1b). Each can
/// carry a record's change past the slots its scope reaches.
pub(super) const RISKY: u32 = sp::TYPES_REACHED
    | sp::COLOUR_REACHED
    | sp::PT_REACHED
    | sp::ABILITY_REACHED
    | sp::CONTROL_REACHED
    | sp::CONTROL_ENTRY
    | sp::REMOVE_ALL
    | sp::COPY;

/// FNV-1a of `b` onto `h`: only "same or different" matters.
pub(super) fn checksum(h: u32, b: &[u8]) -> u32 {
    b.iter()
        .fold(h, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

/// The hash a record's entries carry: its bytes.
pub(super) fn record_hash(rec: &CeRecord) -> u32 {
    checksum(FNV, &record_to_bytes(rec))
}

/// Whether a part's entry can come, go or change with only its scope's reach
/// walked: not a control change (every "you control" filter reads it,
/// 613.1b), a removal of abilities (613.1f) or a copy, and not a counted size
/// (`flag::FULL_WALK` unless characteristic-defining, CR 604.3).
pub(super) fn narrow_part(prog: &dyn Program, p: &Part) -> bool {
    !matches!(
        p.op,
        Op::Control | Op::RemoveAll | Op::Copy | Op::GrantStatic
    ) && !crate::chars::is_basic_land_set(prog, p)
        && (!p.op.is_pt_count() || p.cda)
}

/// Whether every part of a record is [`narrow_part`].
fn narrow_record(rec: &CeRecord, prog: &dyn Program) -> bool {
    (0..record_parts(rec, prog)).all(|i| {
        part_of(prog, rec.routine, rec.part.wrapping_add(i)).is_none_or(|p| narrow_part(prog, &p))
    })
}

/// FNV-1a's multiplier.
const PRIME: u32 = 0x0100_0193;

/// [`checksum`] of `n` zero bytes onto `h`: a zero byte only multiplies, so
/// this is `h` times the prime to the `n`, in a few steps, not `n`.
fn zeros(h: u32, n: usize) -> u32 {
    let (mut p, mut e, mut m) = (PRIME, n, 1u32);
    while e != 0 {
        if e & 1 != 0 {
            m = m.wrapping_mul(p);
        }
        p = p.wrapping_mul(p);
        e >>= 1;
    }
    h.wrapping_mul(m)
}

/// [`checksum`] of every word of the locked set `words` onto `h`, hashing
/// only the words that cover the `high` slots in use (the store's slot
/// high-water mark): a set holds only slots that were allocated, so each word
/// past them is zero (a debug build checks it) and folds as the zero bytes it
/// is. The same value as hashing the whole set, whatever `high` is, so a mark
/// that moved does not change a set that did not.
fn locked_sum(mut h: u32, words: &[u32], high: usize) -> u32 {
    let used = high.div_ceil(32).min(words.len());
    let (head, tail) = words.split_at(used);
    debug_assert!(
        tail.iter().all(|&w| w == 0),
        "a locked bit past the slot mark"
    );
    for w in head {
        h = checksum(h, &w.to_le_bytes());
    }
    zeros(h, 4 * tail.len())
}

/// The header checksum: the [`RISKY`] state, then every live record (bytes
/// and locked set) that is not [`narrow_record`], or every one while `risky`.
pub(super) fn record_sum(f: &Facts<'_>, prog: &dyn Program, risky: bool) -> u32 {
    let mut h = checksum(FNV, &[risky as u8]);
    let words = f.locked.len() / ce_scope::SETS as usize;
    for (w, &free) in f.ce_free.iter().enumerate() {
        let mut live = !free;
        while live != 0 {
            let k = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            let Some(rec) = f.ce.get(k) else {
                break;
            };
            if !risky && narrow_record(rec, prog) {
                continue;
            }
            h = checksum(h, &record_to_bytes(rec));
            if let Some(set) = ce_scope::set(rec.scope) {
                h = locked_sum(
                    h,
                    f.locked.get(set * words..(set + 1) * words).unwrap_or(&[]),
                    f.slot_high,
                );
            }
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(mut h: u32, words: &[u32]) -> u32 {
        for w in words {
            h = checksum(h, &w.to_le_bytes());
        }
        h
    }

    #[test]
    fn zeros_fold_as_zero_bytes() {
        for n in [0, 1, 4, 7, 64, 80, 333] {
            assert_eq!(zeros(FNV, n), checksum(FNV, &[0u8; 400][..n]), "{n}");
        }
    }

    /// A set with a member in the highest slot in use, whatever the mark
    /// (every mark that covers it) hashes as the whole set does.
    #[test]
    fn a_member_in_the_highest_slot_is_hashed() {
        let mut set = [0u32; 20];
        for high in [1usize, 31, 32, 33, 64, 100, 640] {
            set.fill(0);
            let top = high - 1;
            set[top / 32] |= 1 << (top % 32);
            set[0] |= 1;
            for mark in high..=640 {
                assert_eq!(
                    locked_sum(FNV, &set, mark),
                    whole(FNV, &set),
                    "{high} {mark}"
                );
            }
        }
        // An empty set, and a mark of no slots.
        assert_eq!(locked_sum(FNV, &[0; 20], 0), whole(FNV, &[0; 20]));
    }
}
