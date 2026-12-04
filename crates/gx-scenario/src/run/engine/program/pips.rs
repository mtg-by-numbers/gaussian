//! `gx-scenario::run::engine::program::pips`: a mana cost's pips. The costs
//! lane (107.4e hybrid, 107.4f Phyrexian) owns this file.

use gx_prog::spell::{FlexPip, GENERIC, Pips, SNOW};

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

/// Splits a cost's hybrid and Phyrexian symbols (`{W/U}`, `{2/R}`, `{B/P}`,
/// `{G/W/P}`; CR 107.4e, 107.4f) and its `{X}` symbols (CR 107.3a) from its
/// other symbols: the rest for [`pips`], the symbols in printed order, and
/// the number of `{X}`.
pub fn split_flex(m: &str) -> Result<(String, Vec<FlexPip>, u16), String> {
    let colour = |s: &str| match s {
        "W" => Ok(0),
        "U" => Ok(1),
        "B" => Ok(2),
        "R" => Ok(3),
        "G" => Ok(4),
        _ => Err(format!("hybrid part {s:?} is not a colour")),
    };
    let (mut rest, mut flex, mut x) = (String::new(), Vec::new(), 0);
    for sym in m.split('}').filter(|s| !s.is_empty()) {
        let sym = sym.trim_start_matches('{');
        if sym == "X" {
            x += 1;
            continue;
        }
        if !sym.contains('/') {
            rest.push_str(&format!("{{{sym}}}"));
            continue;
        }
        let parts: Vec<&str> = sym.split('/').collect();
        flex.push(match parts.as_slice() {
            ["2", c] => FlexPip::two_generic(colour(c)?),
            [c, "P"] => FlexPip::phyrexian(colour(c)?),
            [a, b, "P"] => FlexPip::hybrid_phyrexian(colour(a)?, colour(b)?),
            [a, b] => FlexPip::hybrid(colour(a)?, colour(b)?),
            _ => return Err(format!("mana symbol {{{sym}}} is not built yet")),
        });
    }
    Ok((rest, flex, x))
}
