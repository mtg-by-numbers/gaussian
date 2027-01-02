//! Relations over scenario text: move every seat round, or add one irrelevant card.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! A relation rewrites the text of a scenario that already passes; the verdict must not
//! change. Everything here works on text, token by token, so a comment, a quoted string
//! and a `@handle` are never touched.

use crate::dsl::{Arg, Expect, Scenario, Setup, Start, Step, TapeEntry, Verb, Zone};

/// A relation over a passing scenario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// Every seat `pK` becomes `p((K-1+by) mod seats + 1)`.
    Rotate(u8),
    /// One irrelevant card in the last seat's exile.
    Pad,
}

/// Why a scenario is not eligible for a relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// `start game`: the seating and the shuffles depend on seat order.
    StartGame,
    /// An action `choose <integer>`: the index means a position, not a seat.
    ChooseInteger,
    /// A `def` with effect code (a quoted string with `ctx.` or `RET`).
    DefEffectCode,
    /// A `def` that names a seat.
    DefSeatWord,
    /// `op REVEAL`: what a seat sees depends on the seat.
    OpReveal,
    /// `tape seating`.
    TapeSeating,
    /// `tape pick`: the value is a position in a list, and seats are listed by number.
    TapePick,
    /// `count SEAT exile`: the padded card is counted.
    CountExile,
    /// A `deck` fact: the padded card changes the deck.
    DeckFact,
    /// `choose yes` or `choose no` under `pad`: an optional cast reads the exile zone, and
    /// the padded card is in it.
    ChooseYesNo,
}

/// One token of a line: a byte span, and whether it is a quoted string.
struct Tok {
    from: usize,
    to: usize,
    quoted: bool,
}

/// The tokens of a line, as the scenario language reads them: words end at a blank,
/// a quote or a `#`; a string runs to its closing quote (`\"` and `\\` escape);
/// `#` outside a string ends the line.
fn toks(line: &str) -> Vec<Tok> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b'\r' => i += 1,
            b'#' => break,
            b'"' => {
                let from = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                out.push(Tok {
                    from,
                    to: i,
                    quoted: true,
                });
            }
            _ => {
                let from = i;
                while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\r' | b'"' | b'#') {
                    i += 1;
                }
                out.push(Tok {
                    from,
                    to: i,
                    quoted: false,
                });
            }
        }
    }
    out
}

/// The seat a word names, 1-based.
fn seat_word(w: &str) -> Option<u8> {
    let n: u8 = w.strip_prefix('p')?.parse().ok()?;
    (1..=8).contains(&n).then_some(n)
}

/// The value of a header line `KEYWORD VALUE`, when the first word is `kw`.
fn header_value<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let t = toks(line);
    let first = t.first()?;
    if first.quoted || &line[first.from..first.to] != kw {
        return None;
    }
    let v = t.get(1)?;
    Some(&line[v.from..v.to])
}

/// The seat count from the `seats N` line.
fn seat_count(text: &str) -> Option<u8> {
    text.split('\n')
        .take_while(|l| l.trim() != "[setup]")
        .find_map(|l| header_value(l, "seats"))
        .and_then(|v| v.parse().ok())
}

/// Appends `suffix` to the scenario name on its `scenario` line.
fn rename(line: &str, suffix: &str) -> Option<String> {
    header_value(line, "scenario")?;
    let t = toks(line);
    let end = t.get(1)?.to;
    Some(format!("{}{suffix}{}", &line[..end], &line[end..]))
}

/// `text` with every seat moved round by `by`: `pK` becomes `p((K-1+by) mod seats + 1)` in the
/// setup, the actions and the expectations. The header, comments, quoted strings and `@handles`
/// stay, and the scenario gets a new name.
pub fn rotate(text: &str, by: u8) -> String {
    let Some(seats) = seat_count(text) else {
        return text.to_string();
    };
    let by = by % seats.max(1);
    let mut body = false;
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        if !body {
            body = line.trim() == "[setup]";
            out.push(rename(line, &format!("-turned-{by}")).unwrap_or_else(|| line.to_string()));
            continue;
        }
        let mut s = String::with_capacity(line.len());
        let mut at = 0;
        for t in toks(line) {
            if t.quoted {
                continue;
            }
            let w = &line[t.from..t.to];
            if let Some(k) = seat_word(w).filter(|k| *k <= seats) {
                s.push_str(&line[at..t.from]);
                s.push_str(&format!("p{}", (k - 1 + by) % seats + 1));
                at = t.to;
            }
        }
        s.push_str(&line[at..]);
        out.push(s);
    }
    out.join("\n")
}

