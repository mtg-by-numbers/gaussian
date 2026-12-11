// group: ConvokePickList + HOMES + SCOPED + POINTS
//! Engine point: convoke/improvise poses one CHOOSE per object (CR 702.51a, 702.126a).

group! {
    ConvokePickList;
    /// Poses one `CHOOSE` per `(permanent, pip)` instead of one pick list.
    ConvokePerObject,
}

pub const POINTS: &[(M, &str)] = &[(M::ConvokePerObject, "convoke-per-object")];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ConvokePerObject,
    &["702.51a", "702.126a"],
    &["convoke-taps-creatures-to-pay", "improvise-taps-artifacts-for-generic"],
)];
pub const HOMES: &[(M, &str)] = &[(M::ConvokePerObject, "gx-core::control::cast::convoke")];
