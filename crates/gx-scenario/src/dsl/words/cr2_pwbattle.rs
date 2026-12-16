//! `gx-scenario::dsl::words::cr2_pwbattle`: the `pwbattle` lane's card-table
//! words (CR 209.1, 210.1, 306.5b, 310.4b).
//!
//! - `loyalty N`: printed loyalty, entering with N loyalty counters (CR 209.1, 306.5b).
//! - `defense N`: printed defense, entering with N defense counters (CR 210.1, 310.4b).
//! - `enters-with KIND N|x`: it enters with N counters of KIND, or X of them
//!   (CR 614.1c, 122.6, 107.3m).
//! - `enters-with-per-in-graveyard KIND "SUBTYPE"`: it enters with a counter of
//!   KIND for each card of that subtype in its controller's graveyard,
//!   counted as it enters (CR 614.1c, 122.6, 614.12).
//! - `grant-entry "SUBTYPE"|TYPE|chosen|any N [per "SUBTYPE"]`: other
//!   permanents of that subtype (a quoted name), of that card type (a bare
//!   card-type word), of the creature type the permanent chose as it entered
//!   (`chosen`, with `enters-choose-type`; CR 607.2), or any other permanent
//!   (`any`) entering under its controller's control enter with N +1/+1
//!   counters, or N per phased-in permanent of the second subtype they already
//!   control (CR 614.1c, 614.12, 122.6).
//!
//! `Def::cr2_pwbattle` ([`Cr2PwbattleWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_pwbattle`. Parsing is tooling: it
//! allocates.

use super::{Def, Problem, Word};
use crate::dsl::Cur;

/// What the `pwbattle` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2PwbattleWords {
    /// `loyalty N`: printed loyalty, entering with N loyalty counters (CR 209.1, 306.5b).
    pub loyalty: Option<u8>,
    /// `defense N`: printed defense, entering with N defense counters (CR 210.1, 310.4b).
    pub defense: Option<u8>,
    /// `enters-with KIND N|x`: (kind name, count; `None` for the spell's X),
    /// at most two per def (CR 614.1c, 122.6, 107.3m).
    pub enters_with: Vec<(String, Option<u8>)>,
    /// `transforms-with KIND N`: (kind name, count), at most two per def
    /// (CR 701.27i, 701.28a).
    pub transforms_with: Vec<(String, u8)>,
    /// `enters-with-per-in-graveyard KIND "SUBTYPE"`: (kind name, counted
    /// subtype), counter pair 0 counting the controller's graveyard cards of
    /// that subtype as it enters (CR 614.1c, 122.6, 614.12).
    pub enters_with_per_yard: Option<(String, String)>,
    /// `enters-tapped`: it enters tapped, no `Tap` event (CR 614.1d).
    pub enters_tapped: bool,
    /// `enters-tapped-unless-opponents N`: it enters tapped unless its
    /// controller has N or more opponents in the game (CR 614.1c, 102.2).
    pub tapped_unless_opponents: Option<u8>,
    /// `enters-tapped-unless-reveal "SUBTYPE"`: its controller may reveal a
    /// SUBTYPE card from their hand as it enters; it enters tapped when they
    /// have none or decline (CR 614.1c, 614.12, 701.20a, 118.12).
    pub tapped_unless_reveal: Option<String>,
    /// `grant-entry "SUBTYPE"|TYPE|chosen|any N [per "SUBTYPE"]`: (what the
    /// entering object must be, count, optional counted subtype), always
    /// +1/+1 counters (CR 614.1c, 614.12).
    pub grant_entries: Vec<(GrantOn, u8, Option<String>)>,
    /// `enters-as-size P/T P/T`: the two sizes its controller chooses between
    /// as it enters; the chosen one is its base power and toughness
    /// (CR 208.2b, 614.12a).
    pub enters_as_size: Option<[(i16, i16); 2]>,
    /// `daybound` or `nightbound`: the face carries that keyword, 1 or 2
    /// (`gx_prog::enter::bound`; CR 702.145a); 0 for neither.
    pub bound: u8,
}

/// What a `grant-entry` def's entering object must be (CR 614.1c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantOn {
    /// It has this subtype (a quoted name).
    Subtype(String),
    /// Its card types meet this 02-signature mask (a bare card-type word);
    /// 0 (`any`) is any permanent.
    Types(u16),
    /// It has the creature type this permanent chose as it entered (`chosen`;
    /// CR 607.2, 205.3m): the grant reads the granter's mark, not a subtype.
    Chosen,
}

/// A non-negative counter count fitting in `u8` (`Entry::counters`).
fn count(c: &mut Cur<'_>, what: &str) -> Result<u8, Problem> {
    let line = c.line;
    let n = c.uint(what)?;
    u8::try_from(n).map_err(|_| Problem {
        line,
        msg: format!("{what} {n}: at most 255"),
    })
}

fn loyalty(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.loyalty = Some(count(c, "a loyalty number")?);
    Ok(())
}

fn defense(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.defense = Some(count(c, "a defense number")?);
    Ok(())
}

fn enters_with(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let kind = c.word("a counter kind")?.to_string();
    let n = if c.peek_word() == Some("x") {
        c.i += 1;
        None
    } else {
        Some(count(c, "an enters-with count")?)
    };
    d.cr2_pwbattle.enters_with.push((kind, n));
    Ok(())
}

