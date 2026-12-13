//! `gx-scenario::run::engine::mutant::cr_702b`: wrong engines for the
//! evasion keywords of the 702 band (CR 702.111, 702.118). Each reads the
//! card table wrongly: the def's keyword bit is dropped from its layer-0
//! face (read by `keyword::dropped_keywords`). A fixture, never a game.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_core::control::combat as cb;
use gx_core::control::{Ctx, DecisionKind};
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::Full;
use gx_state::zone;
use gx_view::chars::kw;
use gx_view::derive::ViewId;

group! {
    Cr702b;
    /// The card table drops menace: it is no evasion ability (CR 702.111a, 702.111c).
    MenaceNotEvasion,
    /// The card table drops skulk: it is no evasion ability (CR 702.118a, 702.118c).
    SkulkNotEvasion,
    /// The card table drops devoid: the face keeps its colours (CR 702.114a, 604.3).
    DevoidIgnored,
    /// The card table drops split second (CR 702.61, 702.61a, 702.61b, 702.61c).
    SplitSecondIgnored,
    /// The card table drops changeling (CR 702.73, 702.73a).
    ChangelingIgnored,
    /// The card table drops exalted (CR 702.83, 702.83a, 702.83b, 506.5).
    ExaltedIgnored,
    /// Exalted triggers even when two creatures attack together (CR 702.83b).
    ExaltedOnTwoAttackers,
    /// The card table drops flanking (CR 702.25, 702.25a, 702.25b).
    FlankingIgnored,
    /// The card table drops ward (CR 702.21, 702.21a).
    WardIgnored,
    /// Granted ward static parts drop their ward cost byte (CR 702.21a).
    GrantedWardIgnored,
    /// The card table drops hexproof-from (CR 702.11d, 702.11e, 702.11f, 702.11g).
    HexproofFromIgnored,
    /// The card table drops protection from everything (CR 702.16j).
    ProtectionEverythingIgnored,
    /// The card table's fortify ability has instant timing (CR 702.67a).
    FortifyAnyTime,
    /// The card table's fortify ability drops the land test and allows targeting a creature (CR 702.67a, 301.6).
    FortifyTargetsCreature,
    /// The card table's outlast ability has instant timing (CR 702.107a).
    OutlastAnyTime,
    /// Intimidate is read as fear: only artifact and black creatures may block
    /// (wrong, CR 702.13b).
    IntimidateReadAsFear,
    /// Shroud is read as hexproof: its controller may still target it (wrong,
    /// CR 702.18a).
    ShroudReadAsHexproof,
    /// A protection from two qualities keeps only the first (wrong, CR 702.16g).
    ProtectionFirstQualityOnly,
    /// A protection from each colour keeps only the last colour (wrong, CR 702.16i).
    ProtectionLastColourOnly,
    /// Every fortify ability of a Fortification costs what its first does
    /// (wrong, CR 702.67c).
    FortifySharedCost,
    /// A poisonous trigger gives its poison to its controller, not the damaged
    /// player (wrong, CR 702.70a).
    PoisonousToController,
    /// Instances of battle cry are redundant: a second one adds no trigger
    /// (wrong, CR 702.91b).
    BattleCryInstancesRedundant,
    /// Outlast does not tap its creature (wrong, CR 702.107a).
    OutlastUntapped,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::HexproofFromIgnored, &["702.11f"]),
    (M::MenaceNotEvasion, &["702.111"]),
    (M::MenaceNotEvasion, &["702.111a"]),
    (M::MenaceNotEvasion, &["702.111", "702.111a", "702.111c"]),
    (M::SkulkNotEvasion, &["702.118", "702.118a", "702.118c"]),
    (M::DevoidIgnored, &["702.114", "702.114a"]),
    (
        M::SplitSecondIgnored,
        &["702.61", "702.61a", "702.61b", "702.61c"],
    ),
    (M::ChangelingIgnored, &["702.73", "702.73a"]),
    (M::ExaltedIgnored, &["702.83", "702.83a", "702.83b"]),
    (M::FlankingIgnored, &["702.25", "702.25a", "702.25b"]),
    (M::WardIgnored, &["702.21", "702.21a"]),
    (
        M::HexproofFromIgnored,
        &["702.11d", "702.11e", "702.11f", "702.11g"],
    ),
    (M::ProtectionEverythingIgnored, &["702.16j"]),
    (M::FortifyAnyTime, &["702.67a"]),
    (M::FortifyTargetsCreature, &["702.67a", "301.6"]),
    (M::OutlastAnyTime, &["702.107", "702.107a"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GrantedWardIgnored,
        &["702.21a"],
        &[
            "ward-respects-layer-six-timestamps-and-removal",
            "a-ward-granted-after-a-removal-still-applies",
        ],
    ),
    (
        M::ExaltedOnTwoAttackers,
        &["702.83b", "506.5"],
        &[
            "exalted-pumps-a-lone-attacker",
            "two-declared-attackers-do-not-attack-alone",
        ],
    ),
    (
        M::IntimidateReadAsFear,
        &["702.13"],
        &["intimidate-twice-needs-a-shared-colour"],
    ),
    (
        M::ShroudReadAsHexproof,
        &["702.18"],
        &["shroud-twice-is-not-targeted-by-anyone"],
    ),
    (
        M::ProtectionFirstQualityOnly,
        &["702.16g"],
        &["protection-from-two-colours-twice"],
    ),
    (
        M::ProtectionLastColourOnly,
        &["702.16i"],
        &["protection-from-each-colour"],
    ),
    (
        M::FortifySharedCost,
        &["702.67c"],
        &["a-fortification-with-two-fortify-abilities-activates-each-on-its-own"],
    ),
    (
        M::PoisonousToController,
        &["702.70a"],
        &["a-poisonous-creature-gives-poison-with-combat-damage"],
    ),
    (
        M::BattleCryInstancesRedundant,
        &["702.91b"],
        &["two-battle-cry-instances-each-trigger-separately"],
    ),
    (
        M::OutlastUntapped,
        &["702.107a"],
        &["outlast-puts-a-counter-at-sorcery-speed"],
    ),
];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // Fortify timing check dropped (`program::attach`).
    (M::FortifyAnyTime, "gx-core::control::activate"),
    // Fortify land-only host check dropped (`program::attach`).
    (M::FortifyTargetsCreature, "gx-core::control::activate"),
    (M::FortifyTargetsCreature, "gx-core::exec"),
];

