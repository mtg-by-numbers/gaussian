//! The M1 and M1+ deck floors (roadmap F4) held per card, not per count.
//!
//! `m1/m1.floors` is a derived pin that only the pins workflow writes
//! (`tools/ci/m1_floors.py repin`, from `m1_progress`'s lines). It has three
//! kinds of line:
//!
//! - `<list> TAB <compiled> TAB <blocked>`: the counts at the last re-pin.
//!   They restate the id lines and are never compared.
//! - `compiled-id TAB <list> TAB <oracle id>`: a card of the list that compiled
//!   at a re-pin.
//! - `blocked-id TAB <list> TAB <oracle id>`: a card of the list that was
//!   blocked at a re-pin.
//!
//! Both id kinds are unions over re-pins, like the census's `census.ids`.
//!
//! A run fails when a `compiled-id` card stops compiling, or when a list's
//! blocked cards include one that the file lists for neither kind. A count
//! floor would leave room that two changes can spend together: change A lifts
//! a list from 99 to 100 and the bot re-pins 100; change B, checked on A's base
//! at 99, breaks another card and passes; main is then at 99 under 100. Per
//! card there is no room. B loses a card the file names and fails on its own
//! pull request, whatever A did.
//!
//! A list with floors that the test no longer measures fails only while its
//! deck file is still in the tree. A pull request that deletes the deck passes,
//! because it cannot edit the derived pin. One that stops measuring a deck it
//! keeps fails on its own check. A list whose ids the bot has not yet written
//! is report-only.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub(crate) const COMPILED_ID: &str = "compiled-id";
pub(crate) const BLOCKED_ID: &str = "blocked-id";

/// One list's pinned ids.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Pinned<'a> {
    pub(crate) compiled: BTreeSet<&'a str>,
    pub(crate) blocked: BTreeSet<&'a str>,
}

/// One list as this run measured it: the distinct ids that compiled and that are blocked.
#[derive(Default, Debug)]
pub(crate) struct Measured {
    pub(crate) compiled: BTreeSet<String>,
    pub(crate) blocked: BTreeSet<String>,
}

/// The floors file by list. A malformed line is an error that names it, never a zero.
pub(crate) fn parse(text: &str) -> Result<BTreeMap<&str, Pinned<'_>>, String> {
    let mut out: BTreeMap<&str, Pinned> = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("m1.floors:{}: malformed line", n + 1);
        let mut f = line.split('\t');
        let (Some(a), Some(b), Some(c), None) = (f.next(), f.next(), f.next(), f.next()) else {
            return Err(bad());
        };
        if a.is_empty() || b.is_empty() || c.is_empty() {
            return Err(bad());
        }
        match a {
            COMPILED_ID => out.entry(b).or_default().compiled.insert(c),
            BLOCKED_ID => out.entry(b).or_default().blocked.insert(c),
            _ => {
                b.parse::<u32>().map_err(|_| bad())?;
                c.parse::<u32>().map_err(|_| bad())?;
                out.entry(a).or_default();
                true
            }
        };
    }
    Ok(out)
}

/// What fails the floors (see the module doc). `compiles` answers for any Oracle id;
/// `in_tree` says whether a list's deck file is in the tree.
pub(crate) fn violations(
    floors: &BTreeMap<&str, Pinned>,
    now: &BTreeMap<String, Measured>,
    compiles: &dyn Fn(&str) -> bool,
    in_tree: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut bad = Vec::new();
    for (&stem, pinned) in floors {
        let Some(m) = now.get(stem) else {
            if in_tree(stem) {
                bad.push(format!(
                    "list {stem} has floors and its deck file is in the tree, but it was not measured"
                ));
            }
            continue;
        };
        let lost: Vec<&str> = pinned
            .compiled
            .iter()
            .filter(|id| !compiles(id))
            .copied()
            .collect();
        if !lost.is_empty() {
            bad.push(format!(
                "list {stem}: {} card(s) compiled at the last re-pin and no longer do: {}",
                lost.len(),
                first(&lost)
            ));
        }
        if pinned.compiled.is_empty() && pinned.blocked.is_empty() {
            continue; // no ids written yet: report-only
        }
        let new: Vec<&str> = m
            .blocked
            .iter()
            .map(String::as_str)
            .filter(|id| !pinned.blocked.contains(id) && !pinned.compiled.contains(id))
            .collect();
        if !new.is_empty() {
            bad.push(format!(
                "list {stem}: {} blocked card(s) the floors do not list: {}",
                new.len(),
                first(&new)
            ));
        }
    }
    bad
}

fn first(ids: &[&str]) -> String {
    let mut s = ids.iter().take(10).copied().collect::<Vec<_>>().join(" ");
    if ids.len() > 10 {
        s.push_str(" ...");
    }
    s
}

/// The deck file of a list stem (`001`, or `plus-093` for the M1+ list `093`).
fn deck_file(stem: &str) -> String {
    format!("{}.ids.tsv", stem.strip_prefix("plus-").unwrap_or(stem))
}

