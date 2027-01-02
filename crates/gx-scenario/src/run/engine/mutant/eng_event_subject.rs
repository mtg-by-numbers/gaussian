// group: EngEventSubject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_event_subject`: the wrong compile of
//! "that creature", the object a trigger's event is about (CR 603.2, 608.2h).
//! A variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    EngEventSubject;
    /// An effect that names the event's object reads the trigger's source in
    /// its place: the copy, the fight and the explore are of the source, not of
    /// the creature that entered (wrong, CR 603.2, 608.2h).
    EventSubjectReadsSource,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EventSubjectReadsSource,
    &["608.2h"],
    &[
        "two-creatures-entering-each-get-a-copy-of-their-own",
        "a-copy-of-a-creature-that-left-is-made-from-its-last-state",
        "that-creature-fights-nothing-after-it-left",
        "a-real-damage-trigger-copies-its-source-after-that-died",
        "a-real-creature-may-copy-the-creature-that-entered-until-end-of-turn",
        "a-real-creature-becomes-each-creature-that-enters-and-keeps-its-ability",
        "a-real-creature-becomes-the-creature-that-died-as-it-last-existed",
        "a-real-creature-may-copy-each-of-its-dragons-that-enters",
        "a-real-creature-damages-the-player-another-creature-attacks",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::EventSubjectReadsSource, "gx-compile::routine::evmember")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EventSubjectReadsSource => "event-subject-reads-source",
    }
}
