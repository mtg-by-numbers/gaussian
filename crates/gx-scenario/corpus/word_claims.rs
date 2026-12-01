//! One file per registered word name: `claims/<kind>/<name>` holds the group
//! that owns the word (docs/hld/16-scenarios.md, "Word groups"). Two changes
//! that each add the same word in different groups both create the same
//! path with different content, so git reports a conflict before either is
//! tested together; two changes that add different words touch different
//! paths and never conflict. This test keeps the directory equal to the
//! tables: `expect` and `setup` are the scenario words (the base words and
//! every `EXT_GROUPS` row), `def` the card-table words (`WORD_GROUPS`).
//! Bazel declares the directory as data; Cargo finds it from
//! CARGO_MANIFEST_DIR.

gx_alloc::install!();

use gx_scenario::dsl;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// (kind, name) to the owning group.
type Claims = BTreeMap<(String, String), String>;

fn dir() -> PathBuf {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd.join("crates/gx-scenario/claims"));
    }
    if let Some(m) = option_env!("CARGO_MANIFEST_DIR") {
        cands.push(Path::new(m).join("claims"));
    }
    cands
        .into_iter()
        .find(|c| c.is_dir())
        .expect("crates/gx-scenario/claims")
}

fn claim(into: &mut Claims, kind: &str, name: &str, group: &str) {
    if let Some(old) = into.insert((kind.into(), name.into()), group.into()) {
        panic!("{kind} word {name} is in {old} and {group}");
    }
}

/// What the tables register.
fn registered() -> Claims {
    let mut out = Claims::new();
    for w in dsl::BASE_EXPECTS {
        claim(&mut out, "expect", w, "base");
    }
    for w in dsl::BASE_SETUPS {
        claim(&mut out, "setup", w, "base");
    }
    for g in dsl::EXT_GROUPS {
        for w in g.expects {
            claim(&mut out, "expect", w.name, g.name);
        }
        for w in g.setups {
            claim(&mut out, "setup", w.name, g.name);
        }
    }
    for g in dsl::WORD_GROUPS {
        for w in g.words {
            claim(&mut out, "def", w.name, g.name);
        }
    }
    out
}

/// What the directory holds.
fn on_disk(dir: &Path) -> Claims {
    let mut out = Claims::new();
    for kind in ["expect", "setup", "def"] {
        let entries = std::fs::read_dir(dir.join(kind)).unwrap_or_else(|e| panic!("{kind}: {e}"));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).expect("a name");
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            out.insert((kind.into(), name.into()), text.trim_end().into());
        }
    }
    out
}

/// Every claim file names its word's group, and no claim file is left without a
/// word. A word with no claim file yet is only listed: a hard failure there broke
/// every merge group whose base had gained a word since the PR was written
/// (12-01, twice), so it stays a warning until the open lanes have drained.
#[test]
fn every_word_has_one_claim_file() {
    let (want, have) = (registered(), on_disk(&dir()));
    let mut wrong: Vec<String> = Vec::new();
    for ((kind, name), group) in &want {
        let path = format!("crates/gx-scenario/claims/{kind}/{name}");
        match have.get(&(kind.clone(), name.clone())) {
            Some(g) if g == group => {}
            Some(g) => wrong.push(format!("{path} holds {g}, the word is in {group}")),
            None => eprintln!("claims: missing (warning): printf '{group}\\n' > {path}"),
        }
    }
    for (kind, name) in have.keys().filter(|k| !want.contains_key(*k)) {
        wrong.push(format!(
            "no such word: git rm crates/gx-scenario/claims/{kind}/{name}"
        ));
    }
    assert!(wrong.is_empty(), "claims:\n{}", wrong.join("\n"));
}
