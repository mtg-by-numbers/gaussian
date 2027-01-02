//! `gx-scenario::dsl::words::player_rule`: the `player-rule` and
//! `cant-be-countered` card-table words: a rule whose subject is a seat
//! (CR 402.2, 305.2, 601.3e, 702.11c) and a spell that can't be countered
//! (CR 101.2). The engine reads them in `run::engine::program::player_rule`.

use super::ability::Owner;
use super::ability::filter_words;
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// One `player-rule` word (CR 402.2, 305.2, 601.3e, 702.11c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleWord {
    /// `no-max-hand`: its controller has no maximum hand size (CR 402.2).
    NoMaxHand,
    /// `lost-mana-costs-life`: each player loses life for the unspent mana they lose (CR 106.4, 119.3).
    LostManaCostsLife,
    /// `player-rule no-max-hand|lost-mana-costs-life|extra-lands N|flash-for \"FILTER\"|hexproof|play-from-top \"FILTER\" [look] [any-mana|any-colour] [grant-haste]|cast-from-hand-free \"FILTER\"|play-from-grave-per-type: a rule of its controller (CR 402.2, 305.2, 601.3, 601.3e, 702.11c)`: its controller may play N more lands each turn
    /// (CR 305.2).
    ExtraLands(u8),
    /// `flash-for "FILTER"`: its controller may cast the spells the filter
    /// passes as though they had flash (CR 601.3e, 702.8a).
    FlashFor(super::ability::FilterWords),
    /// `hexproof`: its controller has hexproof (CR 702.11c).
    Hexproof,
    /// `play-from-top "FILTER" [look] [any-mana|any-colour]`: its controller may
    /// cast the spells the filter passes from the top of its library, look at
    /// that card any time and spend mana of any type (or of any colour, which
    /// does not pay {C}) on them (CR 601.3, 401.5, 609.4b, 107.4c).
    PlayFromTop {
        /// The spells it covers.
        filter: super::ability::FilterWords,
        /// The top card may be looked at any time.
        look: bool,
        /// Mana of any type may be spent.
        any_mana: bool,
        /// Mana of any colour may be spent, not {C}.
        any_colour: bool,
        /// A creature spell cast this way gains haste until end of turn
        /// (CR 611.2c).
        grant_haste: bool,
    },
    /// `cast-from-hand-free "FILTER"`: its controller may cast the spells the
    /// filter passes from its hand without paying their mana costs (CR 118.9).
    CastFromHandFree(super::ability::FilterWords),
    /// `play-from-grave-per-type`: each turn its controller may play a land and
    /// cast one permanent spell of each permanent type from its graveyard
    /// (CR 305.2, 601.3).
    PlayFromGravePerType,
    /// `play-lands-from-grave "FILTER"`: its controller may play, from its
    /// graveyard, the land cards the filter passes, as the turn's land plays
    /// (CR 305.1, 305.2).
    PlayLandsFromGrave(super::ability::FilterWords),
    /// `play-limited grave|hand|top "FILTER" [free] [your-turn]`: once each
    /// turn its controller may cast one spell the filter passes from the zone
    /// (CR 118.9, 601.3, 514.2).
    PlayLimited {
        /// `gx_prog::player_rule::limited` zone bit.
        zone: u8,
        /// The spells it covers.
        filter: super::ability::FilterWords,
        /// Without paying the mana cost.
        free: bool,
        /// Only on the controller's turns.
        your_turn: bool,
    },
    /// `spend-any-type "FILTER"`: its controller may spend mana as though it
    /// were mana of any type to cast the spells the filter passes (CR 609.4b).
    SpendAnyType(super::ability::FilterWords),
    /// `retain-mana COLOUR`: its controller's unspent mana of the colour does
    /// not empty as steps and phases end (CR 500.5, 106.4); the payload is
    /// the colour's mana type (W U B R G as 0 to 4).
    RetainMana(u8),
}

/// What the `player-rule` group's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PlayerRuleWords {
    /// `player-rule ...`: its rules whose subject is its controller.
    pub rules: Vec<RuleWord>,
    /// `cant-be-countered`: the spell can't be countered (CR 101.2).
    pub cant_be_countered: bool,
}