fn transforms_with(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let kind = c.word("a counter kind")?.to_string();
    let n = count(c, "a transforms-with count")?;
    d.cr2_pwbattle.transforms_with.push((kind, n));
    Ok(())
}

fn enters_with_per_yard(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let kind = c.word("a counter kind")?.to_string();
    let subtype = c.string("a counted subtype")?;
    d.cr2_pwbattle.enters_with_per_yard = Some((kind, subtype));
    Ok(())
}

fn enters_as_size(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let a = size(c, "a P/T")?;
    let b = size(c, "a second P/T")?;
    if a == b {
        return Err(Problem {
            line: c.line,
            msg: "enters-as-size: the two sizes must differ".into(),
        });
    }
    d.cr2_pwbattle.enters_as_size = Some([a, b]);
    Ok(())
}

/// A `P/T` word of an `enters-as-size`.
fn size(c: &mut Cur<'_>, what: &str) -> Result<(i16, i16), Problem> {
    let w = c.word(what)?;
    match w.split_once('/').map(|(p, t)| (p.parse(), t.parse())) {
        Some((Ok(p), Ok(t))) => Ok((p, t)),
        _ => Err(Problem {
            line: c.line,
            msg: format!("{what}: {w:?} is no P/T"),
        }),
    }
}

fn daybound(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.bound = 1;
    Ok(())
}

fn nightbound(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.bound = 2;
    Ok(())
}

fn enters_tapped(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.enters_tapped = true;
    Ok(())
}

fn tapped_unless_opponents(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.tapped_unless_opponents = Some(count(c, "an opponents count")?);
    Ok(())
}

fn tapped_unless_reveal(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_pwbattle.tapped_unless_reveal = Some(c.string("a subtype to reveal")?);
    Ok(())
}

fn grant_entry(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let on = match c.peek_word() {
        Some("any") => {
            c.i += 1;
            GrantOn::Types(0)
        }
        Some("chosen") => {
            c.i += 1;
            GrantOn::Chosen
        }
        Some(w) => {
            let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == w) else {
                return Err(Problem {
                    line: c.line,
                    msg: format!("grant-entry {w:?}: a quoted subtype, a card type, chosen or any"),
                });
            };
            c.i += 1;
            GrantOn::Types(1 << i)
        }
        None => GrantOn::Subtype(c.string("a granted subtype")?),
    };
    let n = count(c, "a grant-entry count")?;
    let per = if c.peek_word() == Some("per") {
        c.i += 1;
        Some(c.string("a counted subtype")?)
    } else {
        None
    };
    d.cr2_pwbattle.grant_entries.push((on, n, per));
    Ok(())
}

/// The `pwbattle` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "loyalty",
        parse: loyalty,
        help: "loyalty N: enters with N loyalty counters (CR 209.1, 306.5b)",
    },
    Word {
        name: "defense",
        parse: defense,
        help: "defense N: enters with N defense counters (CR 210.1, 310.4b)",
    },
    Word {
        name: "enters-with",
        parse: enters_with,
        help: "enters-with KIND N|x: enters with N (or X) counters of KIND (CR 614.1c, 122.6, 107.3m)",
    },
    Word {
        name: "transforms-with",
        parse: transforms_with,
        help: "transforms-with KIND N: as it transforms, it gets N counters of KIND (CR 701.27i, 701.28a)",
    },
    Word {
        name: "enters-with-per-in-graveyard",
        parse: enters_with_per_yard,
        help: "enters-with-per-in-graveyard KIND \"SUBTYPE\": enters with a counter of KIND for each SUBTYPE card in its controller's graveyard (CR 614.1c, 122.6, 614.12)",
    },
    Word {
        name: "enters-as-size",
        parse: enters_as_size,
        help: "enters-as-size P/T P/T: its controller chooses one as it enters, and it is the base power and toughness (CR 208.2b, 614.12a)",
    },
    Word {
        name: "daybound",
        parse: daybound,
        help: "daybound: the face is a daybound face (CR 702.145a): it enters transformed at night, and only day and night turn it over",
    },
    Word {
        name: "nightbound",
        parse: nightbound,
        help: "nightbound: the face is a nightbound face (CR 702.145a)",
    },
    Word {
        name: "enters-tapped",
        parse: enters_tapped,
        help: "enters-tapped: it enters tapped, with no Tap event (CR 614.1d)",
    },
    Word {
        name: "enters-tapped-unless-opponents",
        parse: tapped_unless_opponents,
        help: "enters-tapped-unless-opponents N: it enters tapped unless its controller has N or more opponents still in the game (CR 614.1c, 102.2, 102.3)",
    },
    Word {
        name: "enters-tapped-unless-reveal",
        parse: tapped_unless_reveal,
        help: "enters-tapped-unless-reveal \"SUBTYPE\": its controller may reveal a SUBTYPE card from their hand as it enters, else it enters tapped (CR 614.1c, 614.12, 701.20a, 118.12)",
    },
    Word {
        name: "grant-entry",
        parse: grant_entry,
        help: "grant-entry \"SUBTYPE\"|TYPE|chosen|any N [per \"SUBTYPE\"]: other permanents of SUBTYPE (or card TYPE, of the type it chose, or any) enter with +1/+1 counters (CR 614.1c, 614.12, 122.6)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `pwbattle` lane adds; the
/// engine maps each in `run::engine::program::cr2_pwbattle::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `pwbattle` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
