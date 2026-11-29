//! Little-endian byte images of the store records `emit` journals, at their
//! spec offsets (`docs/hld/layouts/slot.toml`, `01-seat.toml`,
//! `01-counter-cell.toml`). The journal saves prior bytes of a record range
//! (03 "Undo marks") and rollback writes them back through these images, so
//! no field is ever reached through a pointer cast (no `unsafe`).

use crate::store::d01_store_identity_zones::{CounterCell, Seat, Slot};

/// Bytes of a slot record.
pub const SLOT_BYTES: usize = 64;
/// Bytes of a seat record.
pub const SEAT_BYTES: usize = 96;
/// Bytes of a counter spill cell.
pub const CELL_BYTES: usize = 12;

fn put(b: &mut [u8], at: usize, x: &[u8]) {
    b[at..at + x.len()].copy_from_slice(x);
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Slot field offsets (slot.toml).
pub mod slot_at {
    /// `incarnation`.
    pub const INCARNATION: usize = 0;
    /// `card`.
    pub const CARD: usize = 2;
    /// `face`.
    pub const FACE: usize = 4;
    /// `zone`.
    pub const ZONE: usize = 5;
    /// `owner` and `controller` nibbles.
    pub const OWNER: usize = 6;
    /// `known`.
    pub const KNOWN: usize = 7;
    /// `status`.
    pub const STATUS: usize = 8;
    /// `damage`.
    pub const DAMAGE: usize = 10;
    /// `timestamp`.
    pub const TIMESTAMP: usize = 12;
    /// `attached`.
    pub const ATTACHED: usize = 16;
    /// `stack_source`.
    pub const STACK_SOURCE: usize = 20;
    /// `counters[0]` (then `[1]` at 28, `[2]` at 32).
    pub const COUNTERS: usize = 24;
    /// `spill`.
    pub const SPILL: usize = 36;
    /// `cast_x` to `choice_at` (five u16).
    pub const CAST_X: usize = 38;
    /// `pile`.
    pub const PILE: usize = 48;
    /// `cast_as`.
    pub const CAST_AS: usize = 50;
    /// `down`.
    pub const DOWN: usize = 51;
    /// `base`.
    pub const BASE: usize = 52;
    /// `origin`.
    pub const ORIGIN: usize = 56;
    /// `cmdr`.
    pub const CMDR: usize = 58;
    /// `reserve` (five bytes).
    pub const RESERVE: usize = 59;
}

/// The slot as its 64 spec bytes.
pub fn slot_to_bytes(s: &Slot) -> [u8; SLOT_BYTES] {
    let mut b = [0u8; SLOT_BYTES];
    put(&mut b, 0, &s.incarnation.to_le_bytes());
    put(&mut b, 2, &s.card.to_le_bytes());
    b[4] = s.face;
    b[5] = s.zone;
    b[6] = s.bits_owner;
    b[7] = s.known;
    put(&mut b, 8, &s.status.to_le_bytes());
    put(&mut b, 10, &s.damage.to_le_bytes());
    put(&mut b, 12, &s.timestamp.to_le_bytes());
    put(&mut b, 16, &s.attached.to_le_bytes());
    put(&mut b, 20, &s.stack_source.to_le_bytes());
    put(&mut b, 24, &s.counters_0.to_le_bytes());
    put(&mut b, 28, &s.counters_1.to_le_bytes());
    put(&mut b, 32, &s.counters_2.to_le_bytes());
    put(&mut b, 36, &s.spill.to_le_bytes());
    put(&mut b, 38, &s.cast_x.to_le_bytes());
    put(&mut b, 40, &s.cast_flags.to_le_bytes());
    put(&mut b, 42, &s.stack_ability.to_le_bytes());
    put(&mut b, 44, &s.targets_at.to_le_bytes());
    put(&mut b, 46, &s.choice_at.to_le_bytes());
    put(&mut b, 48, &s.pile.to_le_bytes());
    b[50] = s.cast_as;
    b[51] = s.down;
    put(&mut b, 52, &s.base.to_le_bytes());
    put(&mut b, 56, &s.origin.to_le_bytes());
    b[58] = s.cmdr;
    put(&mut b, 59, &s.reserve);
    b
}

/// The slot from its 64 spec bytes.
pub fn slot_from_bytes(b: &[u8; SLOT_BYTES]) -> Slot {
    let mut reserve = [0u8; 5];
    reserve.copy_from_slice(&b[59..64]);
    Slot {
        incarnation: u16_at(b, 0),
        card: u16_at(b, 2),
        face: b[4],
        zone: b[5],
        bits_owner: b[6],
        known: b[7],
        status: u16_at(b, 8),
        damage: u16_at(b, 10),
        timestamp: u32_at(b, 12),
        attached: u32_at(b, 16),
        stack_source: u32_at(b, 20),
        counters_0: u32_at(b, 24),
        counters_1: u32_at(b, 28),
        counters_2: u32_at(b, 32),
        spill: u16_at(b, 36),
        cast_x: u16_at(b, 38),
        cast_flags: u16_at(b, 40),
        stack_ability: u16_at(b, 42),
        targets_at: u16_at(b, 44),
        choice_at: u16_at(b, 46),
        pile: u16_at(b, 48),
        cast_as: b[50],
        down: b[51],
        base: u32_at(b, 52),
        origin: u16_at(b, 56),
        cmdr: b[58],
        reserve,
    }
}

/// Seat field offsets (01-seat.toml).
pub mod seat_at {
    /// `life`.
    pub const LIFE: usize = 76;
    /// `poison`.
    pub const POISON: usize = 80;
    /// `rad`.
    pub const RAD: usize = 82;
    /// `energy`.
    pub const ENERGY: usize = 84;
    /// `speed`.
    pub const SPEED: usize = 86;
    /// `designations`.
    pub const DESIGNATIONS: usize = 87;
    /// `flags`.
    pub const FLAGS: usize = 88;
}

/// The seat as its 96 spec bytes.
pub fn seat_to_bytes(s: &Seat) -> [u8; SEAT_BYTES] {
    let mut b = [0u8; SEAT_BYTES];
    put(&mut b, 0, &s.mana_pool);
    put(&mut b, 64, &s.commander);
    put(&mut b, 76, &s.life.to_le_bytes());
    put(&mut b, 80, &s.poison.to_le_bytes());
    put(&mut b, 82, &s.rad.to_le_bytes());
    put(&mut b, 84, &s.energy.to_le_bytes());
    b[86] = s.speed;
    b[87] = s.designations;
    b[88] = s.flags;
    b[89] = s.team;
    b[90] = s.range;
    b[91] = s.hand_mod as u8;
    put(&mut b, 92, &s.life_mod.to_le_bytes());
    put(&mut b, 94, &s.reserve.to_le_bytes());
    b
}

/// The seat from its 96 spec bytes.
pub fn seat_from_bytes(b: &[u8; SEAT_BYTES]) -> Seat {
    let mut mana_pool = [0u8; 64];
    mana_pool.copy_from_slice(&b[0..64]);
    let mut commander = [0u8; 12];
    commander.copy_from_slice(&b[64..76]);
    Seat {
        mana_pool,
        commander,
        life: u32_at(b, 76) as i32,
        poison: u16_at(b, 80),
        rad: u16_at(b, 82),
        energy: u16_at(b, 84),
        speed: b[86],
        designations: b[87],
        flags: b[88],
        team: b[89],
        range: b[90],
        hand_mod: b[91] as i8,
        life_mod: u16_at(b, 92) as i16,
        reserve: u16_at(b, 94),
    }
}

/// The counter cell as its 12 spec bytes.
pub fn cell_to_bytes(c: &CounterCell) -> [u8; CELL_BYTES] {
    let mut b = [0u8; CELL_BYTES];
    put(&mut b, 0, &c.cell.to_le_bytes());
    put(&mut b, 4, &c.stamp.to_le_bytes());
    put(&mut b, 8, &c.next.to_le_bytes());
    put(&mut b, 10, &c.slot.to_le_bytes());
    b
}

/// The counter cell from its 12 spec bytes.
pub fn cell_from_bytes(b: &[u8; CELL_BYTES]) -> CounterCell {
    CounterCell {
        cell: u32_at(b, 0),
        stamp: u32_at(b, 4),
        next: u16_at(b, 8),
        slot: u16_at(b, 10),
    }
}
