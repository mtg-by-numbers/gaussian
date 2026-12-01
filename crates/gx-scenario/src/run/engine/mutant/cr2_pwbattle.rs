//! `gx-scenario::run::engine::mutant::cr2_pwbattle`: the wrong engines of the
//! wave-2 `pwbattle` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

group! {
    Cr2Pwbattle;
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

impl super::hooks::Hooks for M {}
