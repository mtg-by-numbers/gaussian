//! The per-group registration of mutants and card-table words (scen-split,
//! docs/hld/16-scenarios.md, "Word groups"): every mutant's
//! bare name is unique across groups and parses back to it, each group's
//! rows come as one block of its own variants, every card-table word name is
//! unique across groups and no card type's name, every declared variant has an
//! `ALL` row, every group has rows, and an unknown word's error still names
//! its line.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::run::engine::Mutation;
use std::collections::BTreeMap;

/// Each distinct mutant has a bare name no other mutant has, and the name
/// parses back to it.
#[test]
fn mutant_names_are_unique_across_groups() {
    let mut by_name: BTreeMap<String, Mutation> = BTreeMap::new();
    for (m, ids) in Mutation::all() {
        assert!(!ids.is_empty(), "{m}: a row names at least one CR id");
        let name = m.to_string();
        assert!(!name.contains('('), "{name}: a bare variant name");
        if let Some(old) = by_name.insert(name.clone(), m) {
            assert_eq!(old, m, "{name} names two mutants");
        }
        assert_eq!(Mutation::by_name(&name), Some(m), "{name} parses back");
        assert_eq!(format!("{m:?}"), name, "{name}: Debug prints the bare name");
    }
    assert_eq!(Mutation::by_name("None"), Some(Mutation::None));
    assert_eq!(Mutation::by_name("NoSuchMutant"), None);
}

/// `Mutation::all` chains the groups: each group's rows come as one
/// block, and every row's mutant belongs to that group.
#[test]
fn every_group_lists_only_its_own_variants() {
    let mut seen: Vec<&str> = Vec::new();
    for (m, _) in Mutation::all() {
        let f = m.group();
        assert_ne!(f, "none", "{m}: the real engine is no row");
        if seen.last() != Some(&f) {
            assert!(!seen.contains(&f), "{f}'s rows are split around {m}");
            seen.push(f);
        }
    }
    assert!(seen.len() > 1, "more than one group");
}

/// A mutant declared in a group's `group!` block and left out of its `ALL`
/// is never run by the corpus check, and `Mutation::by_name` cannot find it.
#[test]
fn every_declared_variant_has_an_all_row() {
    let rows: Vec<Mutation> = Mutation::all().map(|(m, _)| m).collect();
    let declared: Vec<Mutation> = Mutation::variants().collect();
    for m in declared {
        assert!(rows.contains(&m), "{m} is declared but has no ALL row");
    }
}

/// A registered group with an empty `ALL` checks nothing.
#[test]
fn every_group_has_rows() {
    let names = Mutation::group_names();
    assert!(names.len() > 1, "more than one group");
    for g in names {
        if g.starts_with("cr2_") {
            // A wave-2 lane's stub group has no row until its lane adds one
            // (`cr2_groups_are_registered_stubs`).
            continue;
        }
        assert!(
            Mutation::all().any(|(m, _)| m.group() == *g),
            "group {g} has no ALL row"
        );
    }
}

/// A word that spells a card type or a supertype is read as one first
/// (`dsl::def`), so a card-table word of that name could never be reached.
#[test]
fn no_word_shadows_a_type() {
    for f in dsl::WORD_GROUPS {
        for w in f.words {
            assert!(
                !dsl::TYPES.contains(&w.name) && !dsl::SUPERTYPES.contains(&w.name),
                "word {} in group {} is shadowed by a type",
                w.name,
                f.name
            );
        }
    }
}

/// No two groups, and no group twice, register the same word.
#[test]
fn word_names_are_unique_across_groups() {
    let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
    for f in dsl::WORD_GROUPS {
        assert!(
            f.name.starts_with("cr2_") || !f.words.is_empty(),
            "group {} has words",
            f.name
        );
        for w in f.words {
            assert!(!w.help.is_empty(), "{} has a help line", w.name);
            if let Some(o) = owner.insert(w.name, f.name) {
                panic!("word {} is in {o} and {}", w.name, f.name);
            }
        }
    }
}

/// An unknown card-table word is refused at its line, by name.
#[test]
fn an_unknown_word_names_its_line() {
    let text = "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n\
                def \"Wisp\" creature 1/1\ndef \"Moth\" creature 1/1 glimmers\n[setup]\n";
    let p = dsl::parse(text).expect_err("glimmers is no word");
    assert_eq!(p.line, 6, "{p:?}");
    assert!(p.msg.contains("unknown def word \"glimmers\""), "{p:?}");
}

/// The wave-2 lane keys (`CR-WAVE2.md`), in registration order.
const LANES: [&str; 14] = [
    "game", "turns", "combat", "pwbattle", "status", "choose", "objects", "delayed", "layers",
    "costs", "queries", "tokens", "keywords", "layouts",
];

/// Every wave-2 lane has a mutant group (after the wave-1 ones) and a
/// card-table word group, and while the lane is a stub both are empty:
/// zero variants, zero rows, no words.
#[test]
fn cr2_groups_are_registered_stubs() {
    let names = Mutation::group_names();
    for k in LANES {
        let g = format!("cr2_{k}");
        assert!(names.contains(&g.as_str()), "{g} is not a mutant group");
        assert!(
            Mutation::all().all(|(m, _)| m.group() != g),
            "{g} is a stub and has an ALL row"
        );
        assert!(
            Mutation::variants().all(|m| m.group() != g),
            "{g} is a stub and declares a variant"
        );
        let words = dsl::WORD_GROUPS.iter().find(|w| w.name == g);
        assert!(words.is_some(), "{g} is not a word group");
    }
    let first = names
        .iter()
        .position(|n| n.starts_with("cr2_"))
        .expect("a cr2 group");
    assert_eq!(
        &names[first..],
        LANES
            .map(|k| format!("cr2_{k}"))
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
}
