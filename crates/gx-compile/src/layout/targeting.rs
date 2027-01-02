//! `gx-compile::layout::targeting`: two trigger events on rows the engine
//! already hears (sb-run4).
//!
//! "Whenever you cast a spell that targets this creature" (heroic; CR 601.2,
//! 115.9b; `TriggerEvent::CastTargeting`) is the plain cast row (`On::Cast`)
//! with the caster's relation and the spell filter, and a trigger-time
//! [`cond::SPELL_TARGETS`] whose filter is the targets' (`gx-core::trigger::
//! cond::targets`): the cast spell must have at least one target object
//! passing it as it becomes cast (CR 601.2c, 601.2i). The condition is tested
//! when the event occurs only; the routine holds no copy of it, so resolution
//! does not test it again (the trigger is no intervening "if", CR 603.4).
//!
//! "When this creature is turned face up" (CR 708.8; `TriggerEvent::
//! TurnedFaceUp`) is the `On::TurnedFaceUp` row the engine hears as a
//! `TurnFaceUp` event (`gx-view::trig_index`); "whenever you turn a permanent face up"
//! (`TriggerEvent::TurnsFaceUp`) is the same row with its seat relation, read of the player who did it.
//!
//! "Those creatures" (`ObjSet::EventGroup`) of a cast-targeting row are the
//! spell's targets that pass the condition, as they were when the ability
//! triggered (CR 603.2, 608.2c): [`cond::TARGETS_ARE_GROUP`].
//!
//! Refused: an intervening "if" or a turn limit beside a cast-targeting row
//! (the row has one condition), and a body that reads both those objects and
//! the spell itself (the row has one group).

use gx_ir::ability::{AbilitySort, TriggerEvent};
use gx_ir::effect::Body;
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::filter::cmp;
use gx_prog::spell::{Cond, On, cond, seat};

use super::parts::seat_of;
use crate::filter::{self, Refusal, Site, Subtypes};

/// The row's event, seat relation and object filter for this module's two
/// events (`event_parts` hands them here).
pub(super) fn parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    match ev {
        TriggerEvent::CastTargeting {
            players, spells, ..
        }
        | TriggerEvent::CastTargetingOnly {
            players, spells, ..
        } => Ok((On::Cast, seat_of(players)?, spells)),
        // CR 603.2, 115.1: the targeted permanent is the event's subject and
        // `by` is the targeting spell or ability's controller, the row's seat.
        TriggerEvent::BecomesTarget { objects, by, .. } => {
            Ok((On::BecomesTarget, seat_of(by)?, objects))
        }
        // CR 603.2, 115.1: the targeted player is the row's seat; `of` is its other object.
        TriggerEvent::PlayerBecomesTarget { players, .. } => {
            Ok((On::PlayerBecomesTarget, seat_of(players)?, &Filter::Any))
        }
        // CR 602.2, 113.7a: who activates it is the row's seat, its source the object the filter reads.
        TriggerEvent::Activated {
            players,
            source,
            sort,
            mana,
            ..
        } => {
            use gx_prog::spell::ability_sort::MANA;
            let word = sort.map_or(0, ability_sort) | if *mana { MANA } else { 0 };
            Ok((On::Activated(word), seat_of(players)?, source))
        }
        TriggerEvent::TurnedFaceUp(f) => Ok((On::TurnedFaceUp, seat::ANY, f)),
        TriggerEvent::TurnsFaceUp { players, objects } => {
            Ok((On::TurnedFaceUp, seat_of(players)?, objects))
        }
        // CR 702.170a: the card's own, in exile (`crate::cycling::yard_triggers`).
        TriggerEvent::BecomesPlotted(f @ Filter::SameObject(ObjRef::Source)) => {
            Ok((On::Plotted, seat::ANY, f))
        }
        _ => Err("engine:trigger event not built".into()),
    }
}

/// The program's number of a sort of activated ability (`gx_prog::spell::ability_sort`).
pub(crate) fn ability_sort(s: AbilitySort) -> u8 {
    use gx_prog::spell::ability_sort as a;
    match s {
        AbilitySort::Loyalty => a::LOYALTY,
        AbilitySort::Boast => a::BOAST,
        AbilitySort::Exhaust => a::EXHAUST,
        AbilitySort::PowerUp => a::POWER_UP,
        AbilitySort::Outlast => a::OUTLAST,
        AbilitySort::TappedForMana => a::TAPPED_FOR_MANA,
        AbilitySort::Equip => a::EQUIP,
        AbilitySort::Ninjutsu => a::NINJUTSU,
        AbilitySort::Plot => a::PLOT,
        AbilitySort::Unlock => a::UNLOCK,
        AbilitySort::Uncopiable => a::UNCOPIABLE,
    }
}

/// The row's condition and extra `this` bits: for a `CastTargeting` event the
/// targets' test (`got`, from the earlier steps, must be empty), else `got`
/// unchanged.
pub(super) fn cond(
    (ev, body): (&TriggerEvent, &Body),
    got: (Cond, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    let (targets, only, player) = match ev {
        TriggerEvent::CastTargeting { targets, .. } => (targets, false, false),
        TriggerEvent::CastTargetingOnly { targets, .. } => (targets, true, false),
        TriggerEvent::Activated {
            targets: Some(targets),
            ..
        } => {
            let (f, player) = aimed_at(targets)?;
            (f, false, player)
        }
        _ => return Ok(got),
    };
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:spell targets with a condition".into());
    }
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Template for a
    // compile-time rule").
    if crate::toggle::on("spell-targets-dropped") {
        return Ok(got);
    }
    let group = crate::routine::reads_event_group(body);
    if group && crate::routine::reads_event_object(body) {
        return Err("engine:a spell and its targets as groups of one event".into());
    }
    let mut value = 1;
    if only && !crate::toggle::on("spell-targets-only-dropped") {
        value = cond::ONLY_TARGET;
    }
    if group {
        value |= cond::TARGETS_ARE_GROUP;
    }
    if player {
        value |= cond::OR_A_PLAYER;
    }
    let f = if crate::toggle::on("spell-targets-negated") {
        Filter::Not(Box::new(targets.clone()))
    } else {
        targets.clone()
    };
    Ok((
        Cond {
            kind: cond::SPELL_TARGETS,
            filter: filter::compile(&f, Site::Other, st)?,
            cmp: cmp::EQ,
            value,
        },
        0,
    ))
}

/// What an ability "that targets a creature or player" targets (CR 115.9b): the filter of the objects, and
/// whether any player will do.
fn aimed_at(f: &Filter) -> Result<(&Filter, bool), Refusal> {
    match f {
        Filter::HasTargetMatching(x) => Ok((x, false)),
        Filter::AnyOf(v) => match v.as_slice() {
            [Filter::HasTargetMatching(x), Filter::HasTargetPlayer(None)] => Ok((x, true)),
            _ => Err("engine:targets of an activated ability".into()),
        },
        _ => Err("engine:targets of an activated ability".into()),
    }
}
