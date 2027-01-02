//! `gx-compile::layout::manatrig`: the checks of a "tapped for mana" trigger
//! row (CR 106.12a, 605.1b, 605.4a).
//!
//! The row hears a mana ability with `{T}` in its cost being activated
//! (605.1b) and the engine runs it at once, with no stack (605.4a), so the
//! shapes that could not be such an ability are refused here: a batch, a
//! once-each-turn limit, a target, and a routine that adds other than the one
//! unit of the mana type the trigger hears — the one shape the mana potential
//! counts (601.2g). Only colourless lowers (106.1b); the trigger index's
//! qualifier carries that type as its number, 5.

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Mana;

/// Whether `ev` is a "tapped for mana" row, refusing the wrappers it cannot
/// have (CR 605.1b): a batch, a limit, a mana type other than colourless.
pub(super) fn marks(ev: &TriggerEvent, batch: bool, nth: Option<u8>) -> Result<bool, Refusal> {
    let TriggerEvent::TappedForMana { produced, .. } = ev else {
        return Ok(false);
    };
    if batch {
        return Err("engine:batch tapped for mana trigger".into());
    }
    if nth.is_some() {
        return Err("engine:tapped for mana trigger limit".into());
    }
    // `Mana::Any` is the trigger that hears any mana: "whenever a land is
    // tapped for mana" (CR 106.12a), its mana added for the tapper.
    if *produced != Mana::C && *produced != Mana::Any {
        return Err("engine:tapped for mana kind".into());
    }
    Ok(true)
}

/// Whether `ev` is the source's own entering the battlefield, the one event
/// whose trigger reads the X its spell was cast with (CR 107.3m).
fn own_enters(ev: &TriggerEvent) -> bool {
    use gx_ir::filter::{Filter, ObjRef, Zone};
    matches!(
        ev,
        TriggerEvent::ZoneChange {
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
            ..
        }
    )
}

/// Refuses a target that reads the X its source was cast with in any trigger but its own enters
/// trigger (CR 107.3a, 107.3m).
pub(super) fn target_x(
    ev: &TriggerEvent,
    targets: &[gx_prog::spell::Target],
) -> Result<(), Refusal> {
    if targets.iter().any(|t| t.filter.reads_cast_x()) && !own_enters(ev) {
        return Err("engine:filter number".into());
    }
    Ok(())
}

/// Whether `ev` is the source's own turned-face-up trigger (CR 702.37e, 107.3):
/// `trigger::carry` puts the X paid in the morph cost (0 if turned up without
/// paying) into the pending trigger's amount, which resolution hands as `ctx.x`.
fn own_turned_up(ev: &TriggerEvent) -> bool {
    matches!(
        ev,
        TriggerEvent::TurnedFaceUp(gx_ir::filter::Filter::SameObject(
            gx_ir::filter::ObjRef::Source
        ))
    )
}

/// The row's routine checks: no X in a trigger but the source's own enters or
/// turned-face-up trigger (CR 107.3a, 107.3m, 702.37e), and, for a "tapped for
/// mana" row, no target and exactly one unit of the mana type it hears (CR 605.1b).
pub(super) fn row_shape(
    (c, ev): (&crate::routine::Compiled, &TriggerEvent),
    targets: usize,
    for_mana: bool,
) -> Result<(), Refusal> {
    if c.x && !own_enters(ev) && !own_turned_up(ev) {
        return Err("compile:X in a trigger".into());
    }
    // CR 610.3b: the pending row of the source's own entering has one number, X or the count as it triggered.
    let crowned = gx_prog::spell::tally::edge::OPPONENT_CROWNED;
    if c.watches.iter().any(|w| w.edge == crowned) && (c.x || !own_enters(ev)) {
        return Err("engine:an event since a trigger".into());
    }
    // CR 106.12a: only a tap for mana says which types it made.
    let of_tap = gx_prog::op::adds_of_tap(&c.ops);
    if !for_mana {
        return match of_tap {
            true => Err("engine:tapped for mana shape".into()),
            false => Ok(()),
        };
    }
    if targets > 0 {
        return Err("engine:tapped for mana shape".into());
    }
    if hears_any(ev) {
        return at_once(c, of_tap);
    }
    if c.adds != [(Mana::C as u8, 1)] {
        return Err("engine:tapped for mana shape".into());
    }
    Ok(())
}

