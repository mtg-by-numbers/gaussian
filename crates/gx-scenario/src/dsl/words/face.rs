//! `gx-scenario::dsl::words::face`: printed face words: `keywords`,
//! `colour`, `protection` and `landwalk` (02 "Keyword bits"; CR 105.1,
//! 702.16a, 702.14a).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};

/// A def's keyword and colour words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FaceWords {
    /// Printed keyword bits (02 "Keyword bits"): `keywords K...`.
    pub keywords: u64,
    /// `colour C...`: its colours, W U B R G bits (CR 105.1).
    pub colours: u8,
    /// `protection C...`: protection from those colours (CR 702.16a).
    pub protection: u8,
    /// `landwalk TYPE`: landwalk for that basic land type (CR 702.14a),
    /// Plains, Island, Swamp, Mountain, Forest at bits 0 to 4.
    pub landwalk: u8,
}

/// A keyword's mask by its scenario word: 02-signature's `[[keyword]]`
/// name with `_` written `-` (`first-strike`).
pub fn keyword(w: &str) -> Option<u64> {
    use gx_view::chars::kw;
    let i = kw::NAMES.iter().position(|n| n.replace('_', "-") == w)?;
    1u64.checked_shl(u32::try_from(i).ok()?)
}

/// The colour bits of `W U B R G` words (02-signature order), at least one.
pub(super) fn colour_words(c: &mut Cur<'_>, what: &str) -> Result<u8, Problem> {
    let mut bits = 0u8;
    while let Some(i) = c
        .peek_word()
        .and_then(|w| ["W", "U", "B", "R", "G"].iter().position(|k| *k == w))
    {
        c.i += 1;
        bits |= 1 << i;
    }
    if bits == 0 {
        return err(c.line, format!("{what}: at least one of W U B R G"));
    }
    Ok(bits)
}

fn keywords(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let mut any = false;
    while let Some(m) = c.peek_word().and_then(keyword) {
        c.i += 1;
        d.face.keywords |= m;
        any = true;
    }
    if !any {
        return err(c.line, "keywords: at least one keyword name (first-strike)");
    }
    Ok(())
}

fn colour(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.face.colours |= colour_words(c, "colour")?;
    Ok(())
}

fn protection(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.face.protection |= colour_words(c, "protection")?;
    d.face.keywords |= keyword("protection").unwrap_or(0);
    Ok(())
}

fn landwalk(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
    let line = c.line;
    let t = c.word("a basic land type")?;
    let Some(i) = BASICS.iter().position(|b| *b == t) else {
        return err(line, format!("landwalk {t:?}: a basic land type"));
    };
    d.face.landwalk |= 1 << i;
    d.face.keywords |= keyword("landwalk").unwrap_or(0);
    Ok(())
}

/// The face words.
pub const WORDS: &[Word] = &[
    Word {
        name: "keywords",
        parse: keywords,
        help: "keywords K...: printed keywords (first-strike)",
    },
    Word {
        name: "colour",
        parse: colour,
        help: "colour C...: its colours (CR 105.1)",
    },
    Word {
        name: "protection",
        parse: protection,
        help: "protection C...: protection from colours (CR 702.16a)",
    },
    Word {
        name: "landwalk",
        parse: landwalk,
        help: "landwalk TYPE: landwalk (CR 702.14a)",
    },
];
