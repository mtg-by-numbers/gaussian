//! `gx-front::lower::evsubj`: the object a zone-change trigger fired for,
//! named inside its own body (CR 603.2, 603.10a, 120.3).
//!
//! "Whenever a creature enters, it deals X damage" names the entering object
//! as the damage source (`DamageFrom { source: EventSubject }`), and "that
//! player" for the controller of the creature that died names the seat the
//! event recorded (`ControllerOf(EventSubject)` lowers to
//! [`PlayerRef::EventSubject`], the controller the object had at the event).
//! Both read the trigger's own single event, so they lower only while the body
//! of a [`TriggerEvent::ZoneChange`] trigger is being lowered ([`body`]); in
//! any other body the kind keeps its refusal.

use core::cell::Cell;
use gx_ir::ability::TriggerEvent;

std::thread_local! {
    /// Whether the body being lowered belongs to a single zone-change trigger.
    static IN_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether the body being lowered belongs to a becomes-a-target trigger.
    static IN_TARGET_BODY: Cell<bool> = const { Cell::new(false) };
}

/// Restores the previous flag when dropped, so an early `?` return cannot
/// leave it set for the next ability.
struct Guard(bool, bool);

impl Drop for Guard {
    fn drop(&mut self) {
        IN_BODY.with(|c| c.set(self.0));
        IN_TARGET_BODY.with(|c| c.set(self.1));
    }
}

/// Runs `f`, the lowering of a trigger's body, with the event's object
/// nameable when `event` is one zone change (CR 603.6).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = matches!(event, TriggerEvent::ZoneChange { .. });
    let target = matches!(event, TriggerEvent::BecomesTarget { .. });
    let _guard = Guard(
        IN_BODY.with(|c| c.replace(on)),
        IN_TARGET_BODY.with(|c| c.replace(target)),
    );
    f()
}

/// Whether the body being lowered is a zone-change trigger's.
pub fn in_body() -> bool {
    IN_BODY.with(Cell::get)
}

/// Whether the body being lowered is a becomes-a-target trigger's, whose
/// event stack object is the targeting spell or ability (CR 115.1, 603.2).
pub fn in_target_body() -> bool {
    IN_TARGET_BODY.with(Cell::get)
}
