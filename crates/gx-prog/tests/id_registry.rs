//! The hand-numbered id spaces of `gx-prog` each list their ids in an `ALL`, and
//! nothing numbers two things alike: the turn-tally ids, the condition kinds,
//! the filter atom kinds and `needs` bits, and `enter::counted`. A new
//! `pub const` of a space must take its line in the space's `ALL`, with an
//! unused number.

gx_alloc::install!();

use gx_prog::enter::counted;
use gx_prog::filter::{atom, needs};
use gx_prog::spell::{cond, tally};

/// The `pub const NAME: <ty>` lines of `src` at `indent`, minus the names in `skip`.
fn consts(src: &str, indent: &str, ty: &str, skip: &[&str]) -> Vec<String> {
    let head = format!("{indent}pub const ");
    let mut out = Vec::new();
    for line in src.lines() {
        if let Some(rest) = line.strip_prefix(&head) {
            if rest.starts_with("fn ") {
                continue;
            }
            let (name, tail) = rest.split_once(':').unwrap();
            if tail.trim_start().starts_with(ty) && name != "ALL" && !skip.contains(&name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

fn check<T: Copy + Ord + std::fmt::Debug>(space: &str, all: &[(T, &str)], src: Vec<String>) {
    let mut ids: Vec<T> = all.iter().map(|&(id, _)| id).collect();
    ids.sort_unstable();
    for w in ids.windows(2) {
        assert_ne!(w[0], w[1], "{space}: two ids are {:?}", w[0]);
    }
    let mut names: Vec<&str> = all.iter().map(|&(_, n)| n).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), all.len(), "{space}: a name is listed twice");
    let mut want = src;
    want.sort_unstable();
    assert_eq!(
        names, want,
        "{space}: ALL and the module's constants differ"
    );
}

#[test]
fn tally_ids_are_unique_listed_and_below_the_watches() {
    let src = include_str!("../src/spell/tally.rs");
    let skip = [
        "WATCH_FROM",
        "MAX_WATCHES",
        "WATCH_LOCAL",
        "EVERY_SEAT",
        "ANY_OPPONENT",
    ];
    let skip = [&skip[..], &["YOUR_TURN", "ACT_HISTORY", "IDS"]].concat();
    // The words after the first module are bits that stand beside an id.
    let ids = src.split("\npub mod ").next().unwrap();
    let all: Vec<_> = tally::ALL.iter().map(|&(id, name, _)| (id, name)).collect();
    check("tally", &all, consts(ids, "", "u16", &skip));
    for (id, name) in all {
        assert!(
            id < tally::WATCH_FROM,
            "tally {name} ({id}) is not under WATCH_FROM"
        );
    }
}

#[test]
fn condition_kinds_are_unique_and_listed() {
    // `ONCE_TAKEN_N` is a count of abilities, no kind.
    let src = include_str!("../src/spell/cond.rs");
    check("cond", cond::ALL, consts(src, "", "u8", &["ONCE_TAKEN_N"]));
}

#[test]
fn atom_kinds_are_unique_and_listed() {
    let src = include_str!("../src/filter/atom.rs");
    let rows: Vec<(u8, &str)> = atom::ROWS.iter().map(|r| (r.kind, r.name)).collect();
    check("atom", &rows, consts(src, "", "u8", &["ANY_COUNTER"]));
    assert!(atom::ROWS.iter().all(|r| r.kind != 0), "kind 0 is no atom");
    for w in atom::ROWS.windows(2) {
        assert!(
            w[0].kind < w[1].kind,
            "atom::ROWS out of kind order: {} ({}) before {} ({})",
            w[0].name,
            w[0].kind,
            w[1].name,
            w[1].kind,
        );
    }
    for r in atom::ROWS {
        assert_eq!(atom::row(r.kind).name, r.name, "a row that is not found");
    }
}

#[test]
fn needs_bits_are_one_bit_each_and_listed() {
    let src = include_str!("../src/filter/needs.rs");
    check("needs", needs::ALL, consts(src, "", "u16", &[]));
    for &(bit, name) in needs::ALL {
        assert_eq!(bit.count_ones(), 1, "needs {name} is not one bit");
    }
}

#[test]
fn counted_kinds_are_unique_and_listed() {
    let src = include_str!("../src/enter.rs");
    let a = src.find("pub mod counted {").unwrap();
    let body = &src[a..a + src[a..].find("\n}\n").unwrap()];
    // `KIND` is the mask of the kind.
    check(
        "counted",
        counted::ALL,
        consts(body, "    ", "u8", &["KIND"]),
    );
}

#[test]
fn static_cond_codes_are_unique_and_in_gate() {
    let src = include_str!("../src/static_cond.rs");
    let names = consts(src, "", "u8", &["NOT", "DYNAMIC"]);
    let head = src.find("pub const fn gate(").unwrap();
    let gate_body = &src[head..];
    let mut vals = Vec::new();
    for name in &names {
        let pat = format!("pub const {name}: u8 = ");
        let start = src.find(&pat).unwrap() + pat.len();
        let end = src[start..].find(';').unwrap();
        let val: u8 = src[start..start + end].trim().parse().unwrap();
        vals.push((val, name.as_str()));
        assert_ne!(
            gx_prog::static_cond::gate(val).wake,
            gx_prog::static_cond::wake::OTHER,
            "static_cond::{name} ({val}) falls through to gate()'s default arm"
        );
        let in_arm = gate_body.lines().any(|l| {
            let lhs = l.split("=>").next().unwrap_or("");
            lhs.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|tok| tok == name)
        });
        assert!(in_arm, "static_cond::{name} has no arm in gate()");
    }
    vals.sort_unstable();
    for w in vals.windows(2) {
        assert_ne!(w[0].0, w[1].0, "duplicate static_cond code: {w:?}");
    }
}
