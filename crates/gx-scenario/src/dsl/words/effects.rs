//! `gx-scenario::dsl::words::effects`: `effect ...`: one continuous
//! effect the spell makes, until end of turn (w7-effect; CR 611.2).

use super::Word;
use super::ability::{FilterWords, filter_words};
use super::statics::{SubOp, pump};
use crate::dsl::{Cur, Def, Problem, Where, err};

/// `play-free N "FILTER"`: cast `count` cards from hand matching `filter`
/// without paying their mana costs during resolution (CR 608.2g, 118.9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayFree {
    /// How many cards to cast (currently 1).
    pub count: u8,
    /// Candidate filter (defaults to cards you own in your hand).
    pub filter: FilterWords,
}

/// A def's `effect` and `play-free` words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EffectWords {
    /// `effect ...`: one continuous effect its spell makes (CR 611.2).
    pub list: Vec<SubEffect>,
    /// `play-free N "FILTER"`: cast cards during resolution without paying (CR 608.2g, 118.9).
    pub play_free: Option<PlayFree>,
}

/// Whom an `effect` affects (w7-effect; CR 611.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectScope {
    /// `target`: the spell's first target.
    Target,
    /// `each-yours`: the permanents of its filter its controller controls,
    /// fixed as it resolves.
    EachYours,
    /// `each`: every permanent of its filter, fixed as it resolves.
    Each,
}

/// One `effect` word: a change until end of turn (CR 611.2a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubEffect {
    /// `pump` or `grant` (as `static`'s).
    pub op: SubOp,
    /// `control`: its controller (or `control_seat` when set) controls the object (CR 613.1b).
    pub control: bool,
    /// Optional explicit seat for `effect control pN SCOPE eot` (0-based seat index).
    pub control_seat: Option<u8>,
    /// Whom.
    pub scope: EffectScope,
}

/// `effect pump +P/+T|grant KEYWORD|control [SEAT] SCOPE eot`.
fn sub_effect(c: &mut Cur<'_>) -> Result<SubEffect, Problem> {
    let line = c.line;
    let (op, control, control_seat) = match c.word("pump, grant or control")? {
        "pump" => (pump(line, c.word("+P/+T")?)?, false, None),
        "grant" => {
            let k = c.word("a keyword name (first-strike)")?;
            let Some(bit) = super::face::keyword(k) else {
                return err(line, format!("effect grant {k:?}"));
            };
            (SubOp::Grant(bit), false, None)
        }
        "control" => {
            let seat = c
                .peek_word()
                .and_then(|w| w.strip_prefix('p')?.parse::<u8>().ok())
                .filter(|&n| (1..=8).contains(&n))
                .map(|n| {
                    c.i += 1;
                    n - 1
                });
            (SubOp::Pump(0, 0), true, seat)
        }
        w => return err(line, format!("effect {w:?}")),
    };
    let scope = match c.word("an effect scope (target, each-yours, each)")? {
        "target" => EffectScope::Target,
        "each-yours" => EffectScope::EachYours,
        "each" => EffectScope::Each,
        w => return err(line, format!("effect scope {w:?}")),
    };
    if c.word("a duration (eot)")? != "eot" {
        return err(line, "an effect lasts until end of turn: eot");
    }
    Ok(SubEffect {
        op,
        control,
        control_seat,
        scope,
    })
}

fn effect(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.effects.list.push(sub_effect(c)?);
    Ok(())
}

/// `play-free N "FILTER"`: cast `N` cards from hand without paying (CR 608.2g, 118.9).
fn play_free(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let count = c.uint("a card count")?;
    if count != 1 {
        return err(line, "play-free count must be 1");
    }
    let mut filter = filter_words(line, &c.string("filter words")?)?;
    if filter.zone == 0 {
        filter.zone = 2;
    }
    if !filter.wheres.iter().any(|w| {
        matches!(
            w,
            Where::YouOwn | Where::YouControl | Where::OpponentControls
        )
    }) {
        filter.wheres.push(Where::YouOwn);
    }
    d.effects.play_free = Some(PlayFree { count: 1, filter });
    Ok(())
}

/// The effect words.
pub const WORDS: &[Word] = &[
    Word {
        name: "effect",
        parse: effect,
        help: "effect OP SCOPE eot: a continuous effect (CR 611.2)",
    },
    Word {
        name: "play-free",
        parse: play_free,
        help: "play-free N \"FILTER\": cast N cards from hand without paying (CR 608.2g, 118.9)",
    },
];
