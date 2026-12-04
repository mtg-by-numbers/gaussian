//! A [`Record`](super::Record)'s rollback stamps and staged-entry headers
//! (#439, #476 item 2): one stamp per tape push and per staged entry, not
//! per word, so a staged frame body of 300 words writes one 16-byte stamp
//! and a restore searches entries, not words.

use super::{BODY_WORDS, TAPE_WORDS};

/// Staged entries a record holds: an entry is at least its header, two words
/// (a header-only `FramePush` stages no payload).
pub(super) const BODY_ENTRIES: usize = BODY_WORDS / 2 + 1;
/// Tape entries a record holds: an empty-library `Shuffle` is two words
/// (`[head, 0]`), the shortest (a `Chance` is three).
pub(super) const TAPE_ENTRIES: usize = TAPE_WORDS / 2 + 1;

/// One entry's stamp: the log's tail when it was pushed, and the offset of
/// its first word (a staged entry's header) in its buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct EntryStamp {
    tail: u64,
    start: u32,
}

impl EntryStamp {
    /// The stamp of an entry pushed at log tail `tail`, starting at `start`.
    pub(super) fn at(tail: u64, start: usize) -> Self {
        Self {
            tail,
            start: start as u32,
        }
    }
}

/// Drops every entry of `buf` stamped at or after tail `t`: one binary
/// search over `entries`, then one truncate of each.
pub(super) fn cut<T>(buf: &mut Vec<T>, entries: &mut Vec<EntryStamp>, t: u64) {
    let i = entries.partition_point(|e| e.tail < t);
    if let Some(e) = entries.get(i) {
        buf.truncate(e.start as usize);
    }
    entries.truncate(i);
}

/// A staged entry's header: the row's kind ordinal in bits 0 to 7 and the
/// entry's word count in bits 8 to 31, as two words, the low one first.
pub(super) fn header(kind: u8, n: usize) -> [u16; 2] {
    let h = u32::from(kind) | (n as u32) << 8;
    [h as u16, (h >> 16) as u16]
}

/// The kind and word count a header holds.
pub(super) fn read_header(lo: u16, hi: u16) -> (u8, u32) {
    let h = u32::from(lo) | u32::from(hi) << 16;
    (h as u8, h >> 8)
}
