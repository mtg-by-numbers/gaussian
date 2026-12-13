//! `gx-scenario::run::engine::mutant::cr2_combat`: the wrong engines of the
//! wave-2 `combat` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use gx_core::control::combat as cb;
use gx_core::control::combat::require::GOAD;
use gx_prog::spell::Timing;
use gx_state::event::{Event, EventKind};
use gx_state::zone;
use gx_view::ce::part::{Face, Op, Program};
use gx_view::chars::kw;
use std::any::Any;

group! {
    Cr2Combat;
    /// "Whenever a creature attacks" watches blocks instead (CR 508.1m, 508.3a).
    AttacksReadAsBlocks,
    /// "Whenever a creature you control attacks" watches every seat's
    /// attackers (CR 508.3c).
    AttacksYouReadAsAny,
    /// An attack trigger that names a defender fires for any attack, whatever
    /// its creature attacks (CR 508.3a).
    AttackTriggerIgnoresDefender,
    /// "Whenever a creature blocks" watches attacks instead (CR 509.1i, 509.3a).
    BlocksReadAsAttacks,
    /// "Whenever a creature deals combat damage" watches blocks instead (CR 510.3a).
    DamageReadAsBlocks,
    /// A creature declared against a seat attacks the first opponent
    /// instead, so only one seat is ever defending (CR 506.2, 506.2a).
    OnlyFirstOpponentDefends,
    /// A rules effect is applied with the layer-2 effects, before layer 4
    /// has changed what its objects are and before layer 7 has set their
    /// final power and toughness, not after every other effect (CR 613.11).
    RulesAppliedEarly,
    /// "Attacks each combat if able" is never made a requirement (CR 508.1d).
    MustAttackDropped,
    /// "Attacks each combat if able" reads as "can't attack" (CR 508.1d, 508.1c).
    MustAttackAsCant,
    /// "Can't attack" yields to "must attack": when a creature has both, the
    /// restriction is dropped so the requirement wins (CR 101.2).
    CantYieldsToRequirement,
    /// A goad requires the creature to attack but not to avoid its goader
    /// (CR 701.15b).
    GoadAvoidsNoOne,
    /// A goad never ends: it is indefinite, not until its controller's
    /// next turn (CR 701.15a).
    GoadNeverEnds,
    /// A goad requires nothing: the creature need not attack at all
    /// (CR 701.15b).
    GoadRequiresNothing,
    /// A second goad by the same player adds another combat requirement
    /// instead of having no effect (CR 701.15d).
    RepeatGoadAddsRequirement,
    /// Block requirements ("blocks if able", "must be blocked", lure) are
    /// dropped from the card table (CR 509.1c).
    BlockReqDropped,
    /// Attack costs are dropped from the card table (CR 508.1g-508.1j).
    AttackCostDropped,
    /// Block costs are dropped from the card table (CR 509.1d-509.1f).
    BlockCostDropped,
    /// "Can't be blocked by objects that pass the filter" is dropped from the
    /// card table, so every blocker may block (CR 509.1b).
    BlockedByIgnored,
    /// A tax on "you or planeswalkers you control" is served as a tax on the
    /// seat alone, so attacking a planeswalker that seat controls is free
    /// (CR 508.1h).
    TaxIgnoresWalkers,
    /// A tax's "as long as this is untapped" or "as long as this is attacking"
    /// is dropped: the tax is charged whether or not its source is untapped
    /// or attacking (CR 611.3a).
    TaxIgnoresCondition,
    /// "Can't attack or block unless you control another creature with power
    /// N or greater" reads as a plain restriction: the program serves no
    /// `UNLESS_OTHER_POWER` condition, so the static is built into the layer
    /// walk and the "unless" never lifts it (CR 508.1c, 509.1b).
    UnlessDropped,
    /// The "unless" reads one power higher than the card says, so a creature
    /// of exactly the printed power no longer lifts the restriction
    /// (CR 508.1c, 509.1b).
    UnlessThresholdOffByOne,
    /// The program reports no "can't ... unless" static, so neither the layer
    /// build nor combat restricts (CR 508.1c, 509.1b).
    UnlessFlagOff,
    /// An "unless" static's zone list excludes the battlefield and its part
    /// drops `self_only`, pinning `combat::rule::unless`'s zone and `self_only`
    /// gates (CR 508.1c, 509.1b, 604.5).
    UnlessIgnoresZoneAndSelfOnly,
    /// An ability on the stack drops its source's LKI snapshot when the
    /// source leaves its zone (CR 113.7a, 608.2h).
    AbilitySourceLkiDropped,
    /// Trample over planeswalkers reads as plain trample: the excess never
    /// reaches the planeswalker's controller (CR 702.19c, 702.19e).
    TrampleOverPwIsPlain,
    /// Plain trample sends the excess past a planeswalker to its controller,
    /// as trample over planeswalkers does (CR 702.19f).
    PlainTrampleOverflows,
}

