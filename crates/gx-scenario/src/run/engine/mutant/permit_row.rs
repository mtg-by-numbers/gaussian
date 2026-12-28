// group: PermitRow + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::permit_row`: the wrong engines of a permission to play one
//! card that is a row of the program (CR 601.3, 611.2a). An engine point is a one-line wrong
//! branch in `gx-core::control::cast::origin::permit` behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    PermitRow;
    /// It never ends, and "during your next turn" is open before that turn (wrong, CR 611.2a).
    OutlivesItsTurn,
    /// "During your next turn" is over as that turn begins (wrong, CR 611.2a).
    EndsAsItsLastTurnBegins,
    /// Every player may play the card (wrong, CR 601.3).
    ForEverySeat,
    /// It covers spells its text leaves out (wrong, CR 601.3e).
    CoversAnySpell,
    /// A permission to cast lets a land be played (wrong, CR 305.1).
    CastOnlyPlaysLands,
    /// "Without paying its mana cost" is the card's own cost (wrong, CR 118.9).
    FreeCastPays,
    /// A modal two-faced card is a land by its main face alone (wrong, CR 712.12).
    BackLandNotOffered,
    /// Of two permissions the one that exiles the spell is the one used (wrong, CR 601.3).
    ExilingHidesTheOther,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OutlivesItsTurn, "permit-row-outlives-turn"),
    (M::EndsAsItsLastTurnBegins, "permit-row-ends-as-its-last-turn-begins"),
    (M::ForEverySeat, "permit-row-for-every-seat"),
    (M::CoversAnySpell, "permit-row-covers-any-spell"),
    (M::CastOnlyPlaysLands, "permit-row-cast-only-plays-lands"),
    (M::FreeCastPays, "permit-row-free-pays"),
    (M::BackLandNotOffered, "permitted-land-front-face-only"),
    (M::ExilingHidesTheOther, "exiling-permit-hides-the-other"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const FREE: &str = "a-real-attack-lets-only-the-noncreature-spells-exiled-be-cast-for-nothing";
const BETWEEN: &str = "a-real-permission-until-your-next-turn-covers-the-turns-between";
const NEXT: &str = "a-real-permission-for-your-next-turn-is-closed-before-and-after-it";
const THEFT: &str = "a-real-permission-lets-mana-of-any-type-pay-until-the-next-end-step";

const WINDOWS: &str = "exiled-cards-playable-until-a-window-ends";
const LAND_DROP: &str = "a-land-exiled-this-way-is-played-as-the-land-drop";
const JUNK: &str = "a-junk-token-exiles-the-top-card-to-play";
const COMBAT: &str = "a-real-combat-damage-exile-lets-its-controller-cast-but-not-play-lands";

const KEPT_FREE: &str = "a-real-free-cast-of-an-exiled-card-ends-with-the-turn";
const KEPT_OF_THEIRS: &str = "a-real-spell-of-an-opponents-library-is-cast-for-nothing-this-turn";

const KINDS: &str =
    "a-real-planeswalker-lets-cards-it-exiled-of-each-kind-be-played-this-turn";
const VEIL: &str = "a-real-permission-of-a-creature-that-died-lasts-to-the-end-of-the-next-turn";
const STORM: &str = "a-real-effect-of-two-permissions-gives-land-plays-and-free-casts";

const X_FREE: &str = "a-real-permission-to-play-for-nothing-makes-x-zero";

const BACK: &str = "a-real-card-exiled-to-be-played-is-played-as-the-land-its-back-is";
const BACK_GROUP: &str = "a-real-group-of-exiled-cards-gives-one-land-with-a-modal-cards-back";
const BACK_YARD: &str = "a-real-permission-to-play-lands-from-the-graveyard-plays-a-cards-back";
const BACK_TOP: &str = "a-real-permission-to-play-lands-from-the-library-plays-a-cards-back";
const BACK_CAST: &str = "a-real-permission-to-cast-does-not-play-the-land-on-a-cards-back";
const BACK_NEXT: &str = "a-real-permission-for-your-next-turn-plays-the-land-on-a-cards-back";

const TWO_SEATS: &str = "a-real-spell-lets-two-players-play-what-each-of-them-exiled";
const TWO: &str = "a-real-spell-with-two-permissions-is-exiled-only-by-the-one-that-says-so";
const TWO_HALF: &str = "a-real-half-with-two-permissions-is-exiled-only-by-the-one-that-says-so";
const RULE_HALF: &str =
    "a-real-half-cast-by-a-rule-of-the-turn-is-not-exiled-by-a-permission-beside-it";

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OutlivesItsTurn,
        &["609.4b", "611.1", "601.3", "513.1", "305.2", "111.10t"],
        &[BETWEEN, NEXT, THEFT, WINDOWS, LAND_DROP, JUNK, KEPT_FREE, KINDS, VEIL],
    ),
    (M::EndsAsItsLastTurnBegins, &["611.1"], &[NEXT, VEIL]),
    (M::ForEverySeat, &["609.4b", "611.1", "406.3"], &[THEFT, KEPT_FREE, TWO_SEATS, KINDS]),
    (M::CoversAnySpell, &["601.3"], &[FREE]),
    (M::CastOnlyPlaysLands, &["601.3", "611.1", "406.1"], &[FREE, BACK_CAST, COMBAT]),
    (M::FreeCastPays, &["601.2f", "601.3"], &[FREE, X_FREE, KEPT_OF_THEIRS, STORM]),
    (M::BackLandNotOffered, &["305.1"], &[BACK, BACK_NEXT, BACK_GROUP, BACK_YARD, BACK_TOP]),
    (M::ExilingHidesTheOther, &["614.1a"], &[TWO, TWO_HALF, RULE_HALF]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OutlivesItsTurn, "gx-core::control::cast::origin::permit"),
    (M::EndsAsItsLastTurnBegins, "gx-core::control::cast::origin::permit"),
    (M::ForEverySeat, "gx-core::control::cast::origin::permit"),
    (M::CoversAnySpell, "gx-core::control::cast::origin::permit"),
    (M::CastOnlyPlaysLands, "gx-core::control::cast::origin::permit"),
    (M::FreeCastPays, "gx-core::control::cast::origin::permit"),
    (M::BackLandNotOffered, "gx-core::control::land"),
    (M::ExilingHidesTheOther, "gx-core::control::cast::origin::permit"),
];
