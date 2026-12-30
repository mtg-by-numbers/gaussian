// group: WhenYouDoAlong + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::when_you_do_along`: the wrong engines of a
//! reflexive trigger about the objects the instruction before it moved or made
//! (CR 603.12, 608.2c, 608.2h; docs/hld/16-scenarios.md).

group! {
    WhenYouDoAlong;
    /// Only the first of the objects goes along (CR 608.2c).
    WhenYouDoTakesOneAlong,
    /// None of them goes along, and there is a trigger all the same (CR 608.2c).
    WhenYouDoTakesNoneAlong,
    /// Nothing is known of an object of a waiting trigger that was cast since (CR 400.7, 608.2h).
    CastMemberUnknown,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::WhenYouDoTakesOneAlong, "reflexive-carries-one"),
    (M::WhenYouDoTakesNoneAlong, "reflexive-carries-none"),
    (M::CastMemberUnknown, "cast-member-unknown"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::WhenYouDoTakesOneAlong,
        &["603.3"],
        &[
            "a-real-when-you-do-attaches-one-of-the-equipment-the-look-put",
        ],
    ),
    (
        M::WhenYouDoTakesNoneAlong,
        &["603.3", "603.3d"],
        &[
            "a-real-when-you-do-attaches-one-of-the-equipment-the-look-put",
            "a-real-amassed-army-is-the-one-chosen-among-several",
            "a-real-when-you-do-deals-the-power-the-dead-army-last-had",
            "a-real-when-you-do-counts-the-types-of-the-card-just-exiled",
            "a-real-exiled-card-gives-its-mana-value-to-a-creature",
            "a-real-returned-creature-fights-the-target-of-its-when-you-do",
            "a-real-exiled-nonland-card-deals-its-mana-value",
            "a-real-exiled-creature-card-gives-its-toughness-in-counters",
            "a-real-creature-with-its-new-role-fights-the-target-of-its-when-you-do",
            "a-real-axe-just-made-is-attached-and-its-attacker-strikes-twice",
            "a-real-inkling-just-made-takes-an-equipment-from-the-graveyard",
            "a-real-permanent-whose-mana-value-is-paid-in-energy-is-destroyed",
        ],
    ),
    (
        M::CastMemberUnknown,
        &["603.3d"],
        &["a-real-exiled-card-cast-in-response-still-gives-its-mana-value"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::WhenYouDoTakesOneAlong, "gx-core::exec::step::delay"),
    (M::WhenYouDoTakesNoneAlong, "gx-core::exec::step::delay"),
    (M::CastMemberUnknown, "gx-core::act::lki::group"),
];
