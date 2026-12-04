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
    /// `double-size N "FILTER"`: double the size of the listed permanents (CR 613.4c).
    pub double_size: Option<DoubleSize>,
}

/// `double-size N "FILTER"`: a continuous effect until end of turn that makes
/// each affected permanent's power and toughness twice the size the earlier
/// effects made them (CR 611.2a, 613.4c, 613.8b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoubleSize {
    /// How many times the size doubles (currently 1).
    pub count: u8,
    /// The affected permanents.
    pub filter: FilterWords,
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
    /// `eoc`: until end of combat (CR 500.5a), not until end of turn (611.2a).
    pub eoc: bool,
}

/// `effect pump +P/+T|grant KEYWORD|control [SEAT] SCOPE eot|eoc`.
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
    let eoc = match c.word("a duration (eot or eoc)")? {
        "eot" => false,
        "eoc" => true,
        w => {
            return err(
                line,
                format!("an effect lasts until end of turn or combat: eot or eoc, not {w:?}"),
            );
        }
    };
    Ok(SubEffect {
        op,
        control,
        control_seat,
        scope,
        eoc,
    })
}

fn effect(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.effects.list.push(sub_effect(c)?);
    Ok(())
}

/// `play-free N "FILTER"`: cast `N` cards in hand without paying (CR 608.2g, 118.9).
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

/// `double-size N "FILTER"`: a continuous effect that doubles each affected
/// permanent's power and toughness until end of turn (CR 611.2a, 613.4c).
fn double_size(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.effects.double_size.is_some() {
        return err(line, "a def has at most one double-size word");
    }
    let count = c.uint("a doubling count")?;
    if count != 1 {
        return err(line, "double-size count must be 1");
    }
    let filter = filter_words(line, &c.string("filter words")?)?;
    // The set the effect is fixed over is the routine's first filter
    // (CR 611.2c), so it goes first and the parts read it as `s0`'s source.
    d.filters.insert(0, filter.clone());
    d.effects.list.push(SubEffect {
        op: SubOp::Double,
        control: false,
        control_seat: None,
        scope: EffectScope::EachYours,
        eoc: false,
    });
    d.effects.double_size = Some(DoubleSize { count: 1, filter });
    Ok(())
}

/// The effect words.
pub const WORDS: &[Word] = &[
    Word {
        name: "effect",
        parse: effect,
        help: "effect OP SCOPE eot|eoc: a continuous effect until end of turn or combat (CR 611.2, 500.5a)",
    },
    Word {
        name: "play-free",
        parse: play_free,
        help: "play-free N \"FILTER\": cast N cards from hand without paying (CR 608.2g, 118.9)",
    },
    Word {
        name: "double-size",
        parse: double_size,
        help: "double-size N \"FILTER\": double the P/T of N times the listed permanents (CR 613.4c)",
    },
];
