//! `gx-scenario::dsl::words::player_rule`: the `player-rule` card-table word:
//! a rule whose subject is a seat (CR 402.2, 305.2, 601.3e, 702.11c). The
//! engine reads it in `run::engine::program::player_rule`.

use super::ability::filter_words;
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// One `player-rule` word (CR 402.2, 305.2, 601.3e, 702.11c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleWord {
    /// `no-max-hand`: its controller has no maximum hand size (CR 402.2).
    NoMaxHand,
    /// `extra-lands N`: its controller may play N more lands each turn
    /// (CR 305.2).
    ExtraLands(u8),
    /// `flash-for "FILTER"`: its controller may cast the spells the filter
    /// passes as though they had flash (CR 601.3e, 702.8a).
    FlashFor(super::ability::FilterWords),
    /// `hexproof`: its controller has hexproof (CR 702.11c).
    Hexproof,
}

/// What the `player-rule` group's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PlayerRuleWords {
    /// `player-rule ...`: its rules whose subject is its controller.
    pub rules: Vec<RuleWord>,
}

/// `player-rule no-max-hand|extra-lands N|flash-for "FILTER"|hexproof`
/// (CR 402.2, 305.2, 601.3e, 702.11c).
fn player_rule(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let rule = match c.word("no-max-hand, extra-lands, flash-for or hexproof")? {
        "no-max-hand" => RuleWord::NoMaxHand,
        "extra-lands" => {
            let w = c.word("a land count")?;
            let n = w.parse::<u8>().ok().filter(|n| *n > 0).ok_or(Problem {
                line,
                msg: format!("player-rule extra-lands {w:?}: 1 or more"),
            })?;
            RuleWord::ExtraLands(n)
        }
        "flash-for" => RuleWord::FlashFor(filter_words(line, &c.string("a spell filter")?)?),
        "hexproof" => RuleWord::Hexproof,
        w => return err(line, format!("player-rule {w:?}")),
    };
    d.player_rule.rules.push(rule);
    Ok(())
}

/// At most four player rules (the engine's `gx_prog::player_rule::MAX_PER_FACE`).
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.player_rule.rules.len() > gx_prog::player_rule::MAX_PER_FACE {
        return err(line, "a def has at most 4 player rules");
    }
    Ok(())
}

/// The player-rule words.
pub const WORDS: &[Word] = &[Word {
    name: "player-rule",
    parse: player_rule,
    help: "player-rule no-max-hand|extra-lands N|flash-for \"FILTER\"|hexproof: a rule of its controller (CR 402.2, 305.2, 601.3e, 702.11c)",
}];
