// group: TokenSized + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::token_sized`: the wrong compile of "an X/X token, where X
//! is a count" (CR 111.3, 208.2, 608.2h), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    TokenSized;
    /// The number the token's size is set to is never read: every such token is a 1/1.
    SizedNumberLost,
    /// A size of two different numbers reads only the first: the toughness is
    /// the power too (CR 208.2, 608.2h).
    SizedToughnessIsPower,
    /// Several sized tokens make only one (CR 111.3, 608.2c).
    OnlyOneMade,
    /// A counted run of sized tokens makes one short (CR 111.3, 608.2c).
    OneTokenShort,
    /// An Equipment that makes a token goes to the instruction's own token when a
    /// replacement added another, and nobody is asked (CR 614.6, 608.2d).
    AttachIgnoresAdded,
    /// An Equipment that makes a token also lists the tokens that are no
    /// creature (CR 701.3a, 608.2d).
    AttachKeepsNoncreature,
    /// The controller of the ability picks the token, not the Equipment's
    /// controller (CR 301.5c).
    AttachAbilityControllerPicks,
    /// What a token's own ability makes is the first token of the program, not the one the
    /// ability defines (CR 111.3).
    NestedTokenIsTheFirstFace,
}

const STEM: &str = "a-real-wrath-then-token-sized-by-the-creatures-destroyed";
const PAIR: &str = "a-real-instant-makes-a-token-with-the-power-and-toughness-of-the-exiled-card";

const TWO: &str = "a-real-spell-sacrifices-x-lands-and-makes-two-tokens-of-that-size";
const SWARM: &str = "a-real-spell-makes-x-tokens-each-sized-x";
const ADDED: &str =
    "a-real-equipment-that-makes-a-token-attaches-to-the-one-of-two-its-controller-picks";
const DOUBLED: &str =
    "a-real-equipment-whose-token-is-doubled-attaches-to-the-one-its-controller-picks";

const ONE_FITS: &str =
    "a-real-equipment-that-makes-a-creature-and-a-noncreature-token-asks-nothing";
const TWO_FIT: &str = "a-real-equipment-lists-only-the-creature-tokens-it-made";
const STOLEN: &str = "a-real-equipment-that-changed-hands-asks-its-new-controller-which-token";
const LEFT: &str = "a-real-equipment-that-left-the-battlefield-asks-for-no-token";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SizedNumberLost, &["608.2h"], &[STEM, PAIR]),
    (M::SizedToughnessIsPower, &["608.2h"], &[PAIR]),
    (M::OnlyOneMade, &["608.2h"], &[TWO, SWARM]),
    (M::OneTokenShort, &["608.2h"], &[SWARM]),
    (M::AttachIgnoresAdded, &["614.1a"], &[ADDED, DOUBLED]),
    (
        M::AttachKeepsNoncreature,
        &["701.3", "614.1a"],
        &[ONE_FITS, TWO_FIT, LEFT],
    ),
    (M::AttachAbilityControllerPicks, &["614.1a"], &[STOLEN]),
    (
        M::NestedTokenIsTheFirstFace,
        &["111.3"],
        &["a-real-tokens-dying-ability-makes-another-kind-of-token"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SizedNumberLost, "gx-compile::routine::tokens"),
    (M::SizedToughnessIsPower, "gx-compile::routine::tokens"),
    (M::OnlyOneMade, "gx-compile::routine::tokens"),
    (M::OneTokenShort, "gx-compile::routine::tokens"),
    (M::AttachIgnoresAdded, "gx-compile::routine::tokens"),
    (M::AttachKeepsNoncreature, "gx-compile::routine::tokens"),
    (
        M::AttachAbilityControllerPicks,
        "gx-compile::routine::tokens",
    ),
    (M::NestedTokenIsTheFirstFace, "gx-bench::real::tokens"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SizedNumberLost => "token-sized-number-lost",
        M::SizedToughnessIsPower => "token-sized-toughness-is-power",
        M::OnlyOneMade => "token-sized-count-one",
        M::OneTokenShort => "token-sized-count-short",
        M::AttachIgnoresAdded => "token-attach-ignores-added",
        M::AttachKeepsNoncreature => "token-attach-keeps-noncreature",
        M::AttachAbilityControllerPicks => "token-attach-ability-controller-picks",
        M::NestedTokenIsTheFirstFace => "nested-token-is-the-first-face",
    }
}
