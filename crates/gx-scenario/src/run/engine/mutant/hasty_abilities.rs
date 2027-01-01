// group: HastyAbilities + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::hasty_abilities`: the wrong engine of abilities that are activated as
//! though their creature had haste (CR 302.6, 609.4).

group! {
    HastyAbilities;
    /// A summoning-sick creature pays no `{T}` and no `{Q}`, whatever a permanent says.
    AsThoughHastyUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::AsThoughHastyUnread, "abilities-as-though-hasty-unread")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AsThoughHastyUnread,
    &["609.4"],
    &[
        "a-real-artifact-lets-new-creatures-tap-for-abilities-and-not-attack",
        "a-real-new-creature-adds-mana-and-untaps-for-a-cost-as-though-it-had-haste",
        "a-real-planeswalker-lets-new-creatures-tap-until-it-leaves",
        "a-real-new-mana-creature-pays-in-an-automatic-payment-as-though-it-had-haste",
        "a-real-new-creature-waits-once-the-permanent-that-let-it-tap-is-sacrificed-for-mana",
        "a-real-new-creature-taps-while-a-second-permanent-still-lets-it",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::AsThoughHastyUnread, "gx-core::control::player_rules")];
