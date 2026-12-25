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
    let mut check = |m: Mutation, ids: &[&str]| {
        assert!(!ids.is_empty(), "{m}: a row names at least one CR id");
        let name = m.to_string();
        assert!(!name.contains('('), "{name}: a bare variant name");
        if let Some(old) = by_name.insert(name.clone(), m) {
            assert_eq!(old, m, "{name} names two mutants");
        }
        assert_eq!(Mutation::by_name(&name), Some(m), "{name} parses back");
        assert_eq!(format!("{m:?}"), name, "{name}: Debug prints the bare name");
    };
    for (m, ids) in Mutation::all() {
        check(m, ids);
    }
    for (m, ids, stems) in Mutation::scoped() {
        assert!(
            !stems.is_empty(),
            "{m}: a scoped row names at least one scenario"
        );
        check(m, ids);
    }
    assert_eq!(Mutation::by_name("None"), Some(Mutation::None));
    assert_eq!(Mutation::by_name("NoSuchMutant"), None);
}

/// `Mutation::all` and `Mutation::scoped` chain the groups: each group's rows
/// come as one block, and every row's mutant belongs to that group.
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

    let mut seen_scoped: Vec<&str> = Vec::new();
    for (m, _, _) in Mutation::scoped() {
        let f = m.group();
        assert_ne!(f, "none", "{m}: the real engine is no scoped row");
        if seen_scoped.last() != Some(&f) {
            assert!(
                !seen_scoped.contains(&f),
                "{f}'s scoped rows are split around {m}"
            );
            seen_scoped.push(f);
        }
    }
}

/// Every declared variant appears in `ALL` or `SCOPED`, never both, or is a template's own
/// wrong engine (`Spec::wrong`: one only a generated case kills, so no tracked scenario backs a
/// ledger row; `tests/template_own_kills.rs` proves the template kills it), and every `SCOPED`
/// variant is declared in its group's `VARIANTS`.
#[test]
fn every_declared_variant_has_an_all_row() {
    let all_rows: Vec<Mutation> = Mutation::all().map(|(m, _)| m).collect();
    let scoped_rows: Vec<Mutation> = Mutation::scoped().map(|(m, _, _)| m).collect();
    let declared: Vec<Mutation> = Mutation::variants().collect();
    let templated: Vec<Mutation> = gx_scenario::template::SPECS
        .iter()
        .flat_map(|s| s.wrong.iter().copied())
        .chain(gx_scenario::proof::PROOFS.iter().flat_map(|p| p.wrong.iter().copied()))
        .collect();
    for &m in &declared {
        assert!(
            all_rows.contains(&m) || scoped_rows.contains(&m) || templated.contains(&m),
            "{m} is declared but has neither an ALL nor a SCOPED row nor a template"
        );
    }
    for &m in &scoped_rows {
        assert!(
            declared.contains(&m),
            "{m} is in SCOPED but not declared in VARIANTS"
        );
        assert!(!all_rows.contains(&m), "{m} appears in both ALL and SCOPED");
    }
}

/// A registered group with no `ALL` or `SCOPED` row checks nothing.
#[test]
fn every_group_has_rows() {
    let names = Mutation::group_names();
    assert!(names.len() > 1, "more than one group");
    for g in names {
        if g.starts_with("cr2_")
            || g.starts_with("m1_")
            || g.starts_with("core_")
            || g.starts_with("m1p_")
            || g.starts_with("cr_compile")
        {
            // A wave-2 or M1 lane's stub group has no row until its lane
            // adds one (`cr2_groups_are_registered`, SEAM-M1).
            continue;
        }
        assert!(
            Mutation::all().any(|(m, _)| m.group() == *g)
                || Mutation::scoped().any(|(m, _, _)| m.group() == *g),
            "group {g} has no ALL or SCOPED row"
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
const LANES: [&str; 15] = [
    "game", "turns", "combat", "pwbattle", "status", "choose", "objects", "delayed", "layers",
    "costs", "queries", "tokens", "keywords", "layouts", "damage",
];

/// Every wave-2 lane has a mutant group (after the wave-1 ones) and a
/// card-table word group, in lane order. A lane fills its own groups, so
/// what they hold is not checked here.
#[test]
fn cr2_groups_are_registered() {
    let names = Mutation::group_names();
    for k in LANES {
        let g = format!("cr2_{k}");
        assert!(names.contains(&g.as_str()), "{g} is not a mutant group");
        let words = dsl::WORD_GROUPS.iter().find(|w| w.name == g);
        assert!(words.is_some(), "{g} is not a word group");
    }
    let first = names
        .iter()
        .position(|n| n.starts_with("cr2_"))
        .expect("a cr2 group");
    let cr2: Vec<&str> = names[first..]
        .iter()
        .copied()
        .take_while(|n| n.starts_with("cr2_"))
        .collect();
    assert_eq!(
        cr2,
        LANES
            .map(|k| format!("cr2_{k}"))
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
}
