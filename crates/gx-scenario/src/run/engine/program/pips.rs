//! `gx-scenario::run::engine::program::pips`: a mana cost's pips. The costs
//! lane (107.4e hybrid, 107.4f Phyrexian) owns this file.

use gx_prog::spell::{GENERIC, Pips, SNOW};

/// A mana cost's pips (WUBRG C, snow, generic): `{N}` is generic.
pub fn pips(m: &str, generic_is_colourless: bool) -> Result<Pips, String> {
    let mut p: Pips = [0; 8];
    for sym in m.split('}').filter(|s| !s.is_empty()) {
        let sym = sym.trim_start_matches('{');
        let (i, n) = match sym {
            "W" => (0, 1),
            "U" => (1, 1),
            "B" => (2, 1),
            "R" => (3, 1),
            "G" => (4, 1),
            "C" => (5, 1),
            "S" => (SNOW, 1),
            _ => match sym.parse::<u8>() {
                Ok(n) if generic_is_colourless => (5, n),
                Ok(n) => (GENERIC, n),
                Err(_) => return Err(format!("mana symbol {{{sym}}} is not built yet")),
            },
        };
        p[i] = p[i].saturating_add(n);
    }
    Ok(p)
}
