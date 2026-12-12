// group: PayByDoing + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::pay_by_doing`: the wrong lowerings of
//! "you may [do something]; if you do, ..." where the thing done is an action
//! (CR 608.2c, 608.2d): a wrong branch in `gx-front` behind `toggle::on`.

group! {
    PayByDoing;
    /// The action is forced: no yes or no is asked and the draw always happens
    /// (wrong, CR 608.2d).
    PayByDoingNotAsked,
    /// The step after the action sits outside the choice, so a no still does
    /// it (wrong, CR 608.2c).
    PayByDoingRestUnconditional,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong lowerings: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PayByDoingNotAsked,
        &["118.12"],
        &[
            "a-real-may-draw-then-discard-declined-does-nothing",
            "a-real-may-destroy-then-gain-life-declined-does-nothing",
        ],
    ),
    (
        M::PayByDoingRestUnconditional,
        &["118.12"],
        &[
            "a-real-may-draw-then-discard-declined-does-nothing",
            "a-real-may-destroy-then-gain-life-declined-does-nothing",
            "a-real-may-put-a-hand-card-on-the-bottom-declined-draws-nothing",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PayByDoingNotAsked, "gx-front::lower::lanes::pay_by_doing"),
    (M::PayByDoingRestUnconditional, "gx-front::lower::lanes::pay_by_doing"),
];

pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PayByDoingNotAsked => "pay-by-doing-not-asked",
        M::PayByDoingRestUnconditional => "pay-by-doing-rest-unconditional",
    }
}
