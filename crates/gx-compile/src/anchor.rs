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
//! Refused by name: an anchored ability that is not a triggered ability
//! (`shape:anchor word on <kind>`; the release's static-anchored cards stay
//! refused), and an anchored trigger that already has two trigger-time
//! conditions of its own (`shape:anchor word with several conditions`); one stands beside the word's.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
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
        Ability::CantBeCountered => "CantBeCountered",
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
    let Ability::Triggered { event, body } = ability else {
        return Err(format!("shape:anchor word on {}", kind_of(ability)));
    };
    crate::layout::paid::none(body)?;
    if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
        return Err("engine:triggers per face".into());
    }
    let mut r = trigger_row(event, body, st)?;
    // Wrong compile: the trigger tests the other word (CR 614.12c).
    let anchored = anchored_cond(if toggle::on("anchor-tests-other-word") {
        1 - word
    } else {
        word
    });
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
