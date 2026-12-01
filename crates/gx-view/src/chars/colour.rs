//! The signature colour byte (02-signature `colours`, CR 105.2).

/// The signature colour byte from colours `c`: the WUBRG bits 0 to 4 as
/// given, bit 5 (colourless) iff none, bit 6 (multicoloured) iff two or more
/// (02-signature `colours`, CR 105.2).
pub const fn colour_byte(c: u64) -> u64 {
    let wubrg = c & 0x1f;
    let mut b = wubrg;
    if wubrg == 0 {
        b |= 1 << 5;
    }
    if wubrg.count_ones() >= 2 {
        b |= 1 << 6;
    }
    b
}
