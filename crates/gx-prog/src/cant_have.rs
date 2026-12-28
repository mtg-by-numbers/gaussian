//! `gx-prog::cant_have`: the keywords an effect can stop an object from having or gaining
//! (CR 113.11), and their one-byte code.
//!
//! A static that says "can't have or gain [keyword]" is a layer-6 `RemoveKeywords` part whose
//! argument has [`CANT_HAVE`]; it applies after every other effect of its layer. The effect of a
//! resolving spell or ability that would give the keyword to such an object leaves it out for good:
//! its record names what it leaves out by [`code`].
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Can't have or gain").

use crate::op::d02_ir_program_filters::signature_keywords as kw;

/// Bit of a `RemoveKeywords` part's argument, above the 48 keyword bits: the objects can't have or
/// gain the keywords either.
pub const CANT_HAVE: u64 = 1 << 63;

/// The keywords by the bit of their code. The code is saved: only append. Hexproof stands for every
/// "hexproof from [quality]" too (CR 702.11e).
const KINDS: [u64; 5] = [
    kw::FLYING,
    kw::FIRST_STRIKE,
    kw::DEATHTOUCH,
    kw::HEXPROOF | kw::HEXPROOF_FROM,
    kw::TRAMPLE,
];

/// The code of the keywords in `bits` that an effect can bar: a bit for each.
pub fn code(bits: u64) -> u8 {
    let kinds = KINDS.iter().enumerate();
    kinds.fold(0, |c, (i, k)| c | u8::from(bits & k != 0) << i)
}

/// The keyword bits `code` names.
pub fn bits(code: u8) -> u64 {
    let named = KINDS.iter().enumerate().filter(|(i, _)| code >> i & 1 != 0);
    named.fold(0, |b, (_, k)| b | k)
}
