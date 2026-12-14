//! `gx-scenario::dsl::words::faces`: `back "N"`, `half "N"` and `layout W`
//! (11 "Choosing a face"; CR 709, 712, 715, 716, 717, 719).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};

/// A def's other faces and layout.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FaceNames {
    /// Its other faces, by the names of other defs, in face order from 1:
    /// `back "N"` (a double-faced card's back, an Adventurer's inset) or
    /// `half "N"` twice (a split card's halves; 11 "Choosing a face").
    pub names: Vec<String>,
    /// Its layout word (`layout modal`): normal when absent.
    pub layout: Option<String>,
    /// `aftermath`: a split card whose right half has aftermath (CR 702.127a).
    pub aftermath: bool,
    /// `fuse`: a split card with fuse (CR 702.102a).
    pub fuse: bool,
    /// `meld-with "Partner" "Melded"`: meld pair partner and melded card defs (CR 713).
    pub meld: Option<(String, String)>,
    /// `melds "Melded"`: spell effect that melds its two targeted permanents into `"Melded"`.
    pub melds: Option<String>,
}

/// The layout words of `layout W` (gx-view `ce::part::layout`).
pub const LAYOUTS: [(&str, u8); 11] = [
    ("split", 1),
    ("flip", 2),
    ("transforming", 3),
    ("modal", 4),
    ("meld", 5),
    ("adventure", 6),
    ("prototype", 7),
    ("class", 8),
    ("omen", 10),
    ("prepare", 12),
    ("room", 13),
];

fn face(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.faces.names.push(c.string("a def name")?);
    Ok(())
}

fn layout(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let w = c.word("a layout word")?;
    if !LAYOUTS.iter().any(|(n, _)| *n == w) {
        return err(
            line,
            format!(
                "layout {w:?}: split, flip, transforming, modal, meld, adventure, prototype, class, omen, prepare or room"
            ),
        );
    }
    d.faces.layout = Some(w.to_string());
    Ok(())
}

fn aftermath(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.faces.aftermath = true;
    Ok(())
}

fn fuse(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.faces.fuse = true;
    Ok(())
}

fn meld_with(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let partner = c.string("a meld partner def name")?;
    let melded = c.string("a melded card def name")?;
    d.faces.meld = Some((partner, melded));
    Ok(())
}

fn melds(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.faces.melds = Some(c.string("a melded card def name")?);
    Ok(())
}

/// The face words.
pub const WORDS: &[Word] = &[
    Word {
        name: "back",
        parse: face,
        help: "back \"N\": the def of its back face",
    },
    Word {
        name: "half",
        parse: face,
        help: "half \"N\": the def of a split half",
    },
    Word {
        name: "aftermath",
        parse: aftermath,
        help: "aftermath: the right half of a split card has aftermath (CR 702.127a)",
    },
    Word {
        name: "fuse",
        parse: fuse,
        help: "fuse: a split card whose halves may be cast together from a hand (CR 702.102a)",
    },
    Word {
        name: "meld-with",
        parse: meld_with,
        help: "meld-with \"Partner\" \"Melded\": meld pair partner and combined card (CR 713)",
    },
    Word {
        name: "melds",
        parse: melds,
        help: "melds \"Melded\": melds its two targeted permanents into \"Melded\" (CR 701.42)",
    },
    Word {
        name: "layout",
        parse: layout,
        help: "layout W: split, flip, transforming, modal, meld, adventure, prototype, class, omen, prepare or room",
    },
];
