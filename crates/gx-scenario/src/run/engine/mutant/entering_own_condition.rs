// group: EnteringOwnCondition + HOMES + SCOPED + POINTS
//! Engine point: an entering permanent's own conditional static is read as an
//! unconditional one (CR 614.12, 604.1).

group! {
    EnteringOwnCondition;
    /// The entering permanent's own static that holds only "as long as" a
    /// condition applies whatever the condition (wrong, CR 614.12, 604.1).
    EnteringOwnStaticConditionIgnored,
}

pub const POINTS: &[(M, &str)] = &[(
    M::EnteringOwnStaticConditionIgnored,
    "entering-own-static-condition-ignored",
)];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EnteringOwnStaticConditionIgnored,
    &["614.12"],
    &["a-conditional-every-creature-type-is-read-with-its-condition-as-it-enters"],
)];
pub const HOMES: &[(M, &str)] = &[(
    M::EnteringOwnStaticConditionIgnored,
    "gx-core::act::entering::remove_all",
)];
