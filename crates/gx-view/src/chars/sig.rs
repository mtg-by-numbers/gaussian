/// Card types: 16 bits.
pub const TYPES: u32 = 0;
/// Supertypes: 8 bits.
pub const SUPER: u32 = TYPES + 16;
/// Colours: 8 bits.
pub const COLOURS: u32 = SUPER + 8;
/// Controller, one-hot: 8 bits.
pub const CTL: u32 = COLOURS + 8;
/// Owner, one-hot: 8 bits.
pub const OWNER: u32 = CTL + 8;
/// Zone, one-hot: 8 bits.
pub const ZONE: u32 = OWNER + 8;
/// Spare: 8 bits.
pub const SPARE: u32 = ZONE + 8;
/// The object does not untap (CR 502.3): bit 0 of [`SPARE`].
pub const SPARE_CANT_UNTAP: u32 = SPARE;
/// Status: 16 bits.
pub const STATUS: u32 = SPARE + 8;
/// Keywords: 48 bits.
pub const KEYWORDS: u32 = STATUS + 16;
const _: () = assert!(KEYWORDS + 48 == 128);
const _: () = assert!(KEYWORDS == super::kw::AT);

/// Field `bits` wide at `at` of the signature word `s`.
#[inline(always)]
pub(super) fn field(s: u128, at: u32, bits: u32) -> u64 {
    ((s >> at) & ((1u128 << bits) - 1)) as u64
}

/// The card types of signature word `s` as a bit mask (CR 205.2a). The one
/// reading of "how many card types": a resolving `COUNT_DISTINCT` folds the
/// masks of the objects it counts and a static's `YARD_TYPES_AT_LEAST` folds
/// those of a graveyard, each then counted by its set bits.
#[inline(always)]
pub const fn type_bits(s: u128) -> u32 {
    ((s >> TYPES) & 0xFFFF) as u32
}

/// `s` with the field `bits` wide at `at` set to `v`.
#[inline(always)]
pub(super) fn set_field(s: &mut u128, at: u32, bits: u32, v: u64) {
    let m = ((1u128 << bits) - 1) << at;
    *s = (*s & !m) | (((v as u128) << at) & m);
}

/// The signature word of entry `e`.
#[inline(always)]
pub(super) fn of(e: &gx_state::store::d06_layers::ChEntry) -> u128 {
    u128::from_le_bytes(e.signature)
}
