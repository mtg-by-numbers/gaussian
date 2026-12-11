//! The subtype lists (`gx_prog::subtype_kinds`) are CR 205.3g to 205.3q:
//! the bits are the IR's, and the names equal the rules' (read from the
//! rules text when `GX_CR` names it or `.cr/` holds it; else that part is
//! skipped, and says so).

gx_alloc::install!();

use gx_compile::filter::type_bit;
use gx_ir::filter::CardType as T;
use gx_prog::subtype_kinds::{kind_of, names, ty};

fn bit(t: T) -> u16 {
    1 << type_bit(t)
}

#[test]
fn bits_are_the_ir_type_bits() {
    assert_eq!(ty::ARTIFACT, bit(T::Artifact));
    assert_eq!(ty::BATTLE, bit(T::Battle));
    assert_eq!(ty::CREATURE, bit(T::Creature));
    assert_eq!(ty::DUNGEON, bit(T::Dungeon));
    assert_eq!(ty::ENCHANTMENT, bit(T::Enchantment));
    assert_eq!(ty::INSTANT, bit(T::Instant));
    assert_eq!(ty::KINDRED, bit(T::Kindred));
    assert_eq!(ty::LAND, bit(T::Land));
    assert_eq!(ty::PLANE, bit(T::Plane));
    assert_eq!(ty::PLANESWALKER, bit(T::Planeswalker));
    assert_eq!(ty::SORCERY, bit(T::Sorcery));
}

#[test]
fn names_sit_on_their_lists() {
    assert_eq!(kind_of("Gideon"), ty::PLANESWALKER);
    assert_eq!(kind_of("Spacecraft"), ty::ARTIFACT | ty::PLANE);
    assert_eq!(kind_of("Forest"), ty::LAND);
    assert_eq!(kind_of("Time Lord"), ty::CREATURE | ty::KINDRED);
    assert_eq!(kind_of("Jem'Hadar"), ty::CREATURE | ty::KINDRED);
    assert_eq!(kind_of("Arcane"), ty::INSTANT | ty::SORCERY);
    assert_eq!(kind_of("Undercity"), ty::DUNGEON);
    assert_eq!(kind_of("Siege"), ty::BATTLE);
    assert_eq!(kind_of("Nonesuch"), 0);
}

#[test]
fn front_subtype_aliases_match_cr_lists() {
    use gx_front::lower::filter::{SUBTYPE_ALIASES, subtype};
    use std::collections::BTreeSet;

    let mut variants = BTreeSet::new();
    let mut displays = BTreeSet::new();
    for &(variant, display) in SUBTYPE_ALIASES {
        assert!(
            variants.insert(variant),
            "duplicate schema variant {variant}"
        );
        assert!(displays.insert(display), "duplicate display name {display}");
        assert!(
            variant.chars().all(|c| c.is_ascii_alphanumeric()),
            "schema variant {variant} must be PascalCase alphanumeric"
        );
        assert_eq!(subtype(variant), display);
        assert_eq!(subtype(display), display, "idempotent on {display}");
        assert_ne!(
            kind_of(display),
            0,
            "{display} must exist in gx_prog::subtype_kinds"
        );
        assert_eq!(
            kind_of(variant),
            0,
            "raw variant {variant} should not already be a CR display name"
        );
        let stripped: String = display
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        assert!(
            stripped.eq_ignore_ascii_case(variant),
            "{variant} does not match stripped {display}"
        );
    }

    for kind in [
        "artifact",
        "enchantment",
        "land",
        "planeswalker",
        "spell",
        "creature",
        "plane",
        "dungeon",
        "battle",
    ] {
        for name in names(kind) {
            if name.chars().all(|c| c.is_ascii_alphabetic()) {
                assert_eq!(subtype(name), name);
            } else {
                assert!(
                    displays.contains(name),
                    "CR {kind} subtype {name:?} missing from gx_front::lower::filter::SUBTYPE_ALIASES"
                );
            }
        }
    }
}

/// The names a rule lists, apostrophes straight.
fn listed(rule: &str) -> Vec<String> {
    let mut l = rule.replace('\u{2019}', "'");
    while let Some(a) = l.find(" (see ") {
        let b = l[a..].find(')').expect("a closing parenthesis");
        l.replace_range(a..a + b + 1, "");
    }
    let (extra, body) = match l.find("one word long: ") {
        Some(i) => (
            vec!["Time Lord".to_owned()],
            l[i + "one word long: ".len()..].to_owned(),
        ),
        None => {
            let i = [" types are ", " type is "]
                .iter()
                .filter_map(|k| l.find(k).map(|i| i + k.len()))
                .min()
                .expect("a list");
            (Vec::new(), l[i..].to_owned())
        }
    };
    let body = body.split(". ").next().unwrap_or("").trim_end_matches('.');
    let body = body.replace(", and ", ", ");
    let body = body.strip_prefix("and ").unwrap_or(&body).to_owned();
    let mut out: Vec<String> = extra;
    for n in body.split(", ") {
        out.push(n.trim().strip_prefix("and ").unwrap_or(n.trim()).to_owned());
    }
    out
}

fn rules() -> Option<String> {
    let dir = std::env::var("GX_CR")
        .ok()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cr"));
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    std::fs::read_to_string(
        files
            .into_iter()
            .rfind(|p| p.extension().is_some_and(|e| e == "txt"))?,
    )
    .ok()
}

#[test]
fn lists_equal_the_rules() {
    let Some(text) = rules() else {
        eprintln!("subtype lists: no rules text (set GX_CR); skipped");
        return;
    };
    let kinds = [
        ("g", "artifact"),
        ("h", "enchantment"),
        ("i", "land"),
        ("j", "planeswalker"),
        ("k", "spell"),
        ("m", "creature"),
        ("n", "plane"),
        ("p", "dungeon"),
        ("q", "battle"),
    ];
    for (letter, kind) in kinds {
        let id = format!("205.3{letter} ");
        let rule = text
            .lines()
            .find(|l| l.starts_with(&id))
            .expect("the rule is in the text");
        let mut want = listed(rule);
        let mut have: Vec<String> = names(kind).map(str::to_owned).collect();
        want.sort();
        have.sort();
        assert_eq!(have, want, "205.3{letter}");
    }
}
