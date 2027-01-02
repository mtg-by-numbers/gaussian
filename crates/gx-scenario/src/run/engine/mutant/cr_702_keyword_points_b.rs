// group: Cr702KeywordPointsB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_keyword_points_b`: engine points
//! for the keyword rules past CR 702.20 that only a store-rewriting or
//! card-rewriting wrong engine used to prove (#6230). Each variant turns on
//! one `gx_state::mutant` point, a wrong branch where the rule is carried
//! out: the shadow block check and the exalted count of
//! `gx-core::control::combat`; phasing in `gx-core::control::phasing`,
//! `gx-core::exec`, `gx-core::control::step` and a departure's walk; the
//! static count of `gx-view::chars::scope` and a resolving effect's "each"
//! loop in `gx-core::exec`; the kicker, escalate and affinity costs of
//! `gx-core::control::cast` and the kick reads of `gx-core::exec` and
//! `gx-core::trigger`; the toxic results of `gx-core::act` and
//! `gx-core::trigger`; and the ascend checks of `gx-core::control::ascend`.
//! A variant that replaces a fixture of the same mistake keeps its name and
//! rows. Compiled in a debug build only.

group! {
    Cr702KeywordPointsB;
    /// Shadow is no evasion: a creature without shadow may block one with it
    /// (CR 702.28a).
    ShadowBlockedByAny,
    /// A creature with shadow may block a creature without it (CR 702.28b).
    ShadowBlockerMayBlockAny,
    /// A static's count of the permanents a seat controls counts a phased-out
    /// one (CR 702.26b).
    StaticCountSeesPhasedOut,
    /// A resolving effect's "each" loop reaches a phased-out permanent
    /// (CR 702.26e).
    EffectReachesPhasedOut,
    /// A continuous effect on a phased-out permanent waits for it to phase in
    /// rather than end (CR 702.26f).
    PhasedOutEffectsWait,
    /// The attachments of a permanent that phases out stay phased in
    /// (CR 702.26g).
    AttachmentStaysIn,
    /// An attachment that phased out indirectly phases in on its own
    /// controller's untap step, not with its host (CR 702.26h).
    IndirectIsDirect,
    /// An attached permanent that phases in comes back unattached
    /// (CR 702.26i).
    PhasedInUnattached,
    /// An attached permanent that phases out is unattached as it goes
    /// (CR 702.26j).
    PhasingEmitsUnattach,
    /// A phased-out permanent stays in the game when its owner leaves it
    /// (CR 702.26k).
    PhasedOutStaysOnLeaving,
    /// Two kicker costs are read as "or": paying the later one drops the
    /// earlier (CR 702.33b).
    KickersOneOrTheOther,
    /// Multikicker is charged once however many times it is paid
    /// (CR 702.33c).
    MultikickerChargedOnce,
    /// A spell's kick count reads only whether it was kicked (CR 702.33e).
    KickCountReadAsKicked,
    /// An "if it was kicked with its Nth kicker" intervening trigger
    /// condition holds for any kick (CR 702.33f, 603.4).
    KickedWithAnyKick,
    /// A mode chosen past the first costs nothing more: escalate's surcharge
    /// is dropped from the total (CR 702.120a).
    SurchargeFree,
    /// Noncombat damage from a toxic source also gives poison equal to its
    /// total toxic value (CR 702.164c, 120.3g).
    ToxicIgnoresCombatFlag,
    /// A granted toxic replaces the source's total toxic value instead of
    /// adding to it (CR 702.164b).
    GrantedToxicReplacesTotal,
    /// A permanent that phased out together with others until an event phases in at its untap step
    /// (CR 610.4a).
    PhasedOutSetDoesNotWait,
    /// A source that is phased out counts as one that left the battlefield (CR 702.26d, 610.4b).
    PhasedOutSourceHasLeft,
    /// Affinity for a card type reduces the spell's cost by nothing
    /// (CR 702.41a).
    AffinityCountsNothing,
    /// Only the first instance of affinity reduces the cost (CR 702.41b).
    AffinityFirstOnly,
    /// Affinity for a subtype counts every permanent its caster controls
    /// regardless of subtype (CR 702.41a, 205.3).
    AffinitySubtypeCountsAll,
    /// Exalted triggers even when two creatures attack together (CR 702.83b).
    ExaltedOnTwoAttackers,
    /// An Ascend permanent gives the city's blessing at nine permanents
    /// instead of ten (CR 702.131b).
    AscendStaticAtNine,
    /// Only one seat holds the city's blessing at a time (CR 702.131c).
    BlessingOneSeat,
    /// An Ascend permanent gives the blessing only after the triggers have
    /// looked, so blessing-gated effects are not applied before they do
    /// (CR 702.131d).
    AscendAfterTriggers,
    /// Two permanents that count give an enduring story, not three (CR 702.195a).
    StoriedAtTwo,
    /// A legendary artifact counts twice for storied (CR 702.195a).
    StoryCountsEachKind,
    /// Any player's enduring story is everybody's (CR 702.195b).
    StoryReadAnySeat,
    /// The story is given only after the triggers have looked (CR 702.195c).
    StoryAfterTriggers,
    /// A permanent that gives a designation is passed over, as if its card
    /// had no static ability (CR 702.131b).
    DesignationGiverPassedOver,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ShadowBlockedByAny, "shadow-blocked-by-any"),
    (M::ShadowBlockerMayBlockAny, "shadow-blocker-blocks-any"),
    (M::StaticCountSeesPhasedOut, "static-count-sees-phased-out"),
    (M::EffectReachesPhasedOut, "effect-reaches-phased-out"),
    (M::PhasedOutEffectsWait, "phased-out-effects-wait"),
    (M::AttachmentStaysIn, "attachments-stay-phased-in"),
    (M::IndirectIsDirect, "indirect-phases-in-alone"),
    (M::PhasedInUnattached, "phased-in-unattached"),
    (M::PhasingEmitsUnattach, "phasing-emits-unattach"),
    (M::PhasedOutStaysOnLeaving, "phased-out-stays-on-leaving"),
    (M::PhasedOutSetDoesNotWait, "phased-out-set-does-not-wait"),
    (M::PhasedOutSourceHasLeft, "phased-out-source-has-left"),
    (M::KickersOneOrTheOther, "kickers-one-or-the-other"),
    (M::MultikickerChargedOnce, "multikicker-charged-once"),
    (M::KickCountReadAsKicked, "kick-count-read-as-kicked"),
    (M::KickedWithAnyKick, "kicked-with-any-kick"),
    (M::SurchargeFree, "escalate-surcharge-free"),
    (M::ToxicIgnoresCombatFlag, "toxic-ignores-combat-flag"),
    (M::GrantedToxicReplacesTotal, "granted-toxic-replaces-total"),
    (M::AffinityCountsNothing, "affinity-counts-nothing"),
    (M::AffinityFirstOnly, "affinity-first-only"),
    (M::AffinitySubtypeCountsAll, "affinity-subtype-counts-all"),
    (M::ExaltedOnTwoAttackers, "exalted-on-two-attackers"),
    (M::AscendStaticAtNine, "ascend-at-nine"),
    (M::BlessingOneSeat, "blessing-one-holder"),
    (M::AscendAfterTriggers, "ascend-after-triggers"),
    (M::StoriedAtTwo, "storied-at-two"),
    (M::StoryCountsEachKind, "story-counts-each-kind"),
    (M::StoryReadAnySeat, "story-read-any-seat"),
    (M::StoryAfterTriggers, "story-after-triggers"),
    (
        M::DesignationGiverPassedOver,
        "designation-giver-passed-over",
    ),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::PhasedOutEffectsWait, &["702.26f"]),
    (M::AttachmentStaysIn, &["702.26g"]),
    (M::IndirectIsDirect, &["702.26h"]),
    (M::PhasedInUnattached, &["702.26i"]),
    (M::PhasingEmitsUnattach, &["702.26j"]),
    (M::PhasedOutStaysOnLeaving, &["702.26k"]),
    (M::SurchargeFree, &["702.120", "702.120a"]),
    (M::AffinityCountsNothing, &["702.41", "702.41a"]),
    (M::AffinityFirstOnly, &["702.41b"]),
    (M::AscendStaticAtNine, &["702.131b"]),
    (M::BlessingOneSeat, &["702.131c"]),
    (M::AscendAfterTriggers, &["702.131d"]),
    (M::StoriedAtTwo, &["702.195a"]),
    (M::StoryCountsEachKind, &["702.195a"]),
    (M::StoryReadAnySeat, &["702.195b"]),
    (M::StoryAfterTriggers, &["702.195c"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShadowBlockedByAny,
        &["702.28a"],
        &["shadow-twice-blocked-only-by-shadow"],
    ),
    (
        M::ShadowBlockerMayBlockAny,
        &["702.28b"],
        &["a-real-shadow-creature-cannot-block-a-creature-without-shadow"],
    ),
    (
        M::StaticCountSeesPhasedOut,
        &["702.26b"],
        &["a-static-applies-only-while-you-control-enough-artifacts"],
    ),
    (
        M::EffectReachesPhasedOut,
        &["702.26e"],
        &["a-resolving-effect-misses-a-phased-out-permanent"],
    ),
    (
        M::PhasedOutSetDoesNotWait,
        &["610.4a"],
        &["a-real-enchantment-phases-all-creatures-out-until-its-last-counter-is-gone"],
    ),
    (
        M::PhasedOutSourceHasLeft,
        &["702.26d"],
        &["a-real-artifact-that-is-phased-out-itself-has-not-left"],
    ),
    (
        M::PhasedOutSourceHasLeft,
        &["610.3"],
        &["a-real-exile-until-a-creature-leaves-happens-though-that-creature-is-phased-out"],
    ),
    (
        M::KickersOneOrTheOther,
        &["702.33b"],
        &["kicker-two-costs-and-or"],
    ),
    (
        M::MultikickerChargedOnce,
        &["702.33c"],
        &["multikicker-paid-three-times"],
    ),
    (
        M::KickCountReadAsKicked,
        &["702.33e"],
        &[
            "multikicker-paid-three-times",
            "a-real-multikicked-spell-has-one-more-target-than-its-kicks",
            "a-real-multikicked-damage-spell-hits-players-and-a-creature",
        ],
    ),
    (
        M::KickedWithAnyKick,
        &["702.33f", "603.4"],
        &["kicked-with-the-second-kicker-only-reads-the-second"],
    ),
    (
        M::ToxicIgnoresCombatFlag,
        &["702.164", "702.164c", "120.3g"],
        &["toxic-gives-no-poison-with-noncombat-damage"],
    ),
    (
        M::GrantedToxicReplacesTotal,
        &["702.164b"],
        &["toxic-instances-add-printed-and-granted"],
    ),
    (
        M::AffinitySubtypeCountsAll,
        &["702.41a"],
        &["affinity-for-a-land-type"],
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
        M::ExaltedOnTwoAttackers,
        &["702.83"],
        &["a-real-exalted-creature-is-silent-when-two-creatures-attack"],
    ),
    (
        M::DesignationGiverPassedOver,
        &["702.131b"],
        &["an-ascend-permanent-gives-the-blessing-at-ten-permanents"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShadowBlockedByAny, "gx-core::control::combat"),
    (M::ShadowBlockerMayBlockAny, "gx-core::control::combat"),
    (M::StaticCountSeesPhasedOut, "gx-view::chars::scope::count"),
    (M::EffectReachesPhasedOut, "gx-core::exec::each"),
    (M::PhasedOutEffectsWait, "gx-core::control::step"),
    (M::AttachmentStaysIn, "gx-core::exec::status"),
    (M::AttachmentStaysIn, "gx-core::control::phasing"),
    (M::IndirectIsDirect, "gx-core::control::phasing"),
    (M::PhasedInUnattached, "gx-core::control::phasing"),
    (M::PhasingEmitsUnattach, "gx-core::exec::status"),
    (M::PhasedOutStaysOnLeaving, "gx-core::control::leave"),
    (M::PhasedOutSetDoesNotWait, "gx-core::control::phasing"),
    (M::PhasedOutSourceHasLeft, "gx-core::exec::query"),
    (M::KickersOneOrTheOther, "gx-core::control::cast"),
    (M::MultikickerChargedOnce, "gx-core::control::cast"),
    (M::KickCountReadAsKicked, "gx-core::exec::each"),
    (M::KickedWithAnyKick, "gx-core::trigger::cond"),
    (M::SurchargeFree, "gx-core::control::cast"),
    (M::ToxicIgnoresCombatFlag, "gx-core::act"),
    (M::GrantedToxicReplacesTotal, "gx-core::trigger"),
    (M::AffinityCountsNothing, "gx-core::control::cast"),
    (M::AffinityFirstOnly, "gx-core::control::cast"),
    (M::AffinitySubtypeCountsAll, "gx-core::control::cast"),
    (M::ExaltedOnTwoAttackers, "gx-core::control::combat"),
    (M::AscendStaticAtNine, "gx-core::control::ascend"),
    (M::BlessingOneSeat, "gx-core::control::ascend"),
    (M::BlessingOneSeat, "gx-core::exec::status"),
    (M::AscendAfterTriggers, "gx-core::control::ascend"),
    (M::StoriedAtTwo, "gx-core::control::ascend"),
    (M::StoryCountsEachKind, "gx-core::control::ascend"),
    (M::StoryReadAnySeat, "gx-view::ce::cond"),
    (M::StoryAfterTriggers, "gx-core::control::ascend"),
    (M::DesignationGiverPassedOver, "gx-core::control::ascend"),
];
