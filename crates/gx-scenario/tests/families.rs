//! The per-family registration of mutants and card-table words (scen-split,
//! docs/hld/16-scenarios.md, "Adding a word or a mutant"): every mutant's
//! bare name is unique across families and parses back to it, each family's
//! rows come as one block of its own variants, every card-table word name is
//! unique across families, and an unknown word's error still names its line.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::run::engine::Mutation;
use std::collections::BTreeMap;

/// Each distinct mutant has a bare name no other mutant has, and the name
/// parses back to it.
#[test]
fn mutant_names_are_unique_across_families() {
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

/// `Mutation::all` chains the families: each family's rows come as one
/// block, and every row's mutant belongs to that family.
#[test]
fn every_family_lists_only_its_own_variants() {
    let mut seen: Vec<&str> = Vec::new();
    for (m, _) in Mutation::all() {
        let f = m.family();
        assert_ne!(f, "none", "{m}: the real engine is no row");
        if seen.last() != Some(&f) {
            assert!(!seen.contains(&f), "{f}'s rows are split around {m}");
            seen.push(f);
        }
    }
    assert!(seen.len() > 1, "more than one family");
}

/// No two families, and no family twice, register the same word.
#[test]
fn word_names_are_unique_across_families() {
    let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
    for f in dsl::FAMILIES {
        assert!(!f.words.is_empty(), "family {} has words", f.name);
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
