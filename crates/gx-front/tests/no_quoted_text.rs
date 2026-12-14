//! No comment in the front's lowering quotes rule text or card text (docs/README.md rule 8:
//! paraphrase; name the CR id and the Oracle id). A quoted run of more than eight words that has
//! the form of an ability or a rule fails the file. A comment that runs over several lines is
//! joined before it is looked at, so a quote may break across lines. It reads the `//`, `///`
//! and `//!` comments of `src/lower.rs` and `src/lower/`. It is the twin of the scenario check
//! (`gx-scenario`'s `no_quoted_text`) and keeps its openers.
//!
//! What it cannot see: a quote with no double quotation marks (single or curly marks, backticks,
//! a block indented as a quotation), a quote of eight words or fewer, a sentence of rule text
//! written bare in the comment's own voice, a quote whose first words are not one of the
//! openers below, and a comment inside a string or a `#[doc = ...]`. It is a net for the common
//! case, not a proof; review still reads the comments.
//!
//! The files that fail today are [`KNOWN`], a list that may only shrink: a listed file that
//! passes fails the test with "remove me", and a file not on the list that fails is a new
//! violation (fix the comment, never add to the list). Part of #4537.

gx_alloc::install!();

use std::path::{Path, PathBuf};

/// Files (relative to `src/`) that still quote text; reword one and remove it here.
const KNOWN: &[&str] = &[
    "lower/enter.rs",
    "lower/lanes/m1p_dmgrepl.rs",
    "lower/lanes/m1p_history.rs",
    "lower/lanes/m1p_zonerepl.rs",
    "lower/mech.rs",
    "lower/replace.rs",
];

/// Longest quoted run, in words, that is allowed whatever its form.
const MAX_WORDS: usize = 8;

/// First words of a quote that read as an ability or a rule.
const OPENERS: &[&str] = &[
    "whenever ", "when ", "at the beginning", "at the end", "at end", "if ", "as long as ",
    "until end of turn", "unless ", "enchanted ", "equipped ", "creatures you control ",
    "creature you control ", "each ", "target ", "you may ", "as ",
];

/// Nouns that make an "A ..." or "The ..." sentence a rule.
const RULE_NOUNS: &[&str] = &[
    "ability", "abilities", "spell", "player", "permanent", "object", "effect", "card", "source",
];

/// Whether the quote, lower-cased, has the form of an ability or a rule.
fn reads_as_rule(q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if OPENERS.iter().any(|o| q.starts_with(o)) {
        return true;
    }
    // A cost, then a colon: `{T}: ...`, `Sacrifice this token: ...`.
    if let Some(i) = q.find(':') {
        let cost = &q[..i];
        let verbs = ["sacrifice", "discard", "exile", "tap", "pay", "remove"];
        if !cost.contains('.') && (cost.contains('{') || verbs.iter().any(|v| cost.starts_with(v)))
        {
            return true;
        }
    }
    // "A spell's controller is ...", "The source of an ability ...".
    let words: Vec<&str> = q.split(' ').collect();
    matches!(words[0], "a" | "an" | "the")
        && words.iter().take(6).skip(1).any(|w| {
            let w = w.trim_end_matches(|c: char| !c.is_alphabetic());
            let w = w.strip_suffix("'s").unwrap_or(w);
            RULE_NOUNS.contains(&w)
        })
}

/// The long quoted runs of ability or rule form in a source file's comments.
fn violations(text: &str) -> Vec<(usize, String)> {
    let mut joined: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if let Some(body) = t.strip_prefix("//") {
            let body = body.trim_start_matches(['/', '!']).trim();
            match (open, joined.last_mut()) {
                (true, Some((_, last))) => {
                    last.push(' ');
                    last.push_str(body);
                }
                _ => joined.push((n + 1, body.to_string())),
            }
            open = true;
        } else {
            open = false;
        }
    }
    let mut out = Vec::new();
    for (n, c) in &joined {
        let parts: Vec<&str> = c.split('"').collect();
        for (i, q) in parts.iter().enumerate() {
            let closed = i + 1 < parts.len();
            if i % 2 == 1 && closed && q.split_whitespace().count() > MAX_WORDS && reads_as_rule(q)
            {
                out.push((*n, q.trim().to_string()));
            }
        }
    }
    out
}

/// Every `.rs` file under `dir`.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_detector_sees_an_ability_and_a_rule_and_spares_prose() {
    let ability = "/// Oracle text \"Whenever you cast a spell, put a counter on this creature and draw.\"";
    assert_eq!(violations(ability).len(), 1);
    let cost = "//! \"{1}, {T}, Sacrifice this token: Put a +1/+1 counter on target creature.\"";
    assert_eq!(violations(cost).len(), 1);
    let rule = "// says \"A spell's controller is, by default, the player who put it on the stack\".";
    assert_eq!(violations(rule).len(), 1);
    // A quote that runs over two comment lines is joined.
    let split = "/// Oracle text \"Whenever you cast a spell, put a counter\n/// on this creature and draw a card.\"";
    assert_eq!(violations(split).len(), 1);
    // Short, prose, and non-comment text are not flagged.
    assert!(violations("/// \"Whenever you cast a spell\" fires once").is_empty());
    assert!(violations("// the player says \"I would like to pass priority with nothing here\"").is_empty());
    assert!(violations("let s = \"Whenever you cast a spell, put a counter on this creature and draw\";").is_empty());
}

#[test]
fn no_lowering_comment_quotes_rule_or_card_text() {
    let cargo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bazel_dir = Path::new("crates/gx-front/src");
    let src = if cargo_dir.join("lower").is_dir() {
        cargo_dir
    } else if bazel_dir.join("lower").is_dir() {
        bazel_dir.to_path_buf()
    } else {
        panic!("src/lower not found under {cargo_dir:?} or {bazel_dir:?}");
    };
    let mut files = vec![src.join("lower.rs")];
    collect(&src.join("lower"), &mut files);
    assert!(files.len() > 20, "expected the lowering sources under {src:?}");
    let mut fresh = Vec::new();
    let mut stale = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).expect("read source");
        let rel = file.strip_prefix(&src).unwrap_or(file).display().to_string();
        let bad = violations(&text);
        match (bad.first(), KNOWN.contains(&rel.as_str())) {
            (Some((n, q)), false) => fresh.push(format!(
                "{rel}:{n}: {}",
                q.split_whitespace().take(8).collect::<Vec<_>>().join(" ")
            )),
            (None, true) => stale.push(rel),
            _ => {}
        }
    }
    assert!(
        fresh.is_empty(),
        "a lowering comment quotes rule or card text (docs/README.md rule 8: paraphrase, cite the CR id; never add to KNOWN):\n{}",
        fresh.join("\n")
    );
    assert!(stale.is_empty(), "no longer quotes text, remove me from KNOWN:\n{}", stale.join("\n"));
}