/// Whether a list's deck file is in the tree. The deck directory is read at run
/// time: the crate directory under Cargo, and under Bazel the test's runfiles
/// (`BUILD.bazel` gives `m1_precons` the deck files as data). `seen` is a stem whose
/// deck is embedded, so it is always there. Panics when neither place holds the
/// directory, so that it never passes blind.
pub(crate) fn deck_in_tree(stem: &str, seen: &str) -> bool {
    let dirs = [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m1"),
        PathBuf::from("crates/gx-bench/tests/m1"),
    ];
    let dir = dirs
        .iter()
        .find(|d| d.join(deck_file(seen)).is_file())
        .unwrap_or_else(|| panic!("m1 floors: no deck directory visible at run time"));
    dir.join(deck_file(stem)).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(rows: &[(&str, &[&str], &[&str])]) -> BTreeMap<String, Measured> {
        let set = |ids: &[&str]| ids.iter().map(|s| (*s).to_owned()).collect();
        rows.iter()
            .map(|(stem, c, b)| {
                let m = Measured {
                    compiled: set(c),
                    blocked: set(b),
                };
                ((*stem).to_owned(), m)
            })
            .collect()
    }

    fn check(file: &str, now: &BTreeMap<String, Measured>, tree: &[&str]) -> Vec<String> {
        let floors = parse(file).unwrap();
        let compiles = |id: &str| now.values().any(|m| m.compiled.contains(id));
        violations(&floors, now, &compiles, &|s| tree.contains(&s))
    }

    /// The pin at a base: list L has a, b and c compiled and x blocked.
    const BASE: &str = "L\t3\t1\ncompiled-id\tL\ta\ncompiled-id\tL\tb\ncompiled-id\tL\tc\nblocked-id\tL\tx\n";
    /// The bot's re-pin after change A made x compile (the id lines are unions).
    const AFTER_A: &str = "L\t4\t0\ncompiled-id\tL\ta\ncompiled-id\tL\tb\ncompiled-id\tL\tc\ncompiled-id\tL\tx\nblocked-id\tL\tx\n";

    /// 12-19, the census's crossed merges, here for the deck lists. With a count floor, B
    /// (branched before A, breaking c) passes at 3 under its base's floor 3 and leaves main at
    /// 3 under the re-pinned 4. Per card, B fails on its own base and A's re-pin changes nothing
    /// for it.
    #[test]
    fn crossed_changes_fail_on_their_own_base_not_on_main() {
        let a = measured(&[("L", &["a", "b", "c", "x"], &[])]);
        assert!(check(BASE, &a, &["L"]).is_empty(), "A fixes x");
        let b = measured(&[("L", &["a", "b"], &["c", "x"])]);
        assert_eq!(b["L"].compiled.len(), 2);
        let why = check(BASE, &b, &["L"]);
        assert_eq!(
            why,
            ["list L: 1 card(s) compiled at the last re-pin and no longer do: c"]
        );
        assert_eq!(check(AFTER_A, &b, &["L"]).len(), 1, "and after A's re-pin");
        // main with A merged reads clean against both pins
        assert!(check(BASE, &a, &["L"]).is_empty());
        assert!(check(AFTER_A, &a, &["L"]).is_empty());
        // a change that breaks x again after A's re-pin loses a named card
        assert_eq!(check(AFTER_A, &measured(&[("L", &["a", "b", "c"], &["x"])]), &["L"]).len(), 1);
    }

    #[test]
    fn a_blocked_card_the_floors_do_not_list_fails() {
        let now = measured(&[("L", &["a", "b", "c"], &["x", "y"])]);
        assert_eq!(
            check(BASE, &now, &["L"]),
            ["list L: 1 blocked card(s) the floors do not list: y"]
        );
        // a newly listed card that compiles is no problem
        let more = measured(&[("L", &["a", "b", "c", "d"], &["x"])]);
        assert!(check(BASE, &more, &["L"]).is_empty());
    }

    #[test]
    fn counts_alone_are_report_only() {
        let now = measured(&[("L", &["a"], &["y", "z"])]);
        assert!(check("L\t100\t0\n", &now, &["L"]).is_empty());
        assert!(check(BASE, &measured(&[("L", &["a", "b", "c"], &["x"]), ("M", &[], &["q"])]), &["L", "M"]).is_empty());
    }

    #[test]
    fn an_unmeasured_list_fails_only_while_its_deck_is_in_the_tree() {
        let none = measured(&[]);
        assert_eq!(
            check(BASE, &none, &["L"]),
            ["list L has floors and its deck file is in the tree, but it was not measured"]
        );
        assert!(check(BASE, &none, &[]).is_empty(), "a deleted deck passes");
    }

    #[test]
    fn a_malformed_line_is_an_error() {
        for text in [
            "001\t100\n",
            "001\t100\t0\t7\n",
            "001\tx\t0\n",
            "001 100 0\n",
            "compiled-id\t001\t\n",
        ] {
            assert!(parse(text).is_err(), "{text:?} parsed");
        }
        let p = parse("# note\n\n001\t5\t2\ncompiled-id\t001\ta\nblocked-id\tplus-093\tb\n").unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p["001"].compiled, ["a"].into());
        assert_eq!(p["plus-093"].blocked, ["b"].into());
    }

    #[test]
    fn a_plus_stem_names_its_deck_file() {
        assert_eq!(deck_file("plus-093"), "093.ids.tsv");
        assert_eq!(deck_file("001"), "001.ids.tsv");
    }
}
