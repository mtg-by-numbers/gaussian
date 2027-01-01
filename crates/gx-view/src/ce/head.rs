//! Header bytes of `ce_orders` owned by `gx-view::ce` (06 "Incremental
//! behaviour", "Header bits").

use super::{set_u16, set_u32, u16_at, u32_at};

pub const COUNT: usize = 0;
pub const FLAGS: usize = 2;
pub const SUM: usize = 4;
/// Bits ([`special`]), all written at every build: what makes `chars`
/// widen or decode entries, so a refresh tests one u32, never the list.
pub const SPECIAL: usize = 8;
/// [`SPECIAL`] bits (bytes 8..12 of `ce_orders`, before [`DELTA`]).
pub mod special {
    /// Some entry removes all abilities (CR 613.1f): R is every slot.
    pub const REMOVE_ALL: u32 = 1;
    /// Some entry changes control, or some slot's `ctl_base` is away from
    /// its base (CR 613.1b, [`super::super::controls`]).
    pub const CONTROLS: u32 = 2;
    /// Some entry is a layer-1a copy (`chars::copies`, CR 613.2a).
    pub const COPY: u32 = 4;
    /// Some layer-2 entry changes control.
    pub const CONTROL_ENTRY: u32 = 8;
    /// Some static control entry's source can be reached by another
    /// control entry (`chars` then walks every layer-2 source, 613.7).
    pub const CONTROL_REACHED: u32 = 16;
    /// Some seat is the monarch (recorded when `prog.has_static_conds()`, CR 726.5).
    pub const MONARCH: u32 = 32;
    /// The last `ce` build saw at least one live-zone dynamic static condition
    /// (`DYN_CODES != 0`, CR 611.3a): `derive`'s pull checks whether any facet
    /// read by the recorded codes is dirty before taking the fast path.
    pub const DYNAMIC: u32 = 64;
    /// Some layer-4 entry's filter reads types or subtypes that another
    /// layer-4 entry of the same CDA class writes (CR 613.8a: `chars`
    /// orders layer 4 by dependency).
    pub const TYPES_REACHED: u32 = 128;
    /// Shift of the 8-bit city's-blessing seat mask in `SPECIAL` (CR 702.131d).
    pub const BLESSING_SHIFT: u32 = 8;
    /// Some layer-6 `RemoveAll` entry's scope can reach the source of
    /// another layer-6 static entry of the same CDA class (CR 613.8a,
    /// 613.1f: `chars` orders layer 6 by dependency).
    pub const ABILITY_REACHED: u32 = 1 << 16;
    /// Some entry carries `flag::FULL_WALK` (`Op::SetPtCount`,
    /// `Op::ModPtCount`, or a `CONTROLS_AT_LEAST` static condition):
    /// `chars` widens R to the battlefield segment and the entries' sources
    /// without scanning the entry list (06 "Header bits").
    pub const FULL_WALK_ANY: u32 = 1 << 17;
    /// Some layer-7 entry's filter reads power or toughness and another entry
    /// of the same sublayer and CDA class writes them (CR 613.8a, 613.4:
    /// `chars` orders layer 7 sublayers by dependency).
    pub const PT_REACHED: u32 = 1 << 18;
    /// Some layer-5 entry's scope filter reads colours and another layer-5
    /// entry of the same CDA class writes them (CR 613.8a, 613.1e: `chars`
    /// orders layer 5 by dependency).
    pub const COLOUR_REACHED: u32 = 1 << 19;
    /// Some layer-6 entry grants a triggered ability (CR 113.10, 613.1f):
    /// `chars` records grants and rewrites the `chars` spill pool, and
    /// `trig_index` lists the granted routines. The next free bit after
    /// [`COLOUR_REACHED`].
    pub const GRANTS_TRIGGER: u32 = 1 << 20;
    /// Shift of the 8-bit seat mask (bits 21 to 28, one per seat) of the seats
    /// that control a live `UNTIL_YOUR_NEXT_TURN` or `END_OF_YOUR_NEXT_TURN` record, or whose combat phase
    /// an `END_OF_COMBAT_OF` record waits for, or whose turn a `DURING_NEXT_TURN_OF` record does (CR 611.2a, 611.2b, 800.4m),
    /// written by every `ce` build.
    pub const NEXT_TURN_SHIFT: u32 = 21;
    /// Some static entry reads a status-only facet: its program filter (tapped,
    /// or attacking and blocking; CR 611.3a, 506.4) or a counted P/T part
    /// counting untapped objects (CR 110.5, 604.3). `chars` walks a slot dirty
    /// in those alone instead of patching its status, since the walk decides
    /// whether the entry reaches it or what its count is. Bit 29, after the
    /// seat mask.
    pub const STATUS_SCOPE: u32 = 1 << 29;
    /// Some static entry's scope filter reads the attachment state of the
    /// object it tests (equipped, enchanted or modified; CR 700.9, 611.3a): what
    /// is attached to an object, and who controls or phases it, decides which
    /// objects the scope reaches. Set with [`FULL_WALK_ANY`], and `chars` walks
    /// the battlefield whenever a slot is dirty. Bit 30, after [`STATUS_SCOPE`].
    pub const WORN_SCOPE: u32 = 1 << 30;
    /// Some counted size or static condition reads cards in a hand or on the
    /// stack (CR 604.3, 611.3a; `chars::seed::unread::zones`), decided at each `ce`
    /// build from the entries it wrote. A listing that judges a cast with its card
    /// on the stack (CR 601.2c) tests this bit and nothing else. Bit 31, after
    /// [`WORN_SCOPE`].
    pub const READS_HAND_STACK: u32 = 1 << 31;
}
/// Byte offset of the per-build dynamic static condition word in `ce_orders`
/// (bytes 12..16, a little-endian u32, before [`DELTA`]): the low 16 bits are
/// the [`dyn_code`] mask, bits 16 to 23 the monarch seat mask
/// ([`MONARCH_SEATS_SHIFT`]), the top byte the active player ([`ACTIVE_SHIFT`]).
pub const DYN_CODES: usize = 12;

