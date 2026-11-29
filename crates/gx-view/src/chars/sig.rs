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
/// Status: 16 bits.
pub const STATUS: u32 = SPARE + 8;
/// Keywords: 48 bits.
pub const KEYWORDS: u32 = STATUS + 16;
const _: () = assert!(KEYWORDS + 48 == 128);
const _: () = assert!(KEYWORDS == super::kw::AT);
