//! The refusals of the layout variants appended by the 12-04 wave seam
//! (SEAM-LAY-1): each names its kind until the lane that builds it lands, so
//! no card changes verdict with the seam.

use gx_ir::ability::{Ability, TriggerEvent};

use crate::filter::Refusal;

/// The refusal of a trigger event no row builds yet: a Saga chapter
/// (LAY-S2), a transform trigger (LAY-T4), a Room's door triggers (LAY-R4),
/// a mutate trigger (LAY-X15). Every other event is built by `trigger_row`.
pub(crate) fn trigger(ev: &TriggerEvent) -> Refusal {
    match ev {
        TriggerEvent::Chapter(_) => "engine:chapter ability",
        TriggerEvent::Transforms(_) => "engine:transforms trigger",
        TriggerEvent::UnlocksThisDoor | TriggerEvent::FullyUnlocks(_) => "engine:room trigger",
        TriggerEvent::Mutates(_) => "engine:mutates trigger",
        _ => "engine:trigger event not built",
    }
    .into()
}

/// The refusal of an ability kind no row builds yet: a colour indicator
/// (LAY-T2), a counter band (LAY-X5), "enters prepared" (LAY-X9).
pub(crate) fn ability(a: &Ability) -> Refusal {
    match a {
        Ability::ColourIndicator(_) => "engine:colour indicator",
        Ability::CounterBand(_) => "engine:counter band",
        Ability::EntersPrepared => "engine:enters prepared",
        _ => "engine:ability not built",
    }
    .into()
}