/// Refuses a routine that the at-once path of a trigger on any mana type has no way to run; `of_tap`: it adds
/// what the tap made (CR 605.4a).
fn at_once(c: &crate::routine::Compiled, of_tap: bool) -> Result<(), Refusal> {
    // CR 605.4a: constant units of printed types only, nothing read or made.
    // A choice of the type adds each arm's word, which a unit is not counted from (n is 0).
    let choice = c.ops.iter().any(|o| o.is(gx_prog::op::Opcode::ChooseValue));
    // An amount counted on the battlefield, or mana of the colour that the source chose (CR 607.2d).
    let count = counts(c)?;
    let typed = |t: u8| t <= Mana::C as u8 || t == Mana::Chosen as u8;
    let fixed = !c.adds.is_empty()
        && !(count && choice)
        && (c.adds.iter()).all(|(t, n)| typed(*t) && (*n > 0 || choice || count));
    // The one choice the at-once path has a decision for (CR 106.1b, 605.4a): the type
    // of each unit is picked as the row runs, so the only extra ops are the choice's own.
    use gx_prog::op::Opcode as Oc;
    let plain = c.ops.iter().all(|o| {
        o.is(Oc::AddMana)
            || o.is(Oc::Ret)
            || o.is(Oc::ChooseValue)
            || o.is(Oc::Eq)
            || o.is(Oc::JumpIfNot)
            || o.is(Oc::Jump)
            || of_tap && (o.is(Oc::Sub) || o.is(Oc::Mul) || o.is(Oc::Add))
            || count
                && [Oc::Count, Oc::Load, Oc::Mul, Oc::Max, Oc::Min, Oc::Add]
                    .iter()
                    .any(|&k| o.is(k))
    });
    if !fixed
        || !plain
        || c.x
        || c.library
        || c.reads_group
        || c.reads_event_subject
        || !c.created.is_empty()
    {
        return Err("engine:tapped for mana shape".into());
    }
    Ok(())
}

/// Whether the routine `c` counts permanents; refuses a count that asks who controls or owns one, since "you" is
/// whoever tapped for mana as the row runs.
fn counts(c: &crate::routine::Compiled) -> Result<bool, Refusal> {
    use gx_prog::op::{Arg, Instr, Opcode};
    let mut found = false;
    for o in c.ops.iter().filter(|o| o.is(Opcode::Count)) {
        let at = Instr::decode(*o).ok().and_then(|i| match i.args {
            [_, Arg::Imm(k), _] => usize::from(k).checked_sub(c.adds.len()),
            _ => None,
        });
        let f = at.and_then(|k| gx_prog::filter::Filter::decode(c.words.get(k..)?));
        if f.is_none_or(|f| f.reads_controller()) {
            return Err("engine:tapped for mana count".into());
        }
        found = true;
    }
    Ok(found)
}

/// Whether `ev` hears any mana type, its routine's mana going to the tapper.
fn hears_any(ev: &TriggerEvent) -> bool {
    matches!(
        ev,
        TriggerEvent::TappedForMana {
            produced: Mana::Any,
            ..
        }
    )
}

/// The row's `this` byte with its marker (CR 106.12a: what
/// `gx-view::trig_index` keys the row and `gx-core` runs it from), refusing an
/// intervening "if" the at-once path has no state for (CR 603.4, 605.4a).
pub(super) fn finish(
    this: u8,
    cond: gx_prog::spell::Cond,
    (for_mana, ev): (bool, &TriggerEvent),
) -> Result<u8, Refusal> {
    if !for_mana {
        return Ok(this);
    }
    if cond.kind != gx_prog::spell::cond::NONE {
        return Err("engine:tapped for mana with an intervening if".into());
    }
    let tapper = if hears_any(ev) {
        gx_prog::spell::this::FOR_MANA_TAPPER
    } else {
        0
    };
    Ok(this | gx_prog::spell::this::FOR_MANA | tapper)
}

/// Whether a "sacrifice" row is a triggered mana ability (CR 605.1b): the
/// engine then runs it at once, with no stack, when the sacrifice is a cost or
/// the effect of a mana ability (CR 605.4a), and from the stack for any other
/// sacrifice (CR 603.3). A row that is not one is no refusal: it is an
/// ordinary trigger on the stack as before.
///
/// It must be one a mana ability could be: no target, no limit or intervening
/// "if", no batch, a routine with straight-line `ADD_MANA` of constant amounts
/// that reads neither the event's object nor its group, makes no shield, and
/// counts nothing (the potential adds those constants, CR 601.2g). The
/// sacrificed object's own filter stays the row's (CR 603.10a).
pub(super) fn sacrifice_bit(
    ev: &TriggerEvent,
    (batch, nth, held): (bool, Option<u8>, bool),
    c: &crate::routine::Compiled,
    (this, cond, targets): (u8, gx_prog::spell::Cond, usize),
) -> u8 {
    use gx_prog::op::Opcode;
    let branchy = |o: &gx_prog::op::d02_ir_program_filters::Op| {
        [
            Opcode::Jump,
            Opcode::JumpIf,
            Opcode::JumpIfNot,
            Opcode::ForEachObj,
            Opcode::ForEachSeat,
            Opcode::ForEachIn,
            Opcode::Next,
        ]
        .into_iter()
        .any(|k| o.is(k))
    };
    let fits = matches!(ev, TriggerEvent::Sacrifices { .. })
        && !held
        && !batch
        && nth.is_none()
        && targets == 0
        && cond.kind == gx_prog::spell::cond::NONE
        && this & !gx_prog::spell::this::RELATION_MASK == 0
        && !c.adds.is_empty()
        && c.created.is_empty()
        && !(c.x || c.library || c.reads_group || c.reads_event_subject)
        && !c.reads_counters_lki
        && !c.ops.iter().any(branchy);
    if fits {
        gx_prog::spell::this::FOR_MANA
    } else {
        0
    }
}