/// `text` with the line `card pN exile "Filler Card"` (N the last seat) directly after the
/// first `[setup]`, and a new scenario name.
pub fn pad(text: &str) -> String {
    let Some(seats) = seat_count(text) else {
        return text.to_string();
    };
    let mut done = false;
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        out.push(rename(line, "-padded").unwrap_or_else(|| line.to_string()));
        if !done && line.trim() == "[setup]" {
            done = true;
            out.push(format!("card p{seats} exile \"Filler Card\""));
        }
    }
    out.join("\n")
}

/// The refusals the text alone shows: effect code or a seat in a `def`, and `op REVEAL`.
fn text_refusal(text: &str) -> Option<Reason> {
    for l in text.split('\n') {
        let t = toks(l);
        let words: Vec<(&str, bool)> = t.iter().map(|k| (&l[k.from..k.to], k.quoted)).collect();
        if words.first() == Some(&("def", false)) {
            for (w, quoted) in &words {
                if *quoted && (w.contains("ctx.") || w.contains("RET")) {
                    return Some(Reason::DefEffectCode);
                }
                if !quoted && seat_word(w).is_some() {
                    return Some(Reason::DefSeatWord);
                }
            }
        }
        if words
            .windows(2)
            .any(|p| p == [("op", false), ("REVEAL", false)])
        {
            return Some(Reason::OpReveal);
        }
    }
    None
}

/// The refusal a `choose` action shows: an integer index, or under `pad` a yes or no.
fn choose_refusal(a: &crate::dsl::Action, rel: Relation) -> Option<Reason> {
    match a.args.first() {
        Some(x) if is_int(x) => Some(Reason::ChooseInteger),
        Some(Arg::Word(w)) if rel == Relation::Pad && (w == "yes" || w == "no") => {
            Some(Reason::ChooseYesNo)
        }
        _ => None,
    }
}

/// The refusals the parsed scenario shows: the seating tape, `choose` with an integer, and for
/// `pad` the facts the padded card changes.
fn parsed_refusal(sc: &Scenario, rel: Relation) -> Option<Reason> {
    let tape = |t: &TapeEntry| match t {
        TapeEntry::Seating(_) => Some(Reason::TapeSeating),
        TapeEntry::Pick { .. } => Some(Reason::TapePick),
        _ => None,
    };
    for s in &sc.setup {
        if let Setup::Tape(t) = &s.item
            && let Some(r) = tape(t)
        {
            return Some(r);
        }
    }
    for s in &sc.steps {
        match &s.item {
            Step::Tape(t) if tape(t).is_some() => return tape(t),
            Step::Act(a) if a.verb == Verb::Choose => {
                if let Some(r) = choose_refusal(a, rel) {
                    return Some(r);
                }
            }
            Step::Expect(Expect::Count(_, Zone::Exile, _)) if rel == Relation::Pad => {
                return Some(Reason::CountExile);
            }
            Step::Expect(Expect::Deck(..)) if rel == Relation::Pad => {
                return Some(Reason::DeckFact);
            }
            _ => {}
        }
    }
    None
}

/// Whether `rel` may be applied to the scenario `sc` read from `text`. Only a scenario that
/// passes unchanged is then compared.
pub fn eligible(sc: &Scenario, text: &str, rel: Relation) -> Result<(), Reason> {
    if sc.start == Start::Game {
        return Err(Reason::StartGame);
    }
    match text_refusal(text).or_else(|| parsed_refusal(sc, rel)) {
        Some(r) => Err(r),
        None => Ok(()),
    }
}

fn is_int(a: &crate::dsl::Arg) -> bool {
    matches!(a, crate::dsl::Arg::Int(_))
}
