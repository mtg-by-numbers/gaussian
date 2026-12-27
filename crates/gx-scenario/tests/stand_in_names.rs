//! No scenario names a real card: a `def "..."` name, or a name beside an Oracle id in a
//! comment, must be a stand-in, and a setup line may not place a real card's name without a
//! `def` (docs/hld/16-scenarios.md). Needs the pinned release
//! (`.cards/oracle-grammar`): without it the test prints why and passes. Failures print the
//! file and line only.

gx_alloc::install!();

use gx_front::ogram::{self, Release};
use gx_scenario::{ledger, run};
use std::collections::BTreeSet;

const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

fn real_names() -> Option<BTreeSet<String>> {
    let Some(dir) = ogram::default_dir() else {
        if ogram::required(std::env::var_os(ogram::REQUIRE_ENV).as_deref()) {
            panic!("stand_in_names: no card data and {} is set", ogram::REQUIRE_ENV);
        }
        eprintln!("stand_in_names: no .cards/oracle-grammar; skipped");
        return None;
    };
    let mut names: BTreeSet<String> = BASICS.iter().map(|b| b.to_lowercase()).collect();
    Release::open(&dir)
        .expect("open release")
        .faces(|f, _| {
            names.insert(f.name.to_lowercase());
        })
        .expect("read faces");
    names.remove("");
    Some(names)
}

/// Whether `s` holds an Oracle id (8-4-4-4-12 hex).
fn has_id(s: &str) -> bool {
    let b = s.as_bytes();
    let shape = [8usize, 4, 4, 4, 12];
    (0..b.len()).any(|i| {
        let mut at = i;
        for (k, n) in shape.iter().enumerate() {
            if k > 0 {
                if b.get(at) != Some(&b'-') {
                    return false;
                }
                at += 1;
            }
            if !(at..at + n).all(|j| b.get(j).is_some_and(u8::is_ascii_hexdigit)) {
                return false;
            }
            at += n;
        }
        true
    })
}

/// Candidate names on a line: `def "..."` and, in a comment holding an Oracle id, quoted
/// text and the capitalised words just before `(Oracle id`.
fn candidates(line: &str) -> Vec<String> {
    let t = line.trim_start();
    let mut out = Vec::new();
    let quoted = |s: &str, out: &mut Vec<String>| {
        let parts: Vec<&str> = s.split('"').collect();
        for (i, q) in parts.iter().enumerate() {
            if i % 2 == 1 && i + 1 < parts.len() {
                out.push(q.to_string());
            }
        }
    };
    if let Some(rest) = t.strip_prefix("def ") {
        // Only the card's own name: later quoted words are type names and the like.
        let end = rest.find('"').map_or(0, |i| rest[i + 1..].find('"').map_or(0, |j| i + j + 2));
        quoted(&rest[..end], &mut out);
    } else if t.starts_with('#') && has_id(t) {
        quoted(t, &mut out);
        let at = t.find("Oracle id").or_else(|| t.find('(').filter(|&i| has_id(&t[i..])));
        if let Some(before) = at.map(|i| &t[..i]) {
            let words: Vec<&str> = before.trim_end_matches(['(', ' ']).split(' ').collect();
            let mut run = Vec::new();
            for w in words.iter().rev() {
                if w.chars().next().is_some_and(char::is_uppercase) {
                    run.push(*w);
                    out.push(run.iter().rev().copied().collect::<Vec<_>>().join(" "));
                } else {
                    break;
                }
            }
        }
    }
    out
}

#[test]
fn no_scenario_uses_a_real_card_name() {
    let Some(names) = real_names() else { return };
    let root = ledger::root().expect("repo root");
    let mut bad = Vec::new();
    for file in run::files(&root) {
        let text = std::fs::read_to_string(&file).expect("read scenario");
        let rel = file.strip_prefix(&root).unwrap_or(&file).display().to_string();
        for (i, line) in text.lines().enumerate() {
            if candidates(line).iter().any(|c| names.contains(&c.trim().to_lowercase())) {
                bad.push(format!("{rel}:{}", i + 1));
            }
        }
    }
    assert!(bad.is_empty(), "real card names in scenarios (use stand-ins):\n{}", bad.join("\n"));
}

/// The name on a `card` or `commander` setup line.
fn placed(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if !(t.starts_with("card ") || t.starts_with("commander ")) {
        return None;
    }
    t.split('"').nth(1)
}

/// A name with no `def` is a blank card with no types, whatever card is printed with it.
#[test]
fn a_real_card_name_has_a_def() {
    let Some(names) = real_names() else { return };
    let root = ledger::root().expect("repo root");
    let mut bad = Vec::new();
    for file in run::files(&root) {
        let text = std::fs::read_to_string(&file).expect("read scenario");
        let rel = file.strip_prefix(&root).unwrap_or(&file).display().to_string();
        for (i, line) in text.lines().enumerate() {
            let Some(name) = placed(line) else { continue };
            let def = format!("def \"{name}\" ");
            if names.contains(&name.trim().to_lowercase())
                && !text.lines().any(|l| l.trim_start().starts_with(&def))
            {
                bad.push(format!("{rel}:{} {name}", i + 1));
            }
        }
    }
    assert!(bad.is_empty(), "a real card's name with no def is a blank card:\n{}", bad.join("\n"));
}
