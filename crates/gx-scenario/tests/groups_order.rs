//! The mutant group registry (`mutant.rs`'s `groups!`) is generated from the group files and
//! `mutant/ORDER` (tools/gen/mutant_groups.py): `Mutation`'s variant order, and so every
//! mutation ordinal, starts with `ORDER`, and a new group file must not move an old one.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;

const ORDER: &str = include_str!("../src/run/engine/mutant/ORDER");

fn frozen() -> Vec<&'static str> {
    ORDER
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.split("::").next().unwrap_or(l))
        .collect()
}

/// `group_names` is `ORDER`'s files in order, then the rest sorted by file name.
#[test]
fn groups_are_order_then_the_rest_by_name() {
    let names = Mutation::group_names();
    let frozen = frozen();
    assert_eq!(frozen.len(), 236, "ORDER is frozen at today's 236 groups");
    assert_eq!(&names[..frozen.len()], &frozen[..]);
    let rest = &names[frozen.len()..];
    assert!(
        rest.windows(2).all(|w| w[0] < w[1]),
        "unlisted groups by name: {rest:?}"
    );
}

/// Today's first and last groups stay where the hand-kept list had them.
#[test]
fn the_first_and_last_frozen_groups_hold_their_places() {
    let names = Mutation::group_names();
    assert_eq!(names[0], "eng_title_c");
    assert_eq!(names[235], "eng_resolving_targets");
}
