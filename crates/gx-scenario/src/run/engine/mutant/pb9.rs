//! `gx-scenario::run::engine::mutant::pb9`: the wrong engines of the partial
//! burndown lane 9 (CR 506.3f, 506.3g, 506.4a, 506.4d, 506.4e, 508.4e). A
//! fixture, never a game.
//!
//! - `RestrictionRemovesAttacker` applies a "can't attack" rule to a creature
//!   already in combat (CR 506.4a broken): the restriction is read after every
//!   action, so one that appears later pulls an attacker out.
//! - `TypeLossRemovesAtOnce` removes an attacked permanent as soon as it
//!   loses one of its types (CR 506.4d, 506.4e broken): a blocker that is
//!   still an attacked planeswalker leaves with the creature type, and a
//!   planeswalker-battle leaves with the planeswalker type though it is
//!   still a battle.
//! - `LastEnterAttackingWins` makes a second `ENTER_ATTACKING` remove the
//!   creature from combat and re-enter it at the new defender, so an
//!   already-attacking creature loses the choice the first effect gave it
//!   (CR 508.4e broken).
//! - `BattleAttacks` reads a card that is a creature and a battle as a plain
//!   creature, so `ENTER_ATTACKING` and `ENTER_BLOCKING` put it into combat
//!   (CR 506.3f, 506.3g broken).

use super::super::{Game, Layout};
use super::hooks::Hooks;
use super::Before;
use crate::run::Refusal;
use gx_prog::spell::Timing;
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::{Regions, combat_role};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_view::ce::part::Face;
use gx_view::chars::ch_flag;
use gx_view::derive::Buffer;

group! {
    Pb9;
    /// A restriction that appears after declaration pulls the attacker out
    /// (CR 506.4a broken).
    RestrictionRemovesAttacker,
    /// An attacked permanent leaves with the first of its two types, though
    /// the other still holds it in combat (CR 506.4d, 506.4e broken).
    TypeLossRemovesAtOnce,
    /// A second `ENTER_ATTACKING` overwrites an already-attacking creature's
    /// defender (CR 508.4e broken).
    LastEnterAttackingWins,
    /// A creature that is also a battle is put into combat by
    /// `ENTER_ATTACKING`/`ENTER_BLOCKING` (CR 506.3f, 506.3g broken).
    BattleAttacks,
}

/// This group's wrong engines: each is a claim-scoped guard, so none is
/// rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RestrictionRemovesAttacker,
        &["506.4a"],
        &["a-declared-attacker-stays-when-a-restriction-appears"],
    ),
    (
        M::TypeLossRemovesAtOnce,
        &["506.4d", "506.4e"],
        &[
            "a-planeswalker-creature-blocker-leaves-combat-only-when-it-is-neither",
            "an-attacked-planeswalker-battle-leaves-combat-only-when-it-is-neither",
        ],
    ),
    (
        M::LastEnterAttackingWins,
        &["508.4e"],
        &["two-enter-attacking-effects-keep-their-own-choice"],
    ),
    (
        M::BattleAttacks,
        &["506.3f", "506.3g"],
        &["a-creature-battle-never-enters-attacking-or-blocking"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RestrictionRemovesAttacker, "gx-core::control::combat"),
    (M::TypeLossRemovesAtOnce, "gx-core::control::combat"),
    (M::LastEnterAttackingWins, "gx-core::exec"),
    (M::BattleAttacks, "gx-core::exec"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the two store faults read the current `chars` and the
/// two table faults read no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// `LastEnterAttackingWins`: the second "enters attacking" routine
    /// removes its creature from combat first, so the new defender wins
    /// (CR 508.4e broken).
    fn text(self, t: &str) -> Option<String> {
        (self == M::LastEnterAttackingWins
            && t.contains("LOAD r1, #2; ENTER_ATTACKING r0, r1"))
        .then(|| t.replacen("ENTER_ATTACKING", "REMOVE_FROM_COMBAT r0; ENTER_ATTACKING", 1))
    }

    /// `BattleAttacks`: a card that is a creature and a battle loses the
    /// battle type, so the enter paths' battle guard no longer sees it
    /// (CR 506.3f, 506.3g broken).
    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        if self == M::BattleAttacks && face.types & ty::BATTLE != 0 {
            face.types &= !ty::BATTLE;
        }
    }

    /// `RestrictionRemovesAttacker` and `TypeLossRemovesAtOnce`: the store
    /// broken after an action, outside `emit`.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if !matches!(
            self,
            M::RestrictionRemovesAttacker | M::TypeLossRemovesAtOnce
        ) {
            return Ok(());
        }
        gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk)
            .map_err(|e| Refusal::Refused(format!("chars pull failed: {e:?}")))?;
        let gone: Vec<u32> = {
            let v = g.d.view();
            let r = g.g.regions();
            let n = gx_core::control::combat::rows(&*r.combat) as usize;
            r.combatants
                .get(..n)
                .unwrap_or(&[])
                .iter()
                .filter(|c| c.obj != 0)
                .filter(|c| match self {
                    M::RestrictionRemovesAttacker => {
                        c.flags & combat_role::MASK == combat_role::ATTACKER
                            && entry(&r, &v, c.obj)
                                .is_some_and(|e| e.flags & ch_flag::CANT_ATTACK != 0)
                    }
                    _ => {
                        c.flags & combat_role::MASK == combat_role::ATTACKED
                            && entry(&r, &v, c.obj).is_some_and(|e| {
                                let t = gx_view::chars::types(&e);
                                if t & ty::BATTLE != 0 {
                                    t & ty::PLANESWALKER == 0
                                } else {
                                    t & ty::CREATURE == 0
                                }
                            })
                    }
                })
                .map(|c| c.obj)
                .collect()
        };
        for o in gone {
            g.emit(Event::new(EventKind::RemoveFromCombat, 0).with_a(o))?;
        }
        Ok(())
    }
}

/// The live `chars` entry of `obj`, read from the pulled view.
fn entry<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &gx_view::derive::View<'_>,
    obj: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    let o = ObjRef::from_u32(obj);
    let s = r.slots.get(usize::from(o.slot))?;
    (s.incarnation == o.incarnation).then_some(())?;
    gx_view::chars::get(v, usize::from(o.slot))
}
