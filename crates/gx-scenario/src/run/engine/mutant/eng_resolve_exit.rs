// group: EngResolveExit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_resolve_exit`: the engine point at
//! the one exit of a resolution (CR 608.2n, #6683): a wrong branch in
//! `gx-core::control::resolve::finish` behind `gx_state::mutant::on("name")`
//! that ends the resolution with the object left on the stack, so the next
//! round of passes resolves it again. Compiled in a debug build only.

group! {
    EngResolveExit;
    /// The resolution ends and its frame pops, but the object stays on the
    /// stack (wrong, CR 608.2n).
    ResolvedObjectStaysOnStack,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ResolvedObjectStaysOnStack, "resolved-object-stays-on-stack")];

/// No engine point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact. The claim is the rad ability's (CR 122.1i: it
/// resolves once); a 608.2n claim would put the scenario, which casts no
/// spell, under 608.2n's rule-wide `SpellExiled`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ResolvedObjectStaysOnStack,
    &["122.1i"],
    &["the-rad-ability-leaves-the-stack-once-it-resolves"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ResolvedObjectStaysOnStack, "gx-core::control::resolve")];
