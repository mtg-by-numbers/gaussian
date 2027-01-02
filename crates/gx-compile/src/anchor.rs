//! `gx-compile::anchor`: an ability preceded by a word (CR 607.2m, 614.12b) as
//! a trigger row whose trigger-time condition is the object's word choice
//! (CR 607.2f).
//!
//! A permanent that enters choosing between two words with no rules meaning
//! (CR 614.12b, `gx_ir::enter::Choose::Word`) marks the index it chose
//! (`gx_core::chosen::chosen_word`), and only the abilities preceded by that
//! word function (CR 607.2m). [`row`] compiles
//! [`Ability::Anchored`](gx_ir::ability::Ability::Anchored) as the inner
//! triggered ability with [`cond::CHOSEN_WORD`] and the word's index in its
//! trigger-time condition: the row is tested when the event occurs, so an
//! anchored trigger whose source left before it resolves still resolves (it
//! is not an intervening "if", CR 603.4).
//!
//! An anchored ability that makes others trigger an additional time (CR 603.2d) is its own row
//! with the word in [`Again::word`](gx_prog::again::Again::word).
//!
//! Refused by name: any other anchored ability that is not a triggered ability
//! (`shape:anchor word on <kind>`; the release's static-anchored cards stay
//! refused), and an anchored trigger that already has two trigger-time
//! conditions of its own (`shape:anchor word with several conditions`); one stands beside the word's.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
use gx_ir::again::TriggersAgain;
use gx_prog::spell::{self, Cond, cond};

use crate::filter::{Refusal, Subtypes};
use crate::layout::{Row, trigger_row};
use crate::toggle;

/// The name a refusal prints for the ability `a` (its `gx_ir` variant).
fn kind_of(a: &Ability) -> &'static str {
    match a {
        Ability::Keyword(_) => "Keyword",
        Ability::Spell(_) => "Spell",
        Ability::Activated { .. } => "Activated",
        Ability::Triggered { .. } => "Triggered",
        Ability::Static(_) => "Static",
        Ability::Enter(_) => "Enter",
        Ability::CostMod(_) => "CostMod",
        Ability::Scoped(_) => "Scoped",
        Ability::Casting(_) => "Casting",
        Ability::Prototype { .. } => "Prototype",
        Ability::Replacement(_) => "Replacement",
        Ability::CantBeCountered(_) => "CantBeCountered",
        Ability::CantBeCopied => "CantBeCopied",
        Ability::Anchored { .. } => "Anchored",
        Ability::ColourIndicator(_) => "ColourIndicator",
        Ability::CounterBand(_) => "CounterBand",
        Ability::EntersPrepared => "EntersPrepared",
        Ability::CanBeCommander => "CanBeCommander",
        Ability::TriggersAgain(_) => "TriggersAgain",
        Ability::DeckCopies(_) => "DeckCopies",
    }
}

/// The trigger-time condition of a trigger anchored to word `word`
/// (CR 607.2m, 607.2f): the source's word mark equals it, tested when the
/// event occurs.
pub const fn anchored_cond(word: u8) -> Cond {
    Cond {
        kind: cond::CHOSEN_WORD,
        value: word as i16,
        ..Cond::NONE
    }
}

/// Compiles the ability `Ability::Anchored { word, ability }` into `row`: the
/// inner triggered ability, with [`cond::CHOSEN_WORD`] and `word` as its
/// trigger-time condition.
pub fn row(word: u8, ability: &Ability, st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    // Wrong compile: the ability tests the other word (CR 614.12c).
    let word = if toggle::on("anchor-tests-other-word") {
        1 - word
    } else {
        word
    };
    let (event, body) = match ability {
        Ability::Triggered { event, body } => (event, body),
        Ability::TriggersAgain(x) => return again(word, x, st, row),
        _ => return Err(format!("shape:anchor word on {}", kind_of(ability))),
    };
    crate::layout::paid::none(body)?;
    if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
        return Err("engine:triggers per face".into());
    }
    let mut r = trigger_row(event, body, st)?;
    let anchored = anchored_cond(word);
    // CR 603.4: the trigger's own condition is a second test at the same moment.
    (r.cond, r.members) = match r.cond.kind {
        cond::NONE => (anchored, r.members),
        cond::ALL_OF | cond::ANY_OF => {
            return Err("shape:anchor word with several conditions".into());
        }
        _ => (
            Cond {
                kind: cond::ALL_OF,
                ..Cond::NONE
            },
            [anchored, r.cond],
        ),
    };
    row.triggers.push(r);
    Ok(())
}

/// Compiles the anchored `x` into its [`Again`](gx_prog::again::Again) row, which `word` gates.
fn again(word: u8, x: &TriggersAgain, st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    crate::layout::again_row(x, st, &mut row.again)?;
    if let Some(r) = row.again.last_mut() {
        r.word = Some(word);
    }
    Ok(())
}
