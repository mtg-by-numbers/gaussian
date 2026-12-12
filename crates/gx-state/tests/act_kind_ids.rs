//! `EventKind::Act`'s `cause` ids (`event::emit::act_kind`) are each listed in
//! `ALL`, and no two share a number.

gx_alloc::install!();

use gx_state::event::emit::act_kind;

#[test]
fn act_kinds_are_unique_and_listed() {
    let src = include_str!("../src/event/emit/act_kind.rs");
    let mut listed: Vec<&str> = act_kind::ALL.iter().map(|&(_, n)| n).collect();
    listed.sort_unstable();
    let mut declared: Vec<&str> = src
        .lines()
        .filter_map(|l| l.strip_prefix("pub const "))
        .filter_map(|l| l.split_once(':'))
        .filter(|(n, t)| *n != "ALL" && t.trim_start().starts_with("u8"))
        .map(|(n, _)| n)
        .collect();
    declared.sort_unstable();
    assert_eq!(listed, declared, "ALL and the module's constants differ");
    let mut ids: Vec<u8> = act_kind::ALL.iter().map(|&(i, _)| i).collect();
    ids.sort_unstable();
    for w in ids.windows(2) {
        assert_ne!(w[0], w[1], "two act kinds are {}", w[0]);
    }
    assert!(!ids.contains(&0), "act kind 0 is no action");
}
