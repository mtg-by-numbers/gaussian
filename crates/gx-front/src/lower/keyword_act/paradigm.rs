//! `gx-front::lower::keyword_act::paradigm`: "paradigm" (CR 702.192a), the two spell abilities of a
//! card that has it.
//!
//! | `KeywordAction::Paradigm { object: Source }` by "you" | Lowers to |
//! |---|---|
//! | the first such spell to resolve this game sets up a copy to cast in each later main phase before combat (CR 702.192a) | `Effect::DelayedTrigger { first }` whose body is `KeywordAct::CastKeptCard` |
//! | "exile this spell" | `Effect::Move(Source, Exile)` |
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, Value, field, is_you, kind, shape};
use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Destination, Effect, KeywordAct};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};

/// The action `x` of the keyword action `a`.
pub(super) fn lower(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    crate::lower::statics::check_keys(x, &["object"]).map_err(|_| shape("paradigm"))?;
    if !is_you(field(a, "actor")) || kind(field(x, "object")) != Some("Source") {
        return Err(shape("paradigm object"));
    }
    let again = Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::Step {
            step: Step::PrecombatMain,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            effects: vec![Effect::KeywordAct(Box::new(KeywordAct::CastKeptCard))],
            ..Default::default()
        },
        subject: None,
        once: false,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: true,
        waits: None,
        combat: false,
    }));
    let exile = Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile);
    // Mutant (CR 702.192a): the spell goes to the graveyard as any other.
    Ok(if crate::toggle::on("paradigm-not-exiled") {
        vec![again]
    } else {
        vec![again, exile]
    })
}
