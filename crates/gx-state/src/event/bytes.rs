//! Little-endian byte images of the store records `emit` journals, at their
//! spec offsets. The offsets are generated from `docs/hld/layouts/slot.toml`,
//! `01-seat.toml` and `01-counter-cell.toml` (`offsets = true`) by
//! `tools/gen/layouts.py` as [`slot_at`], [`seat_at`] and [`counter_cell_at`];
//! none is written here. The journal saves prior bytes of a record range
//! (03 "Undo marks") and rollback writes them back through these images, so
//! no field is ever reached through a pointer cast (no `unsafe`).

use crate::store::d01_store_identity_zones::{CounterCell, Seat, Slot};
pub use crate::store::d01_store_identity_zones::{counter_cell_at, seat_at, slot_at};

/// Bytes of a slot record.
pub const SLOT_BYTES: usize = slot_at::SIZE;
/// Bytes of a seat record.
pub const SEAT_BYTES: usize = seat_at::SIZE;
/// Bytes of a counter spill cell.
pub const CELL_BYTES: usize = counter_cell_at::SIZE;

fn put(b: &mut [u8], at: usize, x: &[u8]) {
    if let Some(d) = b.get_mut(at..at + x.len()) {
        d.copy_from_slice(x);
    }
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|s| <[u8; 2]>::try_from(s).ok())
        .map_or(0, u16::from_le_bytes)
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map_or(0, u32::from_le_bytes)
}

/// The slot as its 64 spec bytes.
pub fn slot_to_bytes(s: &Slot) -> [u8; SLOT_BYTES] {
    use slot_at as at;
    let mut b = [0u8; SLOT_BYTES];
    put(&mut b, at::INCARNATION, &s.incarnation.to_le_bytes());
    put(&mut b, at::CARD, &s.card.to_le_bytes());
    b[at::FACE] = s.face;
    b[at::ZONE] = s.zone;
    b[at::OWNER] = s.bits_owner;
    b[at::KNOWN] = s.known;
    put(&mut b, at::STATUS, &s.status.to_le_bytes());
    put(&mut b, at::DAMAGE, &s.damage.to_le_bytes());
    put(&mut b, at::TIMESTAMP, &s.timestamp.to_le_bytes());
    put(&mut b, at::ATTACHED, &s.attached.to_le_bytes());
    put(&mut b, at::STACK_SOURCE, &s.stack_source.to_le_bytes());
    put(&mut b, at::COUNTERS_0, &s.counters_0.to_le_bytes());
    put(&mut b, at::COUNTERS_1, &s.counters_1.to_le_bytes());
    put(&mut b, at::COUNTERS_2, &s.counters_2.to_le_bytes());
    put(&mut b, at::SPILL, &s.spill.to_le_bytes());
    put(&mut b, at::CAST_X, &s.cast_x.to_le_bytes());
    put(&mut b, at::CAST_FLAGS, &s.cast_flags.to_le_bytes());
    put(&mut b, at::STACK_ABILITY, &s.stack_ability.to_le_bytes());
    put(&mut b, at::TARGETS_AT, &s.targets_at.to_le_bytes());
    put(&mut b, at::CHOICE_AT, &s.choice_at.to_le_bytes());
    put(&mut b, at::PILE, &s.pile.to_le_bytes());
    b[at::CAST_AS] = s.cast_as;
    b[at::DOWN] = s.down;
    put(&mut b, at::BASE, &s.base.to_le_bytes());
    put(&mut b, at::ORIGIN, &s.origin.to_le_bytes());
    b[at::CMDR] = s.cmdr;
    put(&mut b, at::ATTACH_HEAD, &s.attach_head.to_le_bytes());
    put(&mut b, at::ATTACH_NEXT, &s.attach_next.to_le_bytes());
    b[at::CTL_BASE] = s.ctl_base;
    b
}

