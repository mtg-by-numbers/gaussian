// group: Cipher + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cipher`: wrong engines of "cipher" (CR 702.99): wrong compiles
//! ([`toggle`]) and the engine point of the duration "while the card stays in exile" ([`POINTS`],
//! debug builds only).

group! {
    Cipher;
    /// A copy of the spell, which no card represents, asks for a creature too (wrong, CR 702.99a).
    CipherEncodesACopy,
    /// The encoded card itself is cast, not a copy of it (wrong, CR 702.99a).
    CipherCastsTheCard,
    /// The creature keeps the ability when the card has left exile (wrong, CR 702.99c).
    EncodedCardMayLeave,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[(M::EncodedCardMayLeave, "encoded-card-may-leave")];

pub const ALL: &[(M, &[&str])] = &[];

const EACH: &str = "a-real-cipher-card-is-encoded-on-a-creature-that-casts-copies-of-it";
const COPIED: &str = "a-real-copy-of-a-cipher-spell-is-not-encoded";
const CONTROL: &str = "a-real-creature-that-changes-control-keeps-its-cipher-card";
const GONE: &str = "a-real-cipher-card-gone-from-exile-is-encoded-no-more";
const PHASED: &str = "a-real-encoded-creature-that-phases-out-and-in-stays-encoded";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CipherEncodesACopy, &["702.99a"], &[COPIED]),
    (M::CipherCastsTheCard, &["702.99a", "702.99c"], &[EACH, PHASED]),
    (M::EncodedCardMayLeave, &["702.99c"], &[CONTROL, GONE]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CipherEncodesACopy, "gx-front::lower::keyword_act::cipher"),
    (M::CipherCastsTheCard, "gx-front::lower::keyword_act::cipher"),
    (M::EncodedCardMayLeave, "gx-view::ce::durations"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CipherEncodesACopy => Some("cipher-encodes-a-copy"),
        M::CipherCastsTheCard => Some("cipher-casts-the-card"),
        M::EncodedCardMayLeave => None,
    }
}
