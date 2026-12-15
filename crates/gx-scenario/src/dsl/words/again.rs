//! `gx-scenario::dsl::words::again`: the `triggers-again` card-table word, an
//! ability that makes another ability trigger an additional time (CR 603.2d).
//! The engine reads it in `run::engine::program::again`.

use super::ability::{FilterWords, filter_words};
use super::{Def, Problem, Word};
use crate::dsl::Cur;
use gx_prog::spell::seat;

/// The zone change an extra trigger needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseOn {
    /// An object enters the battlefield.
    Enters,
    /// A permanent dies.
    Dies,
    /// A permanent leaves the battlefield.
    Leaves,
    /// A creature is declared as an attacker.
    Attacks,
    /// A player draws a card.
    Draws,
    /// A player gains life.
    GainsLife,
    /// A player loses life.
    LosesLife,
    /// An object deals combat damage to a player.
    CombatDamage,
    /// A player casts a spell.
    Casts,
    /// A permanent is turned face up.
    TurnedFaceUp,
    /// The upkeep step begins.
    Upkeep,
    /// The end step begins.
    EndStep,
}

/// One `triggers-again` word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgainWord {
    /// What the triggering ability's source must be.
    pub sources: FilterWords,
    /// The event the extra trigger needs, what its object must be and, for a
    /// player event, whose it is (`gx_prog::spell::seat`).
    pub cause: Option<(CauseOn, FilterWords, u8)>,
}

/// What the `again` group's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AgainWords {
    /// `triggers-again ...`, in order.
    pub rows: Vec<AgainWord>,
}

/// `triggers-again "SOURCES" [enters|dies|leaves "OBJECT"]` (CR 603.2d).
fn triggers_again(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let sources = filter_words(line, &c.string("a filter for the triggering source")?)?;
    let cause = match c.peek_word() {
        Some(
            w @ ("enters" | "dies" | "leaves" | "attacks" | "combat-damage" | "draws"
            | "gains-life" | "loses-life" | "casts" | "turned-face-up" | "upkeep" | "end-step"),
        ) => {
            c.word("an event")?;
            let on = match w {
                "enters" => CauseOn::Enters,
                "dies" => CauseOn::Dies,
                "leaves" => CauseOn::Leaves,
                "attacks" => CauseOn::Attacks,
                "combat-damage" => CauseOn::CombatDamage,
                "draws" => CauseOn::Draws,
                "gains-life" => CauseOn::GainsLife,
                "casts" => CauseOn::Casts,
                "turned-face-up" => CauseOn::TurnedFaceUp,
                "upkeep" => CauseOn::Upkeep,
                "end-step" => CauseOn::EndStep,
                _ => CauseOn::LosesLife,
            };
            let player = matches!(
                on,
                CauseOn::Draws
                    | CauseOn::GainsLife
                    | CauseOn::LosesLife
                    | CauseOn::Upkeep
                    | CauseOn::EndStep
                    | CauseOn::Casts
            );
            if player {
                // The player whose event it is, relative to the permanent's controller.
                let who = match c.peek_word() {
                    Some("you") => seat::YOU,
                    Some("opponent") => seat::OPPONENT,
                    _ => seat::ANY,
                };
                if who != seat::ANY {
                    c.word("a player")?;
                }
                // A cast names the spells it hears; a step or a player event, none.
                let f = if on == CauseOn::Casts {
                    filter_words(line, &c.string("a filter for the spell")?)?
                } else {
                    FilterWords::default()
                };
                Some((on, f, who))
            } else {
                Some((
                    on,
                    filter_words(line, &c.string("a filter for the object")?)?,
                    seat::ANY,
                ))
            }
        }
        _ => None,
    };
    d.again.rows.push(AgainWord { sources, cause });
    Ok(())
}

/// The again words.
pub const WORDS: &[Word] = &[Word {
    name: "triggers-again",
    parse: triggers_again,
    help: "triggers-again \"SOURCES\" [enters|dies|leaves|attacks|combat-damage|turned-face-up \"OBJECT\" | draws|gains-life|loses-life|upkeep|end-step [you|opponent] | casts [you|opponent] \"SPELL\"]: an ability of the sources the filter names triggers an additional time, on that event when one is named (CR 603.2d)",
}];
