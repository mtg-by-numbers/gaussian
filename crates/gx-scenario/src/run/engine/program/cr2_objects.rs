//! `gx-scenario::run::engine::program::cr2_objects`: the `objects` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_objects::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use gx_prog::spell::{On, seat};

/// The `objects` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    // "Whenever this becomes unattached" (CR 603.10c).
    TriggerWord {
        name: "unattached",
        on: |m| {
            let on = if m == Mutation::UnattachedIsLeave {
                On::Leave
            } else {
                On::Unattached
            };
            (on, seat::ANY)
        },
    },
    // "Whenever a card is put into a graveyard from anywhere" (CR 603.10a):
    // a row about any object, tested as it was before the move.
    TriggerWord {
        name: "to-graveyard",
        on: |_| (On::ToGraveyard, seat::ANY),
    },
    // "Whenever a creature enters from a graveyard" (CR 603.6a); `ability::trigger_row`
    // adds the mark.
    TriggerWord {
        name: "enters-from-graveyard",
        on: |_| (On::Enter, seat::ANY),
    },
    // "Whenever you discard a card" or "cycle or discard" (CR 701.9a, 702.29d).
    TriggerWord {
        name: "discard",
        on: |_| (On::Discard, seat::YOU),
    },
    // "Whenever an opponent discards a card" (CR 701.9a).
    TriggerWord {
        name: "opponent-discards",
        on: |_| (On::Discard, seat::OPPONENT),
    },
    // "Whenever an opponent cycles a card" (CR 702.29c, 113.8); `ability::trigger_row`
    // adds the mark. Under `OpponentCycleRowAnySeat` the row names no seat.
    TriggerWord {
        name: "opponent-cycles",
        on: |m| {
            let who = if m == Mutation::OpponentCycleRowAnySeat {
                seat::ANY
            } else {
                seat::OPPONENT
            };
            (On::Discard, who)
        },
    },
    // "Whenever you discard a card", on a card whose ability works from its owner's
    // graveyard (CR 113.6b, 701.9a): with `another`, not the card's own discard.
    // `ability::trigger_row` marks the row's zone.
    TriggerWord {
        name: "discard-from-graveyard",
        on: |_| (On::Discard, seat::YOU),
    },
    // "Whenever an opponent loses life" (CR 119.3, 603.2c).
    TriggerWord {
        name: "opponent-loses-life",
        on: |_| (On::LoseLife, seat::OPPONENT),
    },
    // "When you cycle this card" (CR 702.29c); `ability::trigger_row` adds the mark.
    TriggerWord {
        name: "cycle",
        on: |_| (On::Discard, seat::YOU),
    },
    // "Whenever a player loses the game" (CR 603.9, 603.10f).
    TriggerWord {
        name: "player-loses",
        on: |_| (On::PlayerLoses, seat::ANY),
    },
    // "When you lose the game" (CR 603.9, 603.10f).
    TriggerWord {
        name: "you-lose",
        on: |_| (On::PlayerLoses, seat::YOU),
    },
    // "Whenever a prevention effect prevents damage from a source" (CR 615.13).
    TriggerWord {
        name: "damage-prevented",
        on: |_| (On::DamagePrevented, seat::ANY),
    },
    // "Whenever a permanent phases out" (CR 603.10b); `this`/filter select the object.
    TriggerWord {
        name: "phases-out",
        on: |_| (On::PhasesOut, seat::ANY),
    },
    // "Whenever a spell you cast is countered" (CR 701.6a, 603.10e).
    TriggerWord {
        name: "countered",
        on: |_| (On::Countered, seat::YOU),
    },
    // "Whenever you sacrifice a permanent" (CR 701.21a, 603.10a).
    TriggerWord {
        name: "you-sacrifice",
        on: |_| (On::Sacrifice, seat::YOU),
    },
    // "Whenever you sacrifice a permanent, add {C}": a triggered mana ability
    // (CR 605.1b) the engine runs at once when the sacrifice pays a mana
    // ability's cost (CR 605.4a); `trigger_row` carries its marker.
    TriggerWord {
        name: "you-sacrifice-mana",
        on: |_| (On::Sacrifice, seat::YOU),
    },
    // "Whenever a card leaves your graveyard" (CR 603.10a, 404.1).
    TriggerWord {
        name: "leaves-your-graveyard",
        on: |_| (On::LeaveGraveyard, seat::YOU),
    },
    // "Whenever a card leaves an opponent's graveyard" (CR 603.10a, 404.1).
    TriggerWord {
        name: "leaves-opponents-graveyard",
        on: |_| (On::LeaveGraveyard, seat::OPPONENT),
    },
    // "Whenever an opponent sacrifices a permanent" (CR 701.21a, 603.10a).
    TriggerWord {
        name: "opponent-sacrifices",
        on: |_| (On::Sacrifice, seat::OPPONENT),
    },
    // "Whenever a permanent becomes the target of a spell or ability an
    // opponent controls" (CR 603.2, 115.1): the row's seat is the targeting
    // spell or ability's controller.
    TriggerWord {
        name: "targeted-by-opponent",
        on: |_| (On::BecomesTarget, seat::OPPONENT),
    },
    // "... a spell or ability you control" (CR 603.2, 115.1).
    TriggerWord {
        name: "targeted-by-you",
        on: |_| (On::BecomesTarget, seat::YOU),
    },
];

/// The `objects` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    _row: &mut Row,
) -> Result<(), String> {
    Ok(())
}

/// The `objects` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