/// `player-rule no-max-hand|lost-mana-costs-life|extra-lands N|flash-for "FILTER"|hexproof`
/// (CR 402.2, 305.2, 601.3e, 702.11c).
fn player_rule(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let rule = match c.word("no-max-hand, extra-lands, flash-for, hexproof or a play permission")? {
        "no-max-hand" => RuleWord::NoMaxHand,
        "lost-mana-costs-life" => RuleWord::LostManaCostsLife,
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
        "play-from-top" => {
            let filter = filter_words(line, &c.string("a spell filter")?)?;
            let (mut look, mut any_mana, mut any_colour, mut grant_haste) =
                (false, false, false, false);
            while let Some(w) = c.peek_word() {
                match w {
                    "look" => look = true,
                    "any-mana" => any_mana = true,
                    "any-colour" => any_colour = true,
                    "grant-haste" => grant_haste = true,
                    _ => break,
                }
                c.word("look, any-mana, any-colour or grant-haste")?;
            }
            RuleWord::PlayFromTop {
                filter,
                look,
                any_mana,
                any_colour,
                grant_haste,
            }
        }
        "cast-from-hand-free" => {
            RuleWord::CastFromHandFree(filter_words(line, &c.string("a spell filter")?)?)
        }
        "play-from-grave-per-type" => RuleWord::PlayFromGravePerType,
        "play-lands-from-grave" => {
            RuleWord::PlayLandsFromGrave(filter_words(line, &c.string("a land filter")?)?)
        }
        "play-limited" => play_limited(c, line)?,
        "spend-any-type" => {
            RuleWord::SpendAnyType(filter_words(line, &c.string("a spell filter")?)?)
        }
        "retain-mana" => {
            let w = c.word("white, blue, black, red or green")?;
            let ty = ["white", "blue", "black", "red", "green"]
                .iter()
                .position(|n| *n == w)
                .ok_or(Problem {
                    line,
                    msg: format!("player-rule retain-mana {w:?}: a colour"),
                })?;
            RuleWord::RetainMana(ty as u8)
        }
        w => return err(line, format!("player-rule {w:?}")),
    };
    d.player_rule.rules.push(rule);
    Ok(())
}

/// `cant-be-countered`: the spell can't be countered (CR 101.2).
fn cant_be_countered(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.player_rule.cant_be_countered = true;
    Ok(())
}

/// `trigger-cant-be-countered`: the last triggered ability can't be countered
/// (CR 603.1a, 101.2).
fn trigger_cant_be_countered(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Owner::Triggered(i) = d.last else {
        return err(
            c.line,
            "trigger-cant-be-countered follows a triggered ability",
        );
    };
    if let Some(t) = d.triggered.get_mut(i) {
        t.cant_be_countered = true;
    }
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
pub const WORDS: &[Word] = &[
    Word {
        name: "player-rule",
        parse: player_rule,
        help: "player-rule no-max-hand|lost-mana-costs-life|extra-lands N|flash-for \"FILTER\"|hexproof|retain-mana COLOUR: a rule of its controller (CR 402.2, 305.2, 601.3e, 702.11c)",
    },
    Word {
        name: "cant-be-countered",
        parse: cant_be_countered,
        help: "cant-be-countered: the spell can't be countered (CR 101.2)",
    },
    Word {
        name: "trigger-cant-be-countered",
        parse: trigger_cant_be_countered,
        help: "trigger-cant-be-countered: the last triggered ability can't be countered (CR 603.1a, 101.2)",
    },
];

/// `play-limited grave|hand|top "FILTER" [free] [your-turn]` (the word is read).
fn play_limited(c: &mut Cur<'_>, line: u32) -> Result<RuleWord, Problem> {
    let zone = match c.word("grave, hand or top")? {
        "grave" => gx_prog::player_rule::limited::GRAVE,
        "hand" => gx_prog::player_rule::limited::HAND,
        "top" => gx_prog::player_rule::limited::TOP,
        w => {
            return err(
                line,
                format!("player-rule play-limited {w:?}: grave, hand or top"),
            );
        }
    };
    let filter = filter_words(line, &c.string("a spell filter")?)?;
    let (mut free, mut your_turn) = (false, false);
    while let Some(w) = c.peek_word() {
        match w {
            "free" => free = true,
            "your-turn" => your_turn = true,
            _ => break,
        }
        c.word("free or your-turn")?;
    }
    Ok(RuleWord::PlayLimited {
        zone,
        filter,
        free,
        your_turn,
    })
}