/// Shift of the 8-bit monarch seat mask in the [`DYN_CODES`] word: one bit per
/// seat that held the monarch designation at the last build (CR 726.2,
/// 726.3), written only while [`dyn_code::HOST_MONARCH`] is recorded and zero
/// otherwise. The quiet test compares it with the seats now, as it compares
/// the city's-blessing mask of `SPECIAL`: [`special::MONARCH`] says only
/// whether some seat is the monarch, and a host-monarch condition reads which.
pub const MONARCH_SEATS_SHIFT: u32 = 16;

/// Shift of the active player `chars` last walked with in the [`DYN_CODES`]
/// word: the seat plus one, 0 for none yet (CR 102.1). `chars` writes it, only
/// while [`dyn_code::DURING_YOUR_TURN`] is recorded; it is zero otherwise. The
/// pull compares it with the active player now: seat facet `TURN` is written
/// by every pass of priority, so its dirty bit does not say that the turn moved.
pub const ACTIVE_SHIFT: u32 = 24;

/// Bits of [`DYN_CODES`] recording which dynamic static condition codes
/// (`static_cond::DYNAMIC` and above, excluding `UNLESS_OTHER_POWER`) were
/// present on a functioning-zone static during the last `ce` build (CR 611.3a),
/// whether or not the condition held. Each bit names what its codes read, so
/// the pull (`derive::dynamic`) and the quiet test (`ce::quiet`) rebuild only
/// when one of those reads moved. Sixteen bits: the header word is a u32, and
/// a ninth class did not fit the byte the first eight filled.
pub mod dyn_code {
    use super::super::part::{static_cond, zone_bit};
    pub use gx_prog::static_cond::wake::*;

    /// Bit in [`super::DYN_CODES`] for static condition `code`, or `0` if not dynamic.
    #[inline]
    pub const fn bit(code: u8) -> u16 {
        static_cond::gate(code).wake
    }

    /// The bits a code that reads cards in `zone` ([`static_cond::zones`]) sets:
    /// codes that share a bit read the zones of all of them.
    const fn readers(zone: u8) -> u16 {
        let (mut bits, mut code) = (0, u8::MAX);
        while code > 0 {
            if static_cond::zones(code) & zone != 0 {
                bits |= bit(code);
            }
            code -= 1;
        }
        bits
    }

