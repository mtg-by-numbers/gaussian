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
/// All creatures able to block the object do so (CR 509.1c): bit 1 of [`SPARE`].
pub const SPARE_LURE: u32 = SPARE + 1;
/// Status: 16 bits.
pub const STATUS: u32 = SPARE + 8;
/// Keywords: 48 bits.
pub const KEYWORDS: u32 = STATUS + 16;
const _: () = assert!(KEYWORDS + 48 == 128);
const _: () = assert!(KEYWORDS == super::kw::AT);

/// Field `bits` wide at `at` of the signature word `s`.
pub(super) fn field(s: u128, at: u32, bits: u32) -> u64 {
    ((s >> at) & ((1u128 << bits) - 1)) as u64
}

/// `s` with the field `bits` wide at `at` set to `v`.
pub(super) fn set_field(s: &mut u128, at: u32, bits: u32, v: u64) {
    let m = ((1u128 << bits) - 1) << at;
    *s = (*s & !m) | (((v as u128) << at) & m);
}

/// The signature word of entry `e`.
pub(super) fn of(e: &gx_state::store::d06_layers::ChEntry) -> u128 {
    u128::from_le_bytes(e.signature)
}
