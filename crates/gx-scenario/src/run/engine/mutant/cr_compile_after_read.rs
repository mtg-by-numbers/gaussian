// group: CrCompileAfterRead + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_after_read`: the wrong
//! lowerings of a later instruction that reads the card an earlier one moved
//! (CR 608.2c), each a `toggle::on("name")` branch in
//! `gx-front::lower::lanes::m1_l19` ([`toggle`] names it), turned on while the
//! scenario's `oracle` card table is built.

group! {
    CrCompileAfterRead;
    /// "Return target card to your hand. If that card is ..." reads the
    /// source, not the card returned (wrong, CR 608.2c).
    HandReadUsesSource,
    /// "You may exile target card. If it is a creature card ..." leaves the
    /// `If` outside the optional body, so a declined body still reads the
    /// target (wrong, CR 608.2c).
    OptionalReadLeftOutside,
    /// A later read of the object a move made, in the branch of a gift, reads
    /// the source instead (wrong, CR 400.7, 608.2c).
    MoveReadUsesSource,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HandReadUsesSource,
        &["400.7j"],
        &[
            "a-card-returned-to-hand-that-is-not-a-goblin-gives-no-haste",
            "a-card-returned-to-hand-deals-damage-equal-to-its-mana-value",
        ],
    ),
    (
        M::OptionalReadLeftOutside,
        &["400.7j"],
        &["a-declined-exile-reads-no-card-for-the-if-that-follows"],
    ),
    (
        M::MoveReadUsesSource,
        &["400.7j"],
        &["a-promised-gift-copies-the-creature-the-spell-returned"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HandReadUsesSource, "gx-front::lower::lanes::m1_l19"),
    (M::OptionalReadLeftOutside, "gx-front::lower::lanes::m1_l19"),
    (M::MoveReadUsesSource, "gx-front::lower::lanes::m1_l19"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HandReadUsesSource => "hand-read-uses-source",
        M::OptionalReadLeftOutside => "optional-read-left-outside",
        M::MoveReadUsesSource => "move-read-uses-source",
    }
}
