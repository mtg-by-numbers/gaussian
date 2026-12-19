//! `gx-scenario::run::engine::mutant::pb12`: the wrong engines of the partial
//! burndown lane 12 (CR 101.2a, 301.7b, 306.5a, 310.4a, 310.9e, 310.9g).
//! A fixture, never a game.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_state::event::{EmitDerived, Event, EventKind, designation, facet};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::part::{Face, Op, Program, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

group! {
    Pb12;
    /// An effect that removes every ability is stamped newest again after
    /// every action, so a grant that came later never survives it
    /// (CR 101.2a broken).
    RemovalBeatsGrant,
    /// The program answers a printed loyalty of 0, so a planeswalker off the
    /// battlefield has no loyalty number (CR 306.5a broken).
    PrintedLoyaltyZero,
    /// The program answers a printed defense of 0 (CR 310.4a broken).
    PrintedDefenseZero,
    /// "The player who protects it" compiles to the ability's own controller
    /// instead of the source battle's protector (CR 310.9e broken).
    ProtectorAtomReadsController,
    /// A battle that stops being a battle has its protector rewritten to its
    /// controller (CR 310.9g broken).
    ProtectorFollowsCopy,
    /// A Vehicle that becomes a creature serves a 0/0 printed size
    /// (CR 301.7b broken).
    VehicleSizeZero,
}

/// This group's wrong engines: each one is a claim-scoped guard, so none is
/// rule-wide (a rule-wide row would try the wrong engine on every scenario
/// that cites the id).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RemovalBeatsGrant,
        &["101.2a"],
        &["a-later-grant-survives-an-earlier-removal"],
    ),
    (
        M::PrintedLoyaltyZero,
        &["306.5a"],
        &["a-planeswalkers-loyalty-off-the-battlefield-is-printed"],
    ),
    (
        M::PrintedDefenseZero,
        &["310.4a"],
        &["a-battles-defense-off-the-battlefield-is-printed"],
    ),
    (
        M::ProtectorAtomReadsController,
        &["310.9e"],
        &["the-player-who-protects-it-means-its-protector"],
    ),
    (
        M::ProtectorFollowsCopy,
        &["310.9g"],
        &["a-battle-keeps-its-protector-when-it-stops-being-a-battle"],
    ),
    (
        M::VehicleSizeZero,
        &["301.7b"],
        &[
            "a-crewed-vehicle-has-its-printed-size",
            "a-crewed-vehicle-with-a-counted-power-keeps-its-printed-toughness",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RemovalBeatsGrant, "gx-view::ce"),
    (M::PrintedLoyaltyZero, "gx-view::chars"),
    (M::PrintedDefenseZero, "gx-view::chars"),
    (M::ProtectorAtomReadsController, "gx-prog::filter"),
    (M::ProtectorFollowsCopy, "gx-state::store"),
    (M::VehicleSizeZero, "gx-view::chars"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the after hooks need no slot or life snapshot, and no
/// `before` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// `VehicleSizeZero`: a Vehicle's face serves a 0/0 printed size, so the
    /// permanent that becomes a creature is no 3/3 (CR 301.7b broken).
    fn row(self, ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        if self == M::VehicleSizeZero && ctx.is_vehicle {
            face.power = 0;
            face.toughness = 0;
        }
    }

    /// The store (and the layer-1 entry) broken after an action, outside
    /// `emit`.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::RemovalBeatsGrant => removal_beats_grant(g),
            M::ProtectorFollowsCopy => protector_follows_copy(g),
            _ => Ok(()),
        }
    }
}

/// Notes that records changed outside `emit`: the next `ce` refresh rebuilds
/// its entries and `chars` re-derives every slot (03 "Incremental behaviour").
fn mark_records<G: Layout>(g: &mut Game<G>) {
    {
        let mut dr = g.d.regions();
        dr.bump_ce_records();
    }
    g.touched(None, None, facet::CE);
}

/// [`M::RemovalBeatsGrant`] (CR 101.2a broken): every layer-6 "lose all
/// abilities" entry — a static's or an effect's — takes the newest timestamp
/// after each action, so it applies after, and undoes, every grant a later
/// effect made. Removing an ability is no "can't", so the later grant must win
/// (CR 613.7).
fn removal_beats_grant<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk)
        .map_err(|e| Refusal::Refused(format!("chars pull failed: {e:?}")))?;
    // The removal entries' sources, and the newest stamp in the game: the
    // static's entry stamp is its source's `TIMESTAMP` (CR 613.7a), the
    // effect record's is `rec.ts`.
    let (sources, newest) = {
        let v = g.d.view();
        let mut newest = 0u32;
        let mut sources = Vec::new();
        for e in gx_view::ce::entries(&v) {
            newest = newest.max(e.ts);
            if e.layer == layer::L6
                && g.prog
                    .part(e.routine, e.part)
                    .is_some_and(|p| p.op == Op::RemoveAll)
            {
                let si = usize::from(ObjRef::from_u32(e.src).slot);
                if !sources.contains(&si) {
                    sources.push(si);
                }
            }
        }
        let r = g.g.regions();
        for s in r.slots.iter() {
            newest = newest.max(s.timestamp);
        }
        (sources, newest)
    };
    if sources.is_empty() {
        return Ok(());
    }
    {
        let r = g.g.regions();
        for (i, si) in sources.into_iter().enumerate() {
            if let Some(s) = r.slots.get_mut(si) {
                s.timestamp = newest.saturating_add(1 + i as u32);
            }
        }
    }
    mark_records(g);
    // Every slot is walked again: the re-stamped entry reaches the whole board.
    let slots = g.g.regions().slots.len();
    for si in 0..slots {
        g.touched(Some(si), None, facet::TIMESTAMP);
    }
    Ok(())
}

/// [`M::ProtectorFollowsCopy`] (CR 310.9g broken): a permanent that carries a
/// protector designation but is no longer a battle (it became a copy of a
/// creature, or lost the battle type) is re-designated to its controller, as
/// though the designation belonged to the type.
fn protector_follows_copy<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk)
        .map_err(|e| Refusal::Refused(format!("chars pull failed: {e:?}")))?;
    let bf = zone::battlefield(g.n());
    let changes: Vec<(u32, u8)> = {
        let v = g.d.view();
        let r = g.g.regions();
        r.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == bf)
            .filter_map(|(i, s)| {
                gx_state::event::emit::protector_of(s.cmdr)?;
                let e = chars::get(&v, i)?;
                (chars::types(&e) & gx_prog::subtype_kinds::ty::BATTLE == 0)
                    .then(|| (i, e.controller()))
            })
            .map(|(i, ctl)| {
                let s = &r.slots[i];
                (
                    ObjRef {
                        slot: i as u16,
                        incarnation: s.incarnation,
                    }
                    .to_u32(),
                    ctl,
                )
            })
            .collect()
    };
    for (obj, ctl) in changes {
        let ev = Event::new(EventKind::Designate, 0)
            .with_a(obj)
            .with_c(u32::from(designation::PROTECTOR) | (u32::from(ctl) + 1) << 8);
        g.emit(ev)?;
    }
    Ok(())
}

