// group: OwnersControl + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::owners_control`: the wrong compile of
//! "each player gains control of all permanents they own" (CR 613.1b,
//! 108.3), a branch in `gx-compile` behind `toggle::on("name")` ([`toggle`]
//! names it).

group! {
    OwnersControl;
    /// The control effect is never made (wrong, CR 613.1b): nothing changes
    /// hands.
    OwnersControlNotMade,
    /// Every permanent goes to the seat that controls the ability's source
    /// (wrong, CR 613.1b, 108.3), not to its own owner.
    OwnersControlToController,
    /// A control effect that can end is never read (wrong, CR 613.1b,
    /// 611.2a): a permanent its owner holds only until end of turn is
    /// skipped, and goes back to the earlier holder.
    EndingControlUnread,
}

/// No mutation here is rule-wide: it applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnersControlNotMade,
        &["613.1b"],
        &["a-real-owners-regain-control-of-every-permanent-they-own"],
    ),
    (
        M::OwnersControlToController,
        &["613.1b"],
        &["a-real-owners-regain-control-of-every-permanent-they-own"],
    ),
    (
        M::EndingControlUnread,
        &["613.1b"],
        &[
            "a-real-owners-regain-what-entered-under-another-seat-and-an-ending-effect-took-back",
            "a-real-owners-regain-what-a-lasting-effect-gave-away-and-an-ending-one-took-back",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OwnersControlNotMade, "gx-compile::routine::seam"),
    (M::OwnersControlToController, "gx-compile::routine::seam"),
    (M::EndingControlUnread, "gx-compile::routine::seam"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::OwnersControlNotMade => "owners-control-not-made",
        M::OwnersControlToController => "owners-control-to-controller",
        M::EndingControlUnread => "owners-control-ends-unread",
    }
}
