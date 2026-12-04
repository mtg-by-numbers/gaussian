//! `gx-scenario::run::engine::mutant::pb1`: the wrong engines of the partial
//! burndown lane 1 (CR 117.1c, 500.5a, 301.5d, 301.5e, 701.28b). A fixture,
//! never a game.
//!
//! - `EocIsEndOfTurn` gives an `eoc` effect the until-end-of-turn duration
//!   (CR 611.2a) instead of until end of combat (500.5a), so it lasts into the
//!   postcombat main phase.
//! - `EquipmentFollowsHost` writes the host creature's controller into every
//!   battlefield Equipment's own controller after each action (301.5d broken):
//!   an Equipment's controller is its own, never its host's.
//! - `EquipmentAttachesAnywhere` puts an Equipment that entered the
//!   battlefield during the action onto a land it does not fit (301.5e
//!   broken): the object enters attached where the real engine's attach
//!   refuses the host, so the state-based action (704.5n) takes it off and a
//!   "whenever this becomes unattached" trigger fires that the real engine
//!   never fires.
//! - `FaceUpHearsConvert` compiles the `turned-face-up` trigger word as
//!   `On::Transforms`, so it hears a convert (701.28b broken).

use super::super::{Game, Layout};
use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_prog::subtype_kinds::ty::LAND;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::ce::part::{Program, attach};

group! {
    Pb1;
    /// An `eoc` effect lasts until end of turn, not until end of combat
    /// (CR 500.5a broken).
    EocIsEndOfTurn,
    /// An Equipment's controller follows its host creature's controller
    /// (CR 301.5d broken).
    EquipmentFollowsHost,
    /// An Equipment that entered the battlefield enters attached where its
    /// host does not fit, the attach never testing the host (CR 301.5e broken).
    EquipmentAttachesAnywhere,
    /// The `turned-face-up` trigger word hears a convert (CR 701.28b broken).
    FaceUpHearsConvert,
}

/// This group's wrong engines: each is one guard proved by the scenario
/// written for it, so none is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EocIsEndOfTurn,
        &["500.5a"],
        &["until-end-of-combat-lasts-through-the-end-of-combat-step"],
    ),
    (
        M::EquipmentFollowsHost,
        &["301.5d"],
        &["an-equipment-keeps-its-controller-when-its-creature-changes-hands"],
    ),
    (
        M::EquipmentAttachesAnywhere,
        &["301.5e"],
        &["an-equipment-put-onto-a-land-enters-unattached"],
    ),
    (
        M::FaceUpHearsConvert,
        &["701.28b"],
        &["a-turned-face-up-watcher-ignores-a-convert"],
    ),
];

/// The module each wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::EquipmentFollowsHost, "gx-state::store"),
    // The attach op's host test (`gx-core::exec::attach`) lets the move enter
    // the Equipment attached to a land.
    (M::EquipmentAttachesAnywhere, "gx-core::exec"),
];

/// The snapshot and hook plan: the two store faults need the slots as they
/// were before the action; the two program faults read no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

/// The face an object shows now, for the store faults' tests.
fn is_equipment<G: Layout>(g: &Game<G>, s: &Slot) -> bool {
    g.prog.face(s.card, s.face).attach == attach::EQUIPMENT
}

impl Hooks for M {
    /// `EquipmentFollowsHost` and `EquipmentAttachesAnywhere`: the store
    /// broken after an action, outside `emit`.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        let bf = zone::battlefield(g.n());
        let none = ObjRef::NONE.to_u32();
        let slots: Vec<Slot> = g.g.regions().slots.to_vec();
        match self {
            M::EquipmentFollowsHost => {
                let stolen: Vec<(usize, u8)> = slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.zone == bf && s.attached != none)
                    .filter(|(_, s)| is_equipment(g, s))
                    .filter_map(|(i, s)| {
                        let h = store::resolve(&slots, ObjRef::from_u32(s.attached))?;
                        let hs = slots.get(usize::from(h))?;
                        (hs.zone == bf && hs.controller() != s.controller())
                            .then_some((i, hs.controller()))
                    })
                    .collect();
                for (i, ctl) in stolen {
                    g.write_slot(i, |s| {
                        s.set_controller(ctl);
                        s.ctl_base = ctl;
                    });
                }
            }
            M::EquipmentAttachesAnywhere => {
                // The land the wrong engine enters it attached to.
                let land = slots
                    .iter()
                    .position(|s| s.zone == bf && g.prog.face(s.card, s.face).types & LAND != 0);
                let Some(land) = land else { return Ok(()) };
                let host = ObjRef {
                    slot: land as u16,
                    incarnation: slots[land].incarnation,
                };
                let entered: Vec<usize> = b
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, old)| old.zone != bf)
                    .filter_map(|(i, _)| {
                        let now = slots.get(i)?;
                        (now.zone == bf && now.attached == none && is_equipment(g, now)).then_some(i)
                    })
                    .collect();
                for i in entered {
                    g.write_slot(i, |s| s.attached = host.to_u32());
                }
            }
            _ => {}
        }
        Ok(())
    }
}
