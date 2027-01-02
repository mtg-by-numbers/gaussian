//! `gx-core::trigger::activated`: "whenever a player activates an ability" (CR 602.2, 603.2).
//!
//! No event of the catalogue says that an ability became activated, so the frame of the activation, once
//! every cost is paid (CR 602.2b, 601.2i), stages one `Act` row and observes it as a batch of its own, as
//! [`super::becomes_target`] does. The row is never emitted. A mana ability has no stack object
//! (CR 605.3b) and is heard by the triggers that hear those too, once it ends, or, when its cost takes its source
//! away, just before that ([`super::tapped::leaves`]). A copy of an ability is not activated (CR 707.10). Design:
//! [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_prog::spell::ability_sort;
use gx_state::event::emit::Regions;
use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{self, ObjRef};

use crate::control::{Ctx, GameStore, StepError};

/// Whether a trigger with the word `sort` hears the row `ev` (`ability_sort::hears`).
pub(super) fn fits(sort: u8, ev: &Event) -> bool {
    let is = ev.c() as u8;
    // Engine points: any ability is a loyalty ability (CR 606.1), or of the sort named.
    if sort == ability_sort::LOYALTY && gx_state::mutant::on("activated-loyalty-is-any-ability")
        || sort & !ability_sort::MANA > ability_sort::LOYALTY
            && gx_state::mutant::on("activated-sort-ignored")
    {
        return true;
    }
    // Engine point (CR 602.2, 106.12): wrong, a tap for mana is a second activation of the ability.
    if sort == ability_sort::MANA && gx_state::mutant::on("tap-for-mana-is-an-activation-too") {
        return true;
    }
    ability_sort::hears(sort, is)
}

/// Observes that `seat` activated the mana ability of `source` with the routine `routine` (CR 602.2, 605.3b).
/// One whose source has left was heard as that left ([`super::tapped::leaves`]). Asked
/// as [`heard`] is.
#[cold]
#[inline(never)]
pub(crate) fn mana_heard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    source: ObjRef,
    seat: u8,
    routine: u16,
) -> Result<(), StepError> {
    let sort = cx.env.derive.prog.ability_sort(routine);
    let left = store::resolve(cx.g.regions().slots, source).is_none();
    // Engine point (CR 605.1a, 603.2): wrong, no activation of a mana ability is heard.
    if left || gx_state::mutant::on("mana-ability-of-a-sort-unheard") {
        return Ok(());
    }
    let row = row((source.to_u32(), 0), seat, sort | ability_sort::MANA);
    observe(cx, row)
}

/// Observes that `seat` activated the ability `stack_obj` of the sort `sort`, for which `taken` loyalty counters
/// were removed: bits 8 to 23 of the row's `c` (CR 606.4, 603.4). Only a program with a trigger that hears it asks (`gx_prog::rare::ACTIVATED`).
#[cold]
#[inline(never)]
pub(crate) fn heard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    seat: u8,
    (sort, taken): (u8, u16),
) -> Result<(), StepError> {
    let r = cx.g.regions();
    let Some(source) = store::resolve(r.slots, stack_obj)
        .and_then(|si| r.slots.get(usize::from(si)))
        .map(|s| s.stack_source)
    else {
        return Ok(());
    };
    let row = row((source, stack_obj.to_u32()), seat, sort);
    let c = row.c() | u32::from(taken) << 8;
    observe(cx, row.with_c(c))
}

/// The row of the ability of `source`, `on_stack` there or 0, that `seat` activated.
pub(super) fn row((source, on_stack): (u32, u32), seat: u8, sort: u8) -> Event {
    Event::new(K::Act, 0)
        .with_a(source)
        .with_b(on_stack)
        .with_c(u32::from(sort))
        .with_seat(seat)
        .with_cause(act_kind::ACTIVATED)
}

/// Observes the [`row`] of an ability as a batch of its own.
pub(super) fn observe<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: Event,
) -> Result<(), StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &[row])
        .map_err(super::step_error)
}

/// The characteristics of the source `ev` names as it last existed, once it has left (CR 113.7a), from the
/// ability on the stack.
pub(super) fn left_source<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<ChEntry> {
    // Engine point (CR 113.7a): wrong, a source paid as a cost is nothing any more.
    if gx_state::mutant::on("activated-forgets-a-source-that-left") {
        return None;
    }
    let si = store::resolve(g.regions().slots, ObjRef::from_u32(ev.b)).map(usize::from)?;
    crate::act::lki::ability_source_lki(g, si, ev.a)
}

/// What `source` is attached to as an ability is activated, once its costs are paid (CR 602.2b, 603.2). The
/// link stays until state-based actions are checked (CR 704.5m, 704.5n), but an object the cost took is gone,
/// and nothing is attached to it.
pub(super) fn host<B: ?Sized>(r: &Regions<'_, B>, source: u32) -> u32 {
    let live = |o: u32| {
        let si = store::resolve(r.slots, ObjRef::from_u32(o))?;
        r.slots.get(usize::from(si))
    };
    // Engine point (CR 602.2b, 603.2): wrong, it is still attached to what the cost took.
    let gone = gx_state::mutant::on("activated-finds-a-host-that-left");
    live(source)
        .map(|s| s.attached)
        .filter(|&h| gone || live(h).is_some())
        .unwrap_or(0)
}
