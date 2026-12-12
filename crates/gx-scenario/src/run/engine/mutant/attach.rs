//! Attachment mutations (CR 608.3c, 608.3e, 704.5p): the store broken
//! after an action, outside `emit`. The card-table ones (701.3a, 702.6a,
//! 704.5m, 704.5n, 702.16, 303.4a) live in `program`.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};
use gx_view::ce::part::{Program, attach};
use gx_view::derive::Buffer;

group! {
    Attach;
    /// The card table's equip ability attaches nothing (CR 701.3a).
    AttachIgnored,
    /// The card table's equip ability has instant timing (CR 702.6a).
    EquipAnyTime,
    /// The card table's Auras are no Auras: an illegal one becomes
    /// unattached instead of going to the graveyard (CR 704.5m).
    AuraNotAura,
    /// The card table's Equipment are Auras: an illegal one goes to the
    /// graveyard instead of becoming unattached (CR 704.5n).
    EquipmentAsAura,
    /// An unattach by any action is undone: the old link is written back (CR 704.5p).
    UnattachUndone,
    /// The card table's Aura spells have no target (CR 303.4a).
    AuraUntargeted,
    /// An Aura spell that resolves onto the battlefield is unattached (CR 608.3c).
    AuraEntersUnattached,
    /// An Aura spell whose target is illegal goes to the battlefield, not
    /// its owner's graveyard (CR 608.3e).
    IllegalAuraEnters,
    /// A permanent spell's target is not rechecked as it resolves: an Aura
    /// with an illegal target enters anyway (CR 608.3b).
    AuraTargetNotRechecked,
    /// The card table's equip ability can't target its own Equipment: the
    /// source is left out of its targets (CR 702.6a, 115.4).
    EquipExcludesSource,
    /// The card table's equip ability unattaches first: attaching to the same host attaches again (CR 701.3c).
    EquipReattaches,
    /// The Role SBA keeps the oldest Role per controller on a permanent instead
    /// of the newest (CR 704.5z).
    RoleKeepsOldest,
    /// The Role SBA ignores controller and keeps only one Role per permanent (CR 704.5z).
    RolePerHostOnly,
    /// The card table's Auras forget who must control what they enchant:
    /// "enchant creature you control" enchants anyone's (CR 303.4a, 704.5m).
    AuraHostControllerIgnored,
    /// The card table keeps only a def's first equip ability (CR 702.6d).
    EquipFirstOnly,
    /// The card table applies a def's first equip ability's target restriction
    /// to every equip ability on that def (CR 702.6c, 702.6d).
    EquipRestrictionShared,
    /// The card table keeps only a def's first fortify ability (CR 702.67c).
    FortifyFirstOnly,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::EquipAnyTime, &["702.6"]),
    (M::AttachIgnored, &["701.3a", "301.5b"]),
    (M::EquipAnyTime, &["702.6a", "301.5b"]),
    (M::AuraNotAura, &["704.5m"]),
    (M::EquipmentAsAura, &["704.5n"]),
    (M::UnattachUndone, &["704.5p"]),
    (M::AuraUntargeted, &["303.4a"]),
    (M::AuraEntersUnattached, &["608.3c"]),
    (M::IllegalAuraEnters, &["608.3e"]),
    (M::EquipReattaches, &["701.3c"]),
    (M::AuraTargetNotRechecked, &["608.3b"]),
    (M::RoleKeepsOldest, &["704.5z"]),
    (M::RolePerHostOnly, &["704.5z"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AuraHostControllerIgnored,
        &["303.4a", "704.5m"],
        &["an-aura-enchants-only-a-creature-its-controller-controls"],
    ),
    (
        M::EquipExcludesSource,
        &["702.6a"],
        &["an-equipment-creature-is-a-target-of-its-own-equip"],
    ),
    (
        M::EquipFirstOnly,
        &["702.6d"],
        &["an-equipment-with-two-equip-abilities-activates-each-on-its-own"],
    ),
    (
        M::EquipRestrictionShared,
        &["702.6c", "702.6d"],
        &["an-equip-restriction-binds-only-its-own-ability"],
    ),
    (
        M::FortifyFirstOnly,
        &["702.67", "702.67c"],
        &["a-fortification-with-two-fortify-abilities-activates-each-on-its-own"],
    ),
];