/// Rewrites the layer-0 face the way a swapping wrong engine reads it
/// (CR 702.13b, 702.16g, 702.16i, 702.18a).
pub(in crate::run::engine) fn face(face: &mut gx_view::ce::part::Face, m: Mutation) {
    let swap = |face: &mut gx_view::ce::part::Face, from: u64, to: u64| {
        if face.keywords & from != 0 {
            face.keywords = face.keywords & !from | to;
        }
    };
    // The five colour bits of `protection` (the rest are flags).
    const COLOURS: u8 = 0b1_1111;
    let colours = face.protection & COLOURS;
    match m {
        Mutation::IntimidateReadAsFear => swap(face, kw::INTIMIDATE, kw::FEAR),
        Mutation::ShroudReadAsHexproof => swap(face, kw::SHROUD, kw::HEXPROOF),
        Mutation::ProtectionFirstQualityOnly if colours != 0 => {
            face.protection = face.protection & !COLOURS | colours.isolate_lowest_one();
        }
        Mutation::ProtectionLastColourOnly if colours != 0 => {
            face.protection = face.protection & !COLOURS | 1 << (7 - colours.leading_zeros());
        }
        _ => {}
    }
}

/// A routine's text as a text-reading wrong engine reads it (CR 702.70a).
pub(in crate::run::engine) fn text(t: &str, m: Mutation) -> Option<String> {
    (m == Mutation::PoisonousToController)
        .then(|| t.replace("ADD_COUNTERS ctx.event_a", "ADD_COUNTERS ctx.controller"))
}

impl Mutation {
    /// The keyword bits the card table drops under this mutation.
    pub(in crate::run::engine) fn cr702b_keywords(self) -> u64 {
        match self {
            Mutation::MenaceNotEvasion => kw::MENACE,
            Mutation::SkulkNotEvasion => kw::SKULK,
            Mutation::DevoidIgnored => kw::DEVOID,
            Mutation::SplitSecondIgnored => kw::SPLIT_SECOND,
            Mutation::ChangelingIgnored => kw::CHANGELING,
            Mutation::ExaltedIgnored => kw::EXALTED,
            Mutation::FlankingIgnored => kw::FLANKING,
            Mutation::WardIgnored => kw::WARD,
            Mutation::HexproofFromIgnored => kw::HEXPROOF_FROM,
            _ => 0,
        }
    }
}

impl<G: Layout> Game<G> {
    /// Breaks CR 702.83b after `DeclareAttackers` completes: when two or more
    /// creatures were declared as attackers (not put onto the battlefield
    /// attacking), pends exalted triggers for the first declared attacker as if
    /// it had attacked alone.
    pub(in crate::run::engine) fn cr_702b_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.mutation != Mutation::ExaltedOnTwoAttackers || !b.declaring_attackers {
            return Ok(());
        }
        if self
            .pending()?
            .is_some_and(|d| d.kind == DecisionKind::DeclareAttackers)
        {
            return Ok(());
        }
        let active = self.g.regions().turn_plan.active;
        let mut declared_count = 0usize;
        let mut first_obj = 0u32;
        for i in 0..cb::n_rows(&mut *self.g) {
            let Some(c) = cb::row(&mut *self.g, i) else {
                continue;
            };
            let declared = c.flags & combat_flag::ENTERED == 0;
            if !declared || c.flags & combat_role::MASK != combat_role::ATTACKER {
                continue;
            }
            if declared_count == 0 {
                first_obj = c.obj;
            }
            declared_count += 1;
        }
        if declared_count < 2 {
            return Ok(());
        }
        let already_pended = {
            let r = self.g.regions();
            r.pending.iter().enumerate().any(|(i, p)| {
                !zone::bit(r.pending_free, i)
                    && p.ability == gx_core::trigger::keyword::EXALTED_PUMP
            })
        };
        if already_pended {
            return Ok(());
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let _ = cx.pull(ViewId::Chars);
            gx_core::trigger::keyword::exalted_attacks_alone::<Full, Counts, G>(
                cx.g,
                cx.d,
                cx.log,
                active,
                first_obj,
                cx.env.derive.prog,
            )
            .map_err(gx_core::trigger::step_error)
        })
    }
}
