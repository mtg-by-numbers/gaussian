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
}

/// The layout words of `layout W` (gx-view `ce::part::layout`).
pub const LAYOUTS: [(&str, u8); 10] = [
    ("split", 1),
    ("flip", 2),
    ("transforming", 3),
    ("modal", 4),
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
                "layout {w:?}: split, flip, transforming, modal, adventure, prototype, class, omen, prepare or room"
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
        name: "layout",
        parse: layout,
        help: "layout W: split, flip, transforming, modal, adventure, prototype, class, omen, prepare or room",
    },
];
