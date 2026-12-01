//! `gx-scenario::run::engine::mutant::cr2_delayed`: the wrong engines of the
//! wave-2 `delayed` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

group! {
    Cr2Delayed;
    /// An effect that lasts until its controller's next turn, or while its
    /// source stays on the battlefield, never ends; one whose source is
    /// already gone is made (CR 611.2b).
    DurationsNeverEnd,
    /// A value in a continuous effect is not fixed as the effect is made: the
    /// effect adds the register numbers it should have read (CR 611.2d).
    XNotFixed,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DurationsNeverEnd, &["611.2b"]),
    (M::XNotFixed, &["611.2d"]),
];

impl super::hooks::Hooks for M {}