/// The module each declared wrong engine breaks (`Mutation::homes`); where
/// a rule's row names no module, its mechanism.
pub const HOMES: &[(M, &str)] = &[
    // The equip ability attaches nothing (`program::attach`).
    (M::AttachIgnored, "gx-core::exec::attach"),
    // The equip ability has instant timing (`program::attach`).
    (M::EquipAnyTime, "gx-core::exec::attach"),
    (M::EquipAnyTime, "gx-compile::keyword"),
    // The Aura spell's enchant target slot is dropped (`program`).
    (M::AuraUntargeted, "gx-compile::keyword"),
    // The Aura spell's `Attach` is undone as it enters (`attach_after`).
    (M::AuraEntersUnattached, "event"),
    // An Aura is no Aura to the state-based attachment check (`program`).
    (M::AuraNotAura, "gx-view::sba_cand"),
    // The Aura's enchant controller is dropped: its spell target keeps the
    // patch, but the host test the state-based check and the attach op read
    // (`sba_cand::attach`) and the compiled enchant row lose it.
    (M::AuraHostControllerIgnored, "gx-view::sba_cand"),
    (M::AuraHostControllerIgnored, "gx-compile::keyword"),
    // Only the first equip or fortify ability reaches the card table (`program::attach`).
    (M::EquipExcludesSource, "gx-compile::keyword"),
    (M::EquipFirstOnly, "gx-compile::keyword"),
    (M::EquipRestrictionShared, "gx-compile::keyword"),
    (M::FortifyFirstOnly, "gx-compile::keyword"),
];

/// State altered before an action by Role SBA mutations and restored afterwards.
#[derive(Default)]
pub(super) struct Saved {
    ts: Vec<(usize, u16, u32)>,
    ctl: Vec<(usize, u16, u8)>,
}

impl<G: Layout> Game<G> {
    /// Applies Role SBA mutations before an action runs.
    pub(super) fn attach_before(&mut self) -> Saved {
        let mut saved = Saved::default();
        if !matches!(
            self.mutation,
            Mutation::RoleKeepsOldest | Mutation::RolePerHostOnly
        ) || self.prog.role_subtype() == 0
        {
            return saved;
        }
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).ok();
        let bf = zone::battlefield(self.n());
        let roles: Vec<(usize, u16, u32, u8)> = {
            let slots = self.g.regions().slots;
            let v = self.d.view();
            slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.zone == bf)
                .filter_map(|(i, s)| {
                    let e = gx_view::chars::get(&v, i)?;
                    gx_view::sba_cand::is_role(&self.prog, &e)
                        .then_some((i, s.incarnation, s.timestamp, s.controller()))
                })
                .collect()
        };
        for (i, inc, ts, ctl) in roles {
            match self.mutation {
                Mutation::RoleKeepsOldest => {
                    saved.ts.push((i, inc, ts));
                    self.write_slot(i, |s| s.timestamp = u32::MAX - ts);
                }
                Mutation::RolePerHostOnly => {
                    saved.ctl.push((i, inc, ctl));
                    self.write_slot(i, |s| s.set_controller(0));
                }
                _ => {}
            }
        }
        saved
    }

    /// Applies the attachment mutation after an action.
    pub(super) fn attach_after(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let none = ObjRef::NONE.to_u32();
        let (stack, bf) = (zone::stack(n), zone::battlefield(n));
        for &(i, inc, ts) in &b.attach.ts {
            if self
                .g
                .regions()
                .slots
                .get(i)
                .is_some_and(|s| s.zone == bf && s.incarnation == inc)
            {
                self.write_slot(i, |s| s.timestamp = ts);
            }
        }
        for &(i, inc, ctl) in &b.attach.ctl {
            if self
                .g
                .regions()
                .slots
                .get(i)
                .is_some_and(|s| s.zone == bf && s.incarnation == inc)
            {
                self.write_slot(i, |s| s.set_controller(ctl));
            }
        }
        if !matches!(
            self.mutation,
            Mutation::UnattachUndone
                | Mutation::AuraEntersUnattached
                | Mutation::IllegalAuraEnters
                | Mutation::AuraTargetNotRechecked
        ) {
            return Ok(());
        }
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            match self.mutation {
                Mutation::UnattachUndone
                    if now.zone == old.zone
                        && now.incarnation == old.incarnation
                        && old.attached != none
                        && now.attached == none =>
                {
                    self.write_slot(i, |s| s.attached = old.attached);
                }
                Mutation::AuraEntersUnattached
                    if old.zone == stack && now.zone == bf && now.attached != none =>
                {
                    self.write_slot(i, |s| s.attached = none);
                }
                Mutation::IllegalAuraEnters | Mutation::AuraTargetNotRechecked
                    if old.zone == stack
                        && now.zone != bf
                        && now.zone != stack
                        && self.prog.face(now.card, now.face).attach == attach::AURA =>
                {
                    self.move_slot_dirty(i, now.zone, bf, Pos::Bottom)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
