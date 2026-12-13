// group: CrCompileRedirect + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_redirect`: the wrong compile
//! of a static damage redirect (CR 614.9), a `toggle::on("name")` branch in
//! `gx-compile::replace` ([`toggle`] names it), turned on while the scenario's
//! `oracle` card table is built.

group! {
    CrCompileRedirect;
    /// "Damage that would be dealt to you is dealt to this permanent instead"
    /// loses its affected clause, so damage to every player goes to the
    /// permanent (wrong, CR 614.9).
    RedirectAffectsEveryRecipient,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RedirectAffectsEveryRecipient,
    &["614.9"],
    &["a-real-redirect-of-damage-to-you-to-this-creature-leaves-the-other-seats-alone"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::RedirectAffectsEveryRecipient, "gx-compile::replace")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RedirectAffectsEveryRecipient => "redirect-affects-every-recipient",
    }
}
