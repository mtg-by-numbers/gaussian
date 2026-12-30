// group: NoteObjects + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::note_objects`: a wrong lowering of a noted
//! set that later instructions act on (CR 608.2c, 611.2c), a branch in `gx-front`
//! behind `toggle::on("name")` ([`toggle`] names it).

group! {
    NoteObjects;
    /// The last use of the noted set is lost: the counters are put and the keyword
    /// is never given (wrong, CR 608.2c).
    NotedSetSecondUseDropped,
    /// What a noted group gains until its controller's next turn ends with this turn (wrong, CR 611.2a).
    NotedGroupEndsWithTheTurn,
    /// The one card a reveal stopped at passes any test asked of it (wrong, CR 608.2c).
    FoundCardPassesAnyTest,
    /// A noted set whose permanents don't untap during a player's next untap step is kept live
    /// instead of a snapshot, so creatures that arrive later stay tapped too (wrong, CR 611.2c).
    NotedGroupUntapIsLive,
}

const NOTED_SET: &str =
    "a-noted-set-gets-its-counter-and-keyword-and-a-later-creature-gets-neither";

const COUNTED_SET: &str =
    "a-real-mount-gives-each-other-creature-a-counter-and-a-life-for-each";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::NotedSetSecondUseDropped, &["608", "611.2c"], &[NOTED_SET]),
    (M::NotedSetSecondUseDropped, &["702.171b"], &[COUNTED_SET]),
    (
        M::NotedGroupEndsWithTheTurn,
        &["611.2c"],
        &["a-real-walkers-creatures-keep-a-counter-and-fly-until-its-controllers-next-turn"],
    ),
    (
        M::FoundCardPassesAnyTest,
        &["608.2h"],
        &["a-real-found-creature-too-dear-for-the-lands-goes-to-hand"],
    ),
    (
        M::NotedGroupUntapIsLive,
        &["608.2h"],
        &["a-real-sorcery-taps-and-freezes-target-players-creatures"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::NotedSetSecondUseDropped, "gx-front::lower::lanes::note_objects"),
    (M::NotedGroupEndsWithTheTurn, "gx-front::lower::lanes::note_objects"),
    (M::FoundCardPassesAnyTest, "gx-front::lower::lanes::shown_set"),
    (M::NotedGroupUntapIsLive, "gx-front::lower::lanes::note_objects"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::NotedSetSecondUseDropped => "noted-set-second-use-dropped",
        M::NotedGroupEndsWithTheTurn => "noted-group-ends-with-the-turn",
        M::FoundCardPassesAnyTest => "found-card-passes-any-test",
        M::NotedGroupUntapIsLive => "noted-group-untap-is-live",
    }
}
