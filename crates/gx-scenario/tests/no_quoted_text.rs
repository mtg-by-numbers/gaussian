//! No scenario comment quotes rule text or card text (docs/README.md rule 8: paraphrase). A
//! quoted run of more than eight words that has the form of an ability or a rule fails the
//! file. A comment that runs over several lines is joined before it is looked at, so a quote
//! may break across lines.
//!
//! What it cannot see: a quote with no double quotation marks (single or curly marks, a
//! block indented as a quotation), a quote of eight words or fewer, a sentence of rule text
//! written bare in the comment's own voice, and a quote whose first words are not one of the
//! openers below. It reads comment lines only (`#` first); a `def` line's text is the engine's
//! program, not prose. It is a net for the common case, not a proof; review still reads the
//! comments.
//!
//! The files that fail today are [`KNOWN`], a list that may only shrink: a listed file that
//! passes fails the test with "remove me", and a file not on the list that fails is a new
//! violation (fix the comment, never add to the list). A reworded file leaves the list in
//! the same pull request.

gx_alloc::install!();

#[path = "no_quoted_text/known.rs"]
mod known;

use gx_scenario::{ledger, run};
use std::collections::BTreeSet;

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
    "ability", "abilities", "spell", "player", "permanent", "object", "effect", "card",
    "source",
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
        if !cost.contains('.')
            && (cost.contains('{') || verbs.iter().any(|v| cost.starts_with(v)))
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

/// The long quoted runs of ability or rule form in a scenario's comment lines.
fn violations(text: &str) -> Vec<String> {
    let mut joined: Vec<String> = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let t = line.trim();
        if let Some(body) = t.strip_prefix('#') {
            let body = body.trim_start_matches('#').trim();
            match (open, joined.last_mut()) {
                (true, Some(last)) => {
                    last.push(' ');
                    last.push_str(body);
                }
                _ => joined.push(body.to_string()),
            }
            open = true;
        } else {
            open = false;
        }
    }
    let mut out = Vec::new();
    for c in &joined {
        let parts: Vec<&str> = c.split('"').collect();
        for (i, q) in parts.iter().enumerate() {
            let closed = i + 1 < parts.len();
            if i % 2 == 1 && closed && q.split_whitespace().count() > MAX_WORDS && reads_as_rule(q)
            {
                out.push(q.trim().to_string());
            }
        }
    }
    out
}

#[test]
fn the_detector_sees_an_ability_and_a_rule_and_spares_prose() {
    let ability = "# Oracle text \"Whenever you cast a spell, put a counter on this creature and draw.\"";
    assert_eq!(violations(ability).len(), 1);
    let cost = "# \"{1}, {T}, Sacrifice this token: Put a +1/+1 counter on target creature.\"";
    assert_eq!(violations(cost).len(), 1);
    let rule = "# says \"A spell's controller is, by default, the player who put it on the stack\".";
    assert_eq!(violations(rule).len(), 1);
    // A quote that runs over two comment lines is joined.
    let split = "# Oracle text \"Whenever you cast a spell, put a counter\n# on this creature and draw a card.\"";
    assert_eq!(violations(split).len(), 1);
    // Short, prose, and non-comment text are not flagged.
    assert!(violations("# \"Whenever you cast a spell\" fires once").is_empty());
    assert!(violations("# the player says \"I would like to pass priority with nothing here\"").is_empty());
    assert!(violations("def \"Whenever you cast a spell, put a counter on this creature and draw\" x").is_empty());
}

#[test]
fn the_known_list_is_sorted_and_has_no_repeat() {
    let names: Vec<&str> = known::KNOWN.split_whitespace().collect();
    for pair in names.windows(2) {
        assert!(pair[0] < pair[1], "known.rs: {} then {} (sorted, one line each)", pair[0], pair[1]);
    }
}

#[test]
fn no_scenario_comment_quotes_rule_or_card_text() {
    let root = ledger::root().expect("repo root");
    let listed: BTreeSet<&str> = known::KNOWN.split_whitespace().collect();
    let mut seen = BTreeSet::new();
    let mut fresh = Vec::new();
    let mut stale = Vec::new();
    for file in run::files(&root) {
        let rel = file.strip_prefix(root.join("scenarios")).unwrap_or(&file);
        let rel = rel.display().to_string();
        let text = std::fs::read_to_string(&file).expect("read scenario");
        let bad = violations(&text);
        seen.insert(rel.clone());
        match (bad.first(), listed.contains(rel.as_str())) {
            (Some(q), false) => fresh.push(format!("{rel}: {}", q.split_whitespace().take(8).collect::<Vec<_>>().join(" "))),
            (None, true) => stale.push(rel),
            _ => {}
        }
    }
    let gone: Vec<&str> = listed.iter().copied().filter(|f| !seen.contains(*f)).collect();
    assert!(
        fresh.is_empty(),
        "a scenario comment quotes rule or card text (docs/README.md rule 8: paraphrase; never add to known.rs):\n{}",
        fresh.join("\n")
    );
    assert!(stale.is_empty(), "no longer quotes text, remove me from tests/no_quoted_text/known.rs:\n{}", stale.join("\n"));
    assert!(gone.is_empty(), "no such scenario, remove me from tests/no_quoted_text/known.rs:\n{}", gone.join("\n"));
}
