//! `gx-scenario::dsl::words::face`: printed face words: `keywords`,
//! `colour`, `protection` and `landwalk` (02 "Keyword bits"; CR 105.1,
//! 702.16a, 702.14a).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err, is_mana};

/// A def's keyword and colour words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FaceWords {
    /// Printed keyword bits (02 "Keyword bits"): `keywords K...`.
    pub keywords: u64,
    /// `colour C...`: its colours, W U B R G bits (CR 105.1).
    pub colours: u8,
    /// `protection C...` or `protection everything` (CR 702.16a, 702.16j).
    pub protection: u8,
    /// `protection-from "FILTER"`: protection from what the filter matches
    /// (a subtype, card type or mana value; CR 702.16a), one per word.
    pub protection_filters: Vec<super::ability::FilterWords>,
    /// `landwalk TYPE`: landwalk for that basic land type (CR 702.14a),
    /// Plains, Island, Swamp, Mountain, Forest at bits 0 to 4.
    pub landwalk: u8,
    /// `ward MANA`: printed ward mana cost (CR 702.21a).
    pub ward: Option<String>,
    /// `ward-life N`: printed "ward - pay N life" (CR 702.21a, 119.4), 0 none.
    pub ward_life: u8,
    /// `hexproof-from ...`: colours mask (CR 702.11d).
    pub hexproof_from_colours: u8,
    /// `hexproof-from ...`: card-type bits mask (CR 702.11d).
    pub hexproof_from_types: u16,
    /// `trample-over-planeswalkers`: printed trample over planeswalkers (CR 702.19c).
    pub trample_over_planeswalkers: bool,
    /// `toxic N`: printed total toxic value (CR 702.164a, 702.164b; instances add).
    pub toxic: u8,
}

/// A keyword's mask by its scenario word: 02-signature's `[[keyword]]`
/// name with `_` written `-` (`first-strike`).
pub fn keyword(w: &str) -> Option<u64> {
    use gx_view::chars::kw;
    let i = kw::NAMES.iter().position(|n| n.replace('_', "-") == w)?;
    1u64.checked_shl(u32::try_from(i).ok()?)
}

/// The colour bits of `W U B R G` words (02-signature order), at least one.
pub(crate) fn colour_words(c: &mut Cur<'_>, what: &str) -> Result<u8, Problem> {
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

fn chooses_colour(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if !c.done() {
        return err(c.line, "chooses-colour takes no argument");
    }
    d.chooses_colour = true;
    Ok(())
}

fn protection(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if c.peek_word() == Some("everything") {
        c.i += 1;
        d.face.protection |= gx_view::chars::PROTECTION_EVERYTHING;
    } else {
        d.face.protection |= colour_words(c, "protection")?;
    }
    d.face.keywords |= keyword("protection").unwrap_or(0);
    Ok(())
}

fn protection_from(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let f = super::ability::filter_words(c.line, &c.string("protection filter words")?)?;
    d.face.protection_filters.push(f);
    d.face.keywords |= keyword("protection").unwrap_or(0);
    Ok(())
}

fn ward(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("a ward mana cost")?;
    if !is_mana(m) {
        return err(line, format!("ward: bad mana cost {m:?}"));
    }
    d.face.ward = Some(m.to_string());
    d.face.keywords |= keyword("ward").unwrap_or(0);
    Ok(())
}

fn ward_life(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a ward life amount (1..=15)")?;
    let Some(n) = u8::try_from(n).ok().filter(|&v| (1..=15).contains(&v)) else {
        return err(line, format!("ward-life {n}: expected 1..=15"));
    };
    d.face.ward_life = n;
    d.face.keywords |= keyword("ward").unwrap_or(0);
    Ok(())
}

fn hexproof_from(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let mut any = false;
    while let Some(w) = c.peek_word() {
        if let Some(i) = ["W", "U", "B", "R", "G"].iter().position(|k| *k == w) {
            c.i += 1;
            d.face.hexproof_from_colours |= 1 << i;
            any = true;
        } else if let Some(i) = crate::dsl::def::TYPES.iter().position(|t| *t == w) {
            c.i += 1;
            d.face.hexproof_from_types |= 1u16 << i;
            any = true;
        } else {
            break;
        }
    }
    if !any {
        return err(
            c.line,
            "hexproof-from: at least one colour (W U B R G) or card type",
        );
    }
    d.face.keywords |= keyword("hexproof-from").unwrap_or(0);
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

fn trample_over_planeswalkers(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.face.trample_over_planeswalkers = true;
    d.face.keywords |= keyword("trample").unwrap_or(0);
    Ok(())
}

fn toxic(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a toxic value (1..=255)")?;
    let Some(n) = u8::try_from(n).ok().filter(|&v| v >= 1) else {
        return err(line, format!("toxic {n}: expected 1..=255"));
    };
    d.face.toxic = d.face.toxic.saturating_add(n);
    d.face.keywords |= keyword("toxic").unwrap_or(0);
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
        name: "chooses-colour",
        parse: chooses_colour,
        help: "chooses-colour: a commander that chooses a colour before the game (CR 903.4b)",
    },
    Word {
        name: "protection-from",
        parse: protection_from,
        help: "protection-from \"FILTER\": protection from a subtype, card type or mana value (CR 702.16a)",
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
    Word {
        name: "ward",
        parse: ward,
        help: "ward MANA: ward mana cost (CR 702.21a)",
    },
    Word {
        name: "ward-life",
        parse: ward_life,
        help: "ward-life N: ward - pay N life (CR 702.21a, 119.4)",
    },
    Word {
        name: "hexproof-from",
        parse: hexproof_from,
        help: "hexproof-from Q...: hexproof from colours or card types (CR 702.11d)",
    },
    Word {
        name: "trample-over-planeswalkers",
        parse: trample_over_planeswalkers,
        help: "trample-over-planeswalkers: excess past a planeswalker's loyalty to its controller (CR 702.19c)",
    },
    Word {
        name: "toxic",
        parse: toxic,
        help: "toxic N: combat damage to a player gives N poison counters (CR 702.164a)",
    },
];