/// The slot from its 64 spec bytes.
pub fn slot_from_bytes(b: &[u8; SLOT_BYTES]) -> Slot {
    use slot_at as at;
    Slot {
        incarnation: u16_at(b, at::INCARNATION),
        card: u16_at(b, at::CARD),
        face: b[at::FACE],
        zone: b[at::ZONE],
        bits_owner: b[at::OWNER],
        known: b[at::KNOWN],
        status: u16_at(b, at::STATUS),
        damage: u16_at(b, at::DAMAGE),
        timestamp: u32_at(b, at::TIMESTAMP),
        attached: u32_at(b, at::ATTACHED),
        stack_source: u32_at(b, at::STACK_SOURCE),
        counters_0: u32_at(b, at::COUNTERS_0),
        counters_1: u32_at(b, at::COUNTERS_1),
        counters_2: u32_at(b, at::COUNTERS_2),
        spill: u16_at(b, at::SPILL),
        cast_x: u16_at(b, at::CAST_X),
        cast_flags: u16_at(b, at::CAST_FLAGS),
        stack_ability: u16_at(b, at::STACK_ABILITY),
        targets_at: u16_at(b, at::TARGETS_AT),
        choice_at: u16_at(b, at::CHOICE_AT),
        pile: u16_at(b, at::PILE),
        cast_as: b[at::CAST_AS],
        down: b[at::DOWN],
        base: u32_at(b, at::BASE),
        origin: u16_at(b, at::ORIGIN),
        cmdr: b[at::CMDR],
        attach_head: u16_at(b, at::ATTACH_HEAD),
        attach_next: u16_at(b, at::ATTACH_NEXT),
        ctl_base: b[at::CTL_BASE],
    }
}

/// The seat as its 96 spec bytes.
pub fn seat_to_bytes(s: &Seat) -> [u8; SEAT_BYTES] {
    use seat_at as at;
    let mut b = [0u8; SEAT_BYTES];
    put(&mut b, at::MANA_POOL, &s.mana_pool);
    put(&mut b, at::COMMANDER, &s.commander);
    put(&mut b, at::LIFE, &s.life.to_le_bytes());
    put(&mut b, at::POISON, &s.poison.to_le_bytes());
    put(&mut b, at::RAD, &s.rad.to_le_bytes());
    put(&mut b, at::ENERGY, &s.energy.to_le_bytes());
    b[at::SPEED] = s.speed;
    b[at::DESIGNATIONS] = s.designations;
    b[at::FLAGS] = s.flags;
    b[at::TEAM] = s.team;
    b[at::RANGE] = s.range;
    b[at::HAND_MOD] = s.hand_mod as u8;
    put(&mut b, at::LIFE_MOD, &s.life_mod.to_le_bytes());
    b[at::LANDS_PLAYED] = s.lands_played;
    b[at::ADVENTURES] = s.adventures;
    b
}

/// The seat from its 96 spec bytes.
pub fn seat_from_bytes(b: &[u8; SEAT_BYTES]) -> Seat {
    use seat_at as at;
    let mut mana_pool = [0u8; 64];
    mana_pool.copy_from_slice(&b[at::MANA_POOL..at::COMMANDER]);
    let mut commander = [0u8; 12];
    commander.copy_from_slice(&b[at::COMMANDER..at::LIFE]);
    Seat {
        mana_pool,
        commander,
        life: u32_at(b, at::LIFE) as i32,
        poison: u16_at(b, at::POISON),
        rad: u16_at(b, at::RAD),
        energy: u16_at(b, at::ENERGY),
        speed: b[at::SPEED],
        designations: b[at::DESIGNATIONS],
        flags: b[at::FLAGS],
        team: b[at::TEAM],
        range: b[at::RANGE],
        hand_mod: b[at::HAND_MOD] as i8,
        // Fits: the i16 the encoder wrote as a u16, read back bit for bit.
        life_mod: u16_at(b, at::LIFE_MOD) as i16,
        lands_played: b[at::LANDS_PLAYED],
        adventures: b[at::ADVENTURES],
    }
}

/// The counter cell as its 12 spec bytes.
pub fn cell_to_bytes(c: &CounterCell) -> [u8; CELL_BYTES] {
    use counter_cell_at as at;
    let mut b = [0u8; CELL_BYTES];
    put(&mut b, at::CELL, &c.cell.to_le_bytes());
    put(&mut b, at::STAMP, &c.stamp.to_le_bytes());
    put(&mut b, at::NEXT, &c.next.to_le_bytes());
    put(&mut b, at::SLOT, &c.slot.to_le_bytes());
    b
}

/// The counter cell from its 12 spec bytes.
pub fn cell_from_bytes(b: &[u8; CELL_BYTES]) -> CounterCell {
    use counter_cell_at as at;
    CounterCell {
        cell: u32_at(b, at::CELL),
        stamp: u32_at(b, at::STAMP),
        next: u16_at(b, at::NEXT),
        slot: u16_at(b, at::SLOT),
    }
}
