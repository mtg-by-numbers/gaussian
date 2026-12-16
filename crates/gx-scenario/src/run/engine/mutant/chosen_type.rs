// group: ChosenType + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::chosen_type`: wrong compiles of "becomes the creature type
//! of your choice" (CR 205.3m, 608.2d, 613.1d), a branch behind `toggle::on("name")` in
//! `gx-compile` ([`toggle`] names it).

group! {
    ChosenType;
    /// The part adds no type rather than setting the creature types (wrong, CR 205.3m, 613.1d).
    SetAdds,
    /// The chosen type is loaded where the part does not read it (wrong, CR 608.2d).
    RegisterSwapped,
    /// "Until end of turn" lasts with no end (wrong, CR 514.2, 611.2a).
    NeverEnds,
}

const REPLACES: &str = "a-real-becomes-the-creature-type-chosen-replaces-the-printed-types";
const CLEANUP: &str = "a-real-becomes-the-creature-type-chosen-ends-in-cleanup";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SetAdds, &["205.3m"], &[REPLACES]),
    (M::RegisterSwapped, &["205.3m"], &[REPLACES]),
    (M::NeverEnds, &["205.3m"], &[CLEANUP]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SetAdds, "gx-compile::effects"),
    (M::RegisterSwapped, "gx-compile::effects"),
    (M::NeverEnds, "gx-compile::effects"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SetAdds => "chosen-type-set-adds",
        M::RegisterSwapped => "chosen-type-register-swapped",
        M::NeverEnds => "chosen-type-indefinite",
    }
}