/// The `gx_state::mutant::on` name a variant turns on beside its table: the
/// requirements an effect sets are rule bits, not rows of the card table.
pub const POINTS: &[(M, &str)] = &[(M::BlockReqDropped, "effect-block-req-ignored")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::AttacksReadAsBlocks, &["508.1m", "508.2a", "508.2b", "508.3a"]),
    (M::AttacksYouReadAsAny, &["508.3c", "508.3"]),
    (M::BlocksReadAsAttacks, &["509.1i", "509.2a", "509.3a", "509.3"]),
    (M::OnlyFirstOpponentDefends, &["506.2", "506.2a", "802.4", "806.1"]),
    (M::DamageReadAsBlocks, &["510.3a", "603.2a"]),
    (M::RulesAppliedEarly, &["613.11", "613.9"]),
    (M::MustAttackDropped, &["508.1d"]),
    (M::MustAttackAsCant, &["508.1d"]),
    // Each claims only the ids all of whose scenarios it fails: with its
    // goader the one player left a goaded creature has no one to avoid, so
    // 701.15b's scenarios fall to `GoadRequiresNothing` alone.
    (M::GoadAvoidsNoOne, &["701.15c"]),
    (M::RepeatGoadAddsRequirement, &["701.15d"]),
    (M::BlockReqDropped, &["509.1c"]),
    (M::AttackCostDropped, &["508.1g", "508.1h", "508.1i", "508.1j"]),
    (M::BlockCostDropped, &["509.1d", "509.1e", "509.1f"]),
    // `702.15c` and `702.2e` span both snapshotted ability sources and departed
    // event-group members, so `keyword::LkiKeywordsDropped` claims those ids.
    (M::AbilitySourceLkiDropped, &["113.7a"]),
    (M::TrampleOverPwIsPlain, &["702.19c", "702.19e"]),
    (M::PlainTrampleOverflows, &["702.19f"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact. CR 101.2 is a
/// golden rule with homes outside combat (a can't-lose effect, #1338), so
/// its combat face is proven on the combat scenario alone.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The two goad wrong engines below break the scenario word's program, which
    // a goad of a real card (`goad_real`'s scenario) does not use, so they claim
    // only the scenarios written with that word.
    (
        M::GoadNeverEnds,
        &["701.15", "701.15a"],
        &[
            "a-goad-lasts-until-its-goaders-next-turn",
            "a-goaded-creature-may-attack-its-goader-when-none-else-is-left",
        ],
    ),
    (
        M::GoadRequiresNothing,
        &["701.15b"],
        &[
            "a-goaded-creature-attacks-each-combat-and-avoids-its-goader",
            "a-goaded-creature-may-attack-its-goader-when-none-else-is-left",
        ],
    ),
    (
        M::CantYieldsToRequirement,
        &["101.2"],
        &["a-cant-beats-a-requirement"],
    ),
    // The three "can't ... unless" wrong engines claim only the scenarios
    // written for them: other scenarios cite 508.1c and 509.1b for plain
    // restrictions, which these leave alone.
    (
        M::UnlessDropped,
        &["508.1c"],
        &["a-restriction-with-an-unless-lifts-with-a-big-creature"],
    ),
    (
        M::UnlessThresholdOffByOne,
        &["508.1c"],
        &[
            "a-restriction-with-an-unless-lifts-with-a-big-creature",
            "a-restriction-with-an-unless-reads-current-power",
        ],
    ),
    (
        M::UnlessFlagOff,
        &["508.1c", "509.1b"],
        &[
            "a-restriction-with-an-unless-holds-without-a-big-creature",
            "a-block-restriction-with-an-unless-reads-current-power",
        ],
    ),
    (
        M::UnlessIgnoresZoneAndSelfOnly,
        &["508.1c", "509.1b"],
        &[
            "a-restriction-with-an-unless-holds-without-a-big-creature",
            "a-block-restriction-with-an-unless-reads-current-power",
        ],
    ),
    // The other attack-cost scenarios tax a creature itself, which this
    // wrong engine leaves alone.
    (
        M::TaxIgnoresWalkers,
        &["508.1g", "508.1h"],
        &["an-attack-tax-on-you-or-your-planeswalkers"],
    ),
    // Scoped like `TaxIgnoresWalkers`: the other scenarios citing 611.3a gate
    // a layer part, which a check flag never carries.
    (
        M::TaxIgnoresCondition,
        &["611.3a", "508.1g", "509.1d"],
        &[
            "an-attack-tax-only-while-untapped",
            "a-block-tax-only-while-attacking",
        ],
    ),
    // `BlockedByIgnored` drops one check of one kind, so it claims only the
    // scenarios written for it: every other scenario citing 509.1b tests the
    // rule bit, the Ring-bearer or an "unless" static, which it leaves alone.
    (
        M::BlockedByIgnored,
        &["509.1b"],
        &[
            "cant-be-blocked-by-small-creatures",
            "a-static-forbids-only-the-blockers-it-names",
            "an-aura-forbids-blockers-of-the-creature-it-enchants",
            "a-static-over-every-controllers-creatures-forbids-blockers",
        ],
    ),
    // `AttackTriggerIgnoresDefender` drops the defender bits of the two attack
    // words only, so it claims only the scenario written for them: the other
    // scenarios citing 508.3a use "whenever a creature attacks" or "whenever
    // this creature attacks", which carry no defender bits to drop.
    (
        M::AttackTriggerIgnoresDefender,
        &["508.3a"],
        &["a-creature-attacking-you-triggers-once-each"],
    ),
];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[(M::AbilitySourceLkiDropped, "gx-state::store")];

impl super::hooks::Hooks for M {
    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        match self {
            M::TrampleOverPwIsPlain => face.trample_over_planeswalkers = false,
            M::PlainTrampleOverflows if face.keywords & kw::TRAMPLE != 0 => {
                face.trample_over_planeswalkers = true;
            }
            _ => {}
        }
    }

    fn attack<G: Layout>(self, g: &Game<G>, seat: u8, slot: u16, t: u32) -> (u16, u32) {
        match self {
            M::OnlyFirstOpponentDefends if t < cb::TARGET_OBJ => {
                let first = (0..g.seats).find(|&s| s != seat).map_or(t, u32::from);
                (slot, first)
            }
            _ => (slot, t),
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::AbilitySourceLkiDropped {
            return drop_ability_source_lki(g, false);
        }
        if self != M::RepeatGoadAddsRequirement {
            return Ok(());
        }
        // When a seat has goaded a creature two or more times, a broken engine
        // that counts duplicate goads lets that seat strictly outweigh any
        // goader with fewer goads on the same creature (CR 701.15d broken).
        let drop_ids = repeat_goad_outweighed(g);
        for k in drop_ids {
            g.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
        }
        Ok(())
    }
}

/// Drops every stack ability's reference on its departed source's `Lki` row
/// (CR 113.7a, 608.2h broken): the ability reads its source's live state,
/// which a departed source has none of. `activated_only` leaves triggered
/// abilities' rows in place, for a lane proving the activated half.
pub(super) fn drop_ability_source_lki<G: Layout>(
    g: &mut Game<G>,
    activated_only: bool,
) -> Result<(), Refusal> {
    let mut to_drop: Vec<usize> = Vec::new();
    {
        let r = g.g.regions();
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        for &slot in stack {
            let si = usize::from(slot);
            let Some(s) = r.slots.get(si) else {
                continue;
            };
            let gone = s.stack_source != 0
                && gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(s.stack_source))
                    .is_none();
            let activated = s.cast_flags & gx_state::event::push_ability::ACTIVATED != 0;
            if gone
                && (!activated_only || activated)
                && s.cast_flags & gx_state::event::push_ability::LKI_MASK != 0
            {
                to_drop.push(si);
            }
        }
    }
    for si in to_drop {
        g.write_slot(si, |sl| {
            sl.cast_flags &= !gx_state::event::push_ability::LKI_MASK;
        });
    }
    Ok(())
}

/// Indices of goad records strictly outweighed by another seat's repeat goad
/// on the same creature.
fn repeat_goad_outweighed<G: Layout>(g: &mut Game<G>) -> Vec<usize> {
    let mut active: Vec<(usize, u32, usize)> = Vec::new();
    {
        let r = g.g.regions();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free || rec.scope == 0 {
                continue;
            }
            let is_goad = g
                .prog
                .part(rec.routine, rec.part)
                .is_some_and(|x| x.op == Op::Rule && x.p == GOAD);
            if is_goad {
                active.push((k, rec.scope, usize::from(rec.controller())));
            }
        }
    }
    let mut out = Vec::new();
    for &(k, scope, ctl) in &active {
        let mut counts = [0u8; 8];
        for &(_, s, c) in &active {
            if s == scope
                && let Some(slot) = counts.get_mut(c)
            {
                *slot = slot.saturating_add(1);
            }
        }
        let max = counts.iter().copied().max().unwrap_or(0);
        if max >= 2 && counts.get(ctl).copied().unwrap_or(0) < max {
            out.push(k);
        }
    }
    out
}
