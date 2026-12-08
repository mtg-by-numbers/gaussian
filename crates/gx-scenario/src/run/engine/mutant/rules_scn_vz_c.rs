// group: RulesScnVzC + PLAN + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::rules_scn_vz_c`: the wrong engines of
//! the combat, permanents and triggers scenarios (CR 307.5, 603.3b, 606.3).
//! Two rewrite the store a module of `gx-core` wrote, after the action; one
//! compiles a def's timing wrong. Each is scoped to the scenarios that prove it.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone;
use std::any::Any;

group! {
    RulesScnVzC;
    /// Triggered abilities go on the stack in seat order from the first
    /// seat, whoever is active, so the last seat's are on top (CR 603.3b
    /// broken: APNAP order starts from the active player).
    TriggersInSeatOrder,
    /// Activating a loyalty ability uses the turn's activation of every
    /// permanent its controller controls, not only that permanent's
    /// (CR 606.3 broken).
    LoyaltyMarkPerController,
    /// A def's "only as a sorcery" activated ability compiles with instant
    /// timing, so it is offered with an object on the stack and in another
    /// seat's turn (CR 307.5 broken).
    SorceryAbilityAnyTime,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggersInSeatOrder,
        &["603.3b"],
        &["four-seats-put-triggers-on-the-stack-from-the-active-player"],
    ),
    (
        M::LoyaltyMarkPerController,
        &["606.3"],
        &["each-planeswalker-has-its-own-loyalty-activation-each-turn"],
    ),
    (
        M::SorceryAbilityAnyTime,
        &["307.5"],
        &[
            "only-as-a-sorcery-waits-for-an-empty-stack",
            "only-as-a-sorcery-needs-the-activators-own-turn",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggersInSeatOrder, "gx-core::control::trigger"),
    (
        M::LoyaltyMarkPerController,
        "gx-core::control::activate::costs::loyalty",
    ),
    (M::SorceryAbilityAnyTime, "gx-core::control::activate"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook only, and no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::TriggersInSeatOrder => {
                seat_order_on_stack(g);
                Ok(())
            }
            M::LoyaltyMarkPerController => mark_whole_seat(g),
            // Compiled into the program (`program::ability`); no store rewrite.
            M::SorceryAbilityAnyTime => Ok(()),
        }
    }
}

/// Reorders the stack so a higher seat's objects are above a lower seat's
/// (a stable sort: the order within one seat is kept). The stack segment
/// lists its top first.
fn seat_order_on_stack<G: Layout>(g: &mut Game<G>) {
    let n = g.n();
    let r = g.g.regions();
    let Some(h) = zone::header_of(r.index, zone::stack(n)) else {
        return;
    };
    let (start, len) = (r.zones[h].start as usize, r.zones[h].len as usize);
    let slots = &r.slots;
    if let Some(seg) = r.order.get_mut(start..start + len) {
        seg.sort_by_key(|&s| {
            core::cmp::Reverse(slots.get(usize::from(s)).map_or(0, |x| x.controller()))
        });
    }
}

/// Copies this turn's loyalty activation mark of each permanent onto every
/// other permanent on the battlefield with the same controller.
fn mark_whole_seat<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_core::marks::link::LOYALTY;
    let n = g.n();
    let owners: Vec<(u32, u16)> = {
        let r = g.g.regions();
        let turn = r.turn_plan.turn_no as u16;
        let bf = zone::battlefield(n);
        let seats: Vec<u8> = gx_core::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.link == LOYALTY && rec.value == turn)
            .filter_map(|rec| r.slots.get((rec.owner & 0xFFFF) as usize))
            .filter(|s| s.zone == bf)
            .map(|s| s.controller())
            .collect();
        r.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == bf && seats.contains(&s.controller()))
            .map(|(i, s)| {
                let o = ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                };
                (o.to_u32(), turn)
            })
            .collect()
    };
    for (owner, turn) in owners {
        let ev = Event::new(EventKind::LinkSet, 0)
            .with_a(owner)
            .with_b(u32::from(LOYALTY) | (u32::from(turn) << 16));
        g.emit(ev)?;
    }
    Ok(())
}
