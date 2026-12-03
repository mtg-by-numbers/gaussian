//! Header bytes of `ce_orders` owned by `gx-view::ce` (06 "Incremental
//! behaviour", "Header bits").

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
    /// The program has a dynamic static condition (recorded when
    /// `prog.has_dynamic_static_conds()`, CR 611.3a): every pull refreshes
    /// `ce` first, and the quiet refresh rebuilds when any slot is dirty.
    /// In the low byte ([`super::super::dynamic`]).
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
}
/// Header flag: the entry set changed since `chars` last consumed it.
pub const CHANGED: u16 = 1;
/// Header flag: the change is more than static entries added or gone (a
/// record or control entry changed, the set was rebuilt from zero), so
/// `chars` walks every slot. Cleared with `CHANGED`.
pub const WIDE: u16 = 2;
/// First byte of the delta set: S bits, the slots the entries added or
/// removed since `chars` last consumed may reach.
pub const DELTA: usize = 16;

/// First byte of the `REACH_SRC` bitmap (S bits after the delta and added
/// sets): set for the source slot of every entry with `scope == NONE` and
/// `flags & flag::CDA == 0`. Preserved by `take_changed`.
pub const fn reach_src_at(s: usize) -> usize {
    DELTA + s / 4
}
