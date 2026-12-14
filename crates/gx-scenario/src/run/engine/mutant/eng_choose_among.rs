// group: EngChooseAmong + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_choose_among`: engine points for a
//! choice among the cards an earlier instruction put into graveyards (CR
//! 608.2c, 608.2d, 400.3). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngChooseAmong;
    /// The choice offers only the chooser's own graveyard: the cards another
    /// player's graveyard received are not candidates (wrong, CR 608.2c).
    OwnGraveyardOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::OwnGraveyardOnly, "choose-among-own-graveyard")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OwnGraveyardOnly,
    &["701.8a"],
    &["a-real-sorcery-destroys-all-creatures-and-returns-one-as-a-black-zombie"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::OwnGraveyardOnly, "gx-core::control::choose")];
