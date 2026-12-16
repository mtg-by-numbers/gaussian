// group: CrCompileCountersWhole + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_counters_whole`: the wrong
//! compiles of "double the counters of a kind on each of these" and "remove all
//! counters of a kind from each of these" (CR 701.10e, 122.1, 608.2f), each a
//! `toggle::on("name")` branch in `gx-compile::routine::counters_whole`
//! ([`toggle`] names it), turned on while the scenario's `oracle` card table is
//! built.

group! {
    CrCompileCountersWhole;
    /// A doubling takes every counter off and a removal doubles them
    /// (wrong, CR 701.10e, 122.1).
    CountersWholeFlips,
    /// The number is that of the +1/+1 counters, whatever kind is named (wrong, CR 122.1).
    CountersWholeCountsPlusOne,
    /// Doubling every kind adds one of each kind it holds, not as many again
    /// (wrong, CR 701.10e).
    EachKindAddsOne,
    /// "Remove all counters" doubles every kind instead (wrong, CR 122.1).
    RemoveEveryKindAdds,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountersWholeFlips,
        &["122.1a"],
        &[
            "doubling-counters-on-each-creature-you-control",
            "removing-all-counters-of-a-kind-from-all-permanents",
        ],
    ),
    (
        M::CountersWholeCountsPlusOne,
        &["122.1a"],
        &["removing-all-counters-of-a-kind-from-all-permanents"],
    ),
    (
        M::EachKindAddsOne,
        &["122.1a"],
        &[
            "doubling-each-kind-of-counter-on-a-target",
            "doubling-each-kind-on-two-targets-reads-each-number-first",
        ],
    ),
    (
        M::RemoveEveryKindAdds,
        &["122.1a", "122"],
        &[
            "removing-all-counters-takes-every-kind-off-the-target",
            "removing-all-counters-from-all-permanents-takes-every-kind",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountersWholeFlips, "gx-compile::routine::counters_whole"),
    (M::CountersWholeCountsPlusOne, "gx-compile::routine::counters_whole"),
    (M::EachKindAddsOne, "gx-compile::routine::counters_whole"),
    (M::RemoveEveryKindAdds, "gx-compile::routine::counters_whole"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CountersWholeFlips => "counters-whole-flips",
        M::CountersWholeCountsPlusOne => "counters-whole-counts-plus-one",
        M::EachKindAddsOne => "counters-each-kind-adds-one",
        M::RemoveEveryKindAdds => "counters-remove-every-kind-adds",
    }
}
