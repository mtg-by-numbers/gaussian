//! `gx-scenario::dsl::words::repl`: `replacement ...`: a card's replacement
//! or prevention definition, served as `Program::repl_defs` so a scenario
//! uses a real card's definition rather than a stub (07 "Data"; CR 614.1,
//! 615.1).
//!
//! A word is either a named definition ([`NAMES`]: the two the M1 cards
//! carry) or the general form `replacement KIND ROUTINE ARG affected=WORD
//! [combat]`, whose fields fill one [`ReplDef`] the way the stub table fills
//! its own. A zone-move replacement needs its zone-move classes, which the
//! general form does not name: use a replacement stub for one.

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};
use gx_state::event::EventKind;
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

/// The replacement routines the general form names, by word.
const ROUTINES: &[(&str, u8)] = &[
    ("drop", routine::DROP),
    ("prevent", routine::PREVENT),
    ("multiply", routine::MULTIPLY),
    ("add", routine::ADD),
    ("redirect", routine::REDIRECT),
    ("repeat", routine::REPEAT),
    ("gain-instead", routine::GAIN_INSTEAD),
];

/// The event kinds the general form names, by word: every kind a replacement
/// can name but `ZoneMove`, which needs its zone-move classes.
const KINDS: &[(&str, EventKind)] = &[
    ("damage", EventKind::DamageDealt),
    ("draw", EventKind::Draw),
    ("gain-life", EventKind::GainLife),
    ("lose-life", EventKind::LoseLife),
    ("add-counters", EventKind::AddCounters),
    ("clear-damage", EventKind::ClearDamage),
    ("step-begin", EventKind::StepBegin),
    ("turn-begin", EventKind::TurnBegin),
    ("set-face", EventKind::SetFace),
    ("seat-leaves", EventKind::SeatLeaves),
    ("copy-stack", EventKind::CopyStack),
];

/// The affected and source relations the general form names, by word.
const FILTERS: &[(&str, u16)] = &[
    ("any", filter::ANY),
    ("source", filter::SELF),
    ("controller", filter::YOU),
    ("opponent", filter::OPPONENT),
];

/// One named definition: its word and the [`ReplDef`] it stands for.
pub struct Name {
    /// The word after `replacement`.
    pub name: &'static str,
    /// The definition it adds.
    pub def: ReplDef,
}

/// The named definitions: the M1 cards' own replacements (07 "Data").
pub const NAMES: &[Name] = &[
    // "Prevent all combat damage that would be dealt to this permanent"
    // (CR 615.1, 510.2): a prevention of the whole amount, affected source,
    // combat damage only.
    Name {
        name: "prevent-combat-damage-to-self",
        def: ReplDef {
            kind: EventKind::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        },
    },
    // "If you would gain life, you gain that much plus 1 instead"
    // (CR 614.1a): a modified event, affected the controller.
    Name {
        name: "gain-life-plus-one",
        def: ReplDef {
            kind: EventKind::GainLife,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 1),
            affected: filter::YOU,
            source: filter::ANY,
        },
    },
];

/// A def's replacement definitions, in printed order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ReplWords {
    /// `replacement ...`: one definition per word (CR 614.1, 615.1).
    pub defs: Vec<ReplDef>,
}

/// `replacement NAME` or `replacement KIND ROUTINE ARG affected=WORD [combat]`.
fn replacement(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let first = c.word("a replacement name or kind")?;
    if let Some(n) = NAMES.iter().find(|n| n.name == first) {
        d.repl.defs.push(n.def);
        return Ok(());
    }
    let Some(&(_, kind)) = KINDS.iter().find(|(w, _)| *w == first) else {
        return err(line, format!("unknown replacement {first:?}"));
    };
    let form = c.word("a routine (prevent, add, ...)")?;
    let Some(&(_, form)) = ROUTINES.iter().find(|(w, _)| *w == form) else {
        return err(line, format!("replacement {first:?} routine {form:?}"));
    };
    let arg = c.word("an amount or all")?;
    let arg = if arg == "all" {
        routine::ALL
    } else {
        let n: u16 = match arg.parse() {
            Ok(n) if n <= routine::ALL => n,
            _ => {
                return err(
                    line,
                    format!("replacement amount {arg:?} (0 to 4095, or all)"),
                );
            }
        };
        n
    };
    let affected = c.word("affected=source|controller|opponent|any")?;
    let Some(relation) = affected.strip_prefix("affected=") else {
        return err(line, format!("replacement relation {affected:?}"));
    };
    let Some(&(_, affected)) = FILTERS.iter().find(|(w, _)| *w == relation) else {
        return err(line, format!("replacement relation {relation:?}"));
    };
    let qualifier = if c.peek_word() == Some("combat") {
        c.i += 1;
        if kind != EventKind::DamageDealt {
            return err(line, format!("replacement {first:?} combat (damage only)"));
        }
        qual::COMBAT
    } else {
        qual::ANY
    };
    let prevent = form == routine::PREVENT;
    d.repl.defs.push(ReplDef {
        kind,
        zq: 0,
        qualifier,
        class: class::OTHER,
        flags: if prevent { flags::PREVENTION } else { 0 },
        routine: routine::code(form, arg),
        affected,
        source: filter::ANY,
    });
    Ok(())
}

/// The words of the group and their help.
pub const WORDS: &[Word] = &[Word {
    name: "replacement",
    parse: replacement,
    help: "replacement prevent-combat-damage-to-self | gain-life-plus-one | KIND ROUTINE ARG affected=WORD [combat]",
}];