    /// The zones the recorded codes `codes` read cards in, beside the
    /// battlefield and exile ([`static_cond::zones`], CR 611.3a).
    pub const fn zones(codes: u16) -> u8 {
        const LIBRARY: u16 = readers(zone_bit::LIBRARY);
        const HAND: u16 = readers(zone_bit::HAND);
        const GRAVEYARD: u16 = readers(zone_bit::GRAVEYARD);
        const STACK: u16 = readers(zone_bit::STACK);
        const COMMAND: u16 = readers(zone_bit::COMMAND);
        let mut z = 0;
        if codes & LIBRARY != 0 {
            z |= zone_bit::LIBRARY;
        }
        if codes & HAND != 0 {
            z |= zone_bit::HAND;
        }
        if codes & GRAVEYARD != 0 {
            z |= zone_bit::GRAVEYARD;
        }
        if codes & STACK != 0 {
            z |= zone_bit::STACK;
        }
        if codes & COMMAND != 0 {
            z |= zone_bit::COMMAND;
        }
        z
    }
}

/// Header flag: the entry set changed since `chars` last consumed it.
pub const CHANGED: u16 = 1;
/// Header flag: the change is more than entries that came or went narrowly (a
/// control entry, a removal of abilities or a counted effect did, or a record
/// changed in place), so `chars` walks every slot an entry can reach. Cleared
/// with `CHANGED`.
pub const WIDE: u16 = 2;
/// Header flag: the set was rebuilt from zero or over the old one, so nothing
/// says what the old entries reached and `chars` walks every slot. Cleared with
/// `CHANGED`.
pub const UNKNOWN: u16 = 4;
/// Header flag: some entry is `Op::GrantStatic` (CR 113.10, 06 "Statics made
/// mid-walk"), written by every `ce` build and preserved by `take_changed`.
pub const GRANTS_STATIC: u16 = 8;
/// Header flag: some layer-6 entry's scope reads a keyword (written at every
/// `ce` build; preserved by `take_changed`).
pub const KEYWORD_SCOPE: u16 = 16;
/// First bit of the departed seats (CR 800.4a) `chars` last walked with beside an
/// entry that may widen its walk, eight bits (`derive::dynamic::take_read` writes
/// them, `chars::seed` compares). `take_changed` keeps them.
pub const LEFT_SHIFT: u32 = 8;
/// What consuming a change clears.
pub const ALL_FLAGS: u16 = CHANGED | WIDE | UNKNOWN;
/// First byte of the delta set: S bits, the slots the entries added or
/// removed since `chars` last consumed may reach.
pub const DELTA: usize = 16;

/// First byte of the `REACH_SRC` bitmap (S bits after the delta and added
/// sets): set for the source slot of every entry with `scope == NONE` and
/// `flags & flag::CDA == 0`. Preserved by `take_changed`.
pub const fn reach_src_at(s: usize) -> usize {
    DELTA + s / 4
}

/// The active player `chars` last walked with, plus one; 0 for none
/// ([`ACTIVE_SHIFT`]): the low nibble of that byte, the step in the high nibble.
pub(crate) fn walked_active(orders: &[u8]) -> u8 {
    ((u32_at(orders, DYN_CODES) >> ACTIVE_SHIFT) as u8) & 0x0f
}

/// The step `chars` last walked with, plus one; 0 for none.
pub(crate) fn walked_step(orders: &[u8]) -> u8 {
    (((u32_at(orders, DYN_CODES) >> ACTIVE_SHIFT) as u8) >> 4) & 0x0f
}

/// The departed seats `chars` last walked with ([`LEFT_SHIFT`]).
pub(crate) fn walked_left(orders: &[u8]) -> u8 {
    (u16_at(orders, FLAGS) >> LEFT_SHIFT) as u8
}

/// Records that `chars` walks with the departed seats `left` ([`walked_left`]).
pub(crate) fn set_walked_left(orders: &mut [u8], left: u8) {
    let flags = u16_at(orders, FLAGS) & ((1 << LEFT_SHIFT) - 1);
    set_u16(orders, FLAGS, flags | (u16::from(left) << LEFT_SHIFT));
}

/// Records that `chars` walked with active player `seat` ([`walked_active`]).
pub(crate) fn set_walked_active(orders: &mut [u8], seat: u8) {
    let word = u32_at(orders, DYN_CODES) & !(0x0f << ACTIVE_SHIFT);
    let seat = u32::from(seat) + 1;
    set_u32(orders, DYN_CODES, word | (seat << ACTIVE_SHIFT));
}

/// Records that `chars` walked with step `step` ([`walked_step`]).
pub(crate) fn set_walked_step(orders: &mut [u8], step: u8) {
    let word = u32_at(orders, DYN_CODES) & !(0xf0 << ACTIVE_SHIFT);
    let step = u32::from(step) + 1;
    set_u32(orders, DYN_CODES, word | (step << (ACTIVE_SHIFT + 4)));
}
