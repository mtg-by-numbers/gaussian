// group: EngTemplates + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_templates`: engine points for the
//! borrowed-permanent sacrifice owner's graveyard rule (CR 701.21a) and for a
//! triggered ability's event-subject player seat (CR 603.2).

group! {
    EngTemplates;
    /// A sacrificed permanent goes to its controller's graveyard (wrong, CR 701.21a).
    SacrificeCostToController,
    /// A resolving trigger leaves its event-subject seat unset (wrong, CR 603.2).
    EventSubjectPlayerUnfilled,
}

pub const POINTS: &[(M, &str)] = &[
    (M::SacrificeCostToController, "sacrifice-cost-to-controller"),
    (M::EventSubjectPlayerUnfilled, "event-subject-player-unfilled"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SacrificeCostToController,
        &["701.21a"],
        &["a-borrowed-permanent-sacrificed-as-a-cost-goes-to-its-owners-graveyard"],
    ),
    (
        M::EventSubjectPlayerUnfilled,
        &["603.6c"],
        &["a-real-that-player-trigger-acts-on-the-triggering-seat"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SacrificeCostToController, "gx-core::control::activate::costs::moved"),
    (M::EventSubjectPlayerUnfilled, "gx-core::trigger::player"),
];
