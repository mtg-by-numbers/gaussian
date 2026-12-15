//! Header byte offsets the journal saves (01-header.toml).

pub const N_SEATS: usize = 0;
pub const STARTING: usize = 1;
pub const LEFT: usize = 4;
pub const WINNERS: usize = 5;
pub const FORMAT: usize = 6;
pub const FLAGS: usize = 7;
pub const RNG: usize = 8;
pub const NEXT_TS: usize = 40;
pub const BATCH_NEXT: usize = 44;
/// Spells the previous turn's active seat cast (CR 732.2), and at the next
/// byte the most any one seat cast (CR 603.4): saved as the pair.
pub const SPELLS_PREV_ACTIVE: usize = 46;
/// The day and night designation (CR 732.1).
pub const DAY_NIGHT: usize = 48;
pub const SLOT_HIGH: usize = 56;
/// Live `ce` records that end only at a named point (06 "Durations").
pub const CE_CLOCK: usize = 58;
/// Live `ce` records tested at every check (06 "Durations").
pub const CE_WATCH: usize = 60;
/// Slots with marked damage or the deathtouch mark (CR 514.2, 702.2b).
pub const DAMAGED: usize = 62;
/// End of the header bytes a fold may write and rollback restores: the
/// whole header, which has no reserve left (01-header.toml, 64).
pub const END: usize = 64;
