// group: Cr117PriorityPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_117_priority_points`: engine points
//! for the timing and priority rules of CR 117 that only a store-rewriting,
//! card-rewriting or verb-answering wrong engine used to prove (#6230). Each
//! variant turns on one `gx_state::mutant` point, a one-line wrong branch where
//! the rule is carried out in `gx-core`: the sorcery window of a cast and the
//! readiness of an activation (117.1a, 117.1b), the end of a mana ability
//! activated with priority (117.1d, 117.5), the trigger and state-check steps
//! before priority (117.2a, 117.2d), the draw step's draw (117.2c), the seat
//! a step, a cast, a resolution or a pass hands priority to (117.3), the round
//! of passes (117.4) and the object that resolves (117.7). Compiled in a debug
//! build only.

group! {
    Cr117PriorityPoints;
    /// A spell that is not an instant may be cast whenever its caster has
    /// priority: the sorcery window is always open (CR 117.1a, 301.1, 302.1,
    /// 303.1).
    NonInstantAnyTime,
    /// An activated ability that is not a mana ability is activated only at
    /// sorcery speed (CR 117.1b).
    ActivatedAsSorceryOnly,
    /// The mana a mana ability activated with priority adds leaves the pool at
    /// once, so a mana ability pays only inside a payment (CR 117.1d).
    ManaAbilityAtPriorityProducesNothing,
    /// A waiting triggered ability goes on the stack only once the priority
    /// holder has passed (CR 117.2a).
    TriggersWaitForAPass,
    /// The draw step's draw is made as the step ends, after its priority
    /// (CR 117.2c).
    DrawAfterPriority,
    /// The state checks before priority run only while the stack holds an
    /// object (CR 117.2d).
    SbaCheckNeedsStack,
    /// A step that gives priority gives it first to the seat after the
    /// active one (CR 117.3a, 117.3).
    StepPassesPriority,
    /// After a resolution priority goes to the seat after the active one
    /// (CR 117.3b).
    ResolvePassesPriority,
    /// After a cast or an activation priority goes to the seat after the one
    /// that acted (CR 117.3c).
    CastPassesPriority,
    /// A pass gives priority to the seat after the next: the next seat passes
    /// at once (CR 117.3d, 117.3).
    PassSkipsSeat,
    /// A round of passes needs one pass more than there are seats before the
    /// top object resolves or the step ends (CR 117.4).
    RoundNeedsAnExtraPass,
    /// After a mana ability activated with priority the state checks wait for
    /// the next pass (CR 117.5).
    ManaAbilityCheckDeferred,
    /// The stack resolves bottom first (CR 405.2, 405.5, 117.7).
    StackResolvesBottomFirst,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NonInstantAnyTime, "non-instant-any-time"),
    (M::ActivatedAsSorceryOnly, "activated-as-sorcery-only"),
    (
        M::ManaAbilityAtPriorityProducesNothing,
        "mana-ability-at-priority-produces-nothing",
    ),
    (M::TriggersWaitForAPass, "triggers-wait-for-a-pass"),
    (M::DrawAfterPriority, "draw-after-priority"),
    (M::SbaCheckNeedsStack, "sba-check-needs-stack"),
    (M::StepPassesPriority, "step-passes-priority"),
    (M::ResolvePassesPriority, "resolve-passes-priority"),
    (M::CastPassesPriority, "cast-passes-priority"),
    (M::PassSkipsSeat, "pass-skips-seat"),
    (M::RoundNeedsAnExtraPass, "round-needs-an-extra-pass"),
    (M::ManaAbilityCheckDeferred, "mana-ability-check-deferred"),
    (M::StackResolvesBottomFirst, "stack-resolves-bottom-first"),
];

/// Rule-wide rows. The ones of a fixture this group replaced keep that
/// fixture's ids.
pub const ALL: &[(M, &[&str])] = &[
    (M::NonInstantAnyTime, &["117.1a", "301.1", "302.1", "303.1"]),
    (M::ActivatedAsSorceryOnly, &["117.1b"]),
    (M::ManaAbilityAtPriorityProducesNothing, &["117.1d"]),
    (M::TriggersWaitForAPass, &["117.2a"]),
    (M::DrawAfterPriority, &["117.2c"]),
    (M::SbaCheckNeedsStack, &["117.2d"]),
    (M::StepPassesPriority, &["117.3a", "117.3"]),
    (M::ResolvePassesPriority, &["117.3b"]),
    (M::CastPassesPriority, &["117.3c"]),
    (M::PassSkipsSeat, &["117.3d", "117.3", "117.1"]),
    (M::RoundNeedsAnExtraPass, &["117.4"]),
    (M::StackResolvesBottomFirst, &["405.2", "405.5", "117.7"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact. The deferred check is met only after a mana
/// ability; the other 117.5 scenario takes no action but a pass.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ManaAbilityCheckDeferred,
    &["117.5"],
    &["a-mana-ability-is-followed-by-a-check"],
)];

/// The module each wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // The sorcery window of a cast is always open.
    (M::NonInstantAnyTime, "gx-core::control::cast"),
];
