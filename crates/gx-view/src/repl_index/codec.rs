//! `repl_index::codec`: the byte codec of one index entry and its u16 cells.

use super::{NIL, ReplEntry};

pub(super) fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|x| <[u8; 2]>::try_from(x).ok())
        .map_or(NIL, u16::from_le_bytes)
}

pub(super) fn put_u16(b: &mut [u8], at: usize, v: u16) {
    if let Some(x) = b.get_mut(at..at + 2) {
        x.copy_from_slice(&v.to_le_bytes());
    }
}

pub(super) fn entry_from(b: &[u8]) -> ReplEntry {
    let w = |i: usize| b.get(i).copied().unwrap_or(0);
    let h = |i: usize| u16::from_le_bytes([w(i), w(i + 1)]);
    ReplEntry {
        source: u32::from_le_bytes([w(0), w(1), w(2), w(3)]),
        routine: h(4),
        affected_filter: h(6),
        source_filter: h(8),
        kind: w(10),
        qualifier: w(11),
        bits_class: w(12),
        reserve: w(13),
        shield: h(14),
    }
}

pub(super) fn entry_bytes(e: &ReplEntry) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&e.source.to_le_bytes());
    o[4..6].copy_from_slice(&e.routine.to_le_bytes());
    o[6..8].copy_from_slice(&e.affected_filter.to_le_bytes());
    o[8..10].copy_from_slice(&e.source_filter.to_le_bytes());
    o[10] = e.kind;
    o[11] = e.qualifier;
    o[12] = e.bits_class;
    o[13] = e.reserve;
    o[14..16].copy_from_slice(&e.shield.to_le_bytes());
    o
}
