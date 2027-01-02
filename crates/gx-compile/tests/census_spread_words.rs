//! The spread-word census (#4344; CR 601.2c, 115.1d). CR 601.2c sets no limit on a target
//! word's number, but a word spread over places has at most the places the other targets leave
//! of eight. A word whose number can pass eight ("X target", "up to X target", "any number of
//! target", "one or more target", "up to N target" with N read from the game or above eight) is
//! held to that cap unless it compiles to one place and a run word, whose picks fill the stack
//! object's targets run (up to 32 entries; past them a counted capacity stall, D6).
//!
//! Over every pool card of the pinned release that compiles, this counts such words in the card's
//! parsed target specs (the selected reading of each face, modes and granted abilities included)
//! and the compiled rows with a run word (spell, activated and triggered rows, one per distinct
//! routine). A card with more words than run words still spreads one: it is held to eight places.
//! `census_spread_words.ids` lists those cards by hand, as a union, one line each: the Oracle
//! id, the fewest places a spread word of the card is held to, and why it stays capped, naming
//! the issue that tracks it. A card the census finds that the list lacks fails, so a change that
//! compiles a new spread word fails its own pull request. Lower the word to a run word
//! (`gx-front::lower::xrun`), or add its line in a reviewed diff. A listed card that no longer
//! spreads (it moved to a run word, or stopped compiling) is printed as stale and passes; delete
//! its line in any pull request. Nothing here is a count the pins bot writes. Without the
//! release it skips.
//!
//! The places are measured, never taken on trust (#6639: two modal words were listed as spread
//! over eight places while their mode held them to four and five). For each listed card the
//! census reads the compiled rows' up-to masks: the optional words of every routine, less one
//! of N places for each "up to N target" word the card prints and less a run word's own place;
//! what is left is the card's spread words, and the shortest is its cap ([`spread_places`]). A
//! card held to fewer places than its line says fails, so no word is silently held lower than
//! the list states. One held to more prints `raise me` and passes.
//!
//! Modes are held too ([`every_compiled_modal_card_holds_its_printed_modes`]): a compiled card
//! whose rows hold fewer modes than its announced mode lists print fails, with no list of
//! exceptions. The other sizes a card's text can drive (abilities, statics, triggers, stated
//! targets, divided places) are refused by name past their cap, and a pick of objects that is
//! no target is sized by the board, which no card states.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::json::Value;
use gx_front::{lower, ogram};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// The listed cards whose variable target word is still spread (one Oracle id per line; `#`
/// starts a comment).
const LISTED: &str = include_str!("census_spread_words.ids");

/// The most places a word may take (`gx-compile::layout::MAX_TARGETS`).
const PLACES: i64 = 8;

/// A card the census must find on a run word: an "any number of target" spell (#6462), so a
/// census that stops seeing run words fails instead of listing every card.
const RUN_WORD_CARD: &str = "df032801-fccf-4bff-aa88-d01650b6c81e";

/// The lines of a list text, a line that starts with `#` and a blank one left out: the
/// Oracle id, the places its spread word is held to (0 when the field is no number) and why.
fn lines(text: &str) -> Vec<(&str, usize, &str)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut f = l.splitn(3, char::is_whitespace);
            let id = f.next().unwrap_or_default();
            let places = f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            (id, places, f.next().unwrap_or_default().trim())
        })
        .collect()
}

/// The listed cards of a list text and the places each is held to.
fn listed(text: &str) -> BTreeMap<&str, usize> {
    lines(text).into_iter().map(|(id, n, _)| (id, n)).collect()
}

/// The lengths of the optional words of a routine with `n` targets under up-to mask `up_to`
/// (bit `i`: target `i` may be left unchosen; bit `8 + i`: it continues the word of target
/// `i - 1`; `gx-compile::layout::upto`), less the word a run word's picks stand for: with
/// `run` (`run_word`, not 0) the word at the place its count mask `counts` marks, else the
/// routine's last place (`gx_core::control::cast::run`).
fn optional_words(n: usize, up_to: u16, (counts, run): (u16, u8)) -> Vec<usize> {
    let own = (run != 0).then(|| match counts & 0xff {
        0 => usize::from(run).saturating_sub(2),
        m => m.trailing_zeros() as usize,
    });
    let (mut out, mut i) = (Vec::new(), 0);
    while i < n.min(8) {
        let mut j = i + 1;
        while j < n.min(8) && up_to >> (8 + j) & 1 != 0 {
            j += 1;
        }
        if up_to >> i & 1 != 0 && !own.is_some_and(|p| (i..j).contains(&p)) {
            out.push(j - i);
        }
        i = j;
    }
    out
}

/// The places each spread word of a card is held to: the optional words of its distinct
/// routines ([`optional_words`]) less one of `n` places for each `n` of `printed`, the
/// "up to N target" words the card prints with N a number of at most eight.
fn spread_places(rows: &[Row], printed: &[usize]) -> Vec<usize> {
    let mut seen = BTreeSet::new();
    let mut words = Vec::new();
    let mut add = |key: String, n: usize, up_to: u16, run: (u16, u8)| {
        if seen.insert(key) {
            words.extend(optional_words(n, up_to, run));
        }
    };
    for r in rows {
        let key = format!("spell {:?} {:?}", r.ops, r.targets);
        add(key, r.targets.len(), r.up_to, (r.counts, r.run_word));
        for a in &r.abilities {
            let key = format!("ability {:?} {:?}", a.ops, a.targets);
            add(key, a.targets.len(), a.up_to, (a.counts, a.run_word));
        }
        for t in &r.triggers {
            let key = format!("trigger {:?} {:?}", t.ops, t.targets);
            add(key, t.targets.len(), t.up_to, (0, t.run_word));
        }
    }
    for n in printed {
        if let Some(at) = words.iter().position(|w| w == n) {
            words.swap_remove(at);
        }
    }
    words
}

/// The count `n` of each "up to N target" spec in `v`, N a number written on the card of at
/// most eight: a word the lowering spreads to exactly its `n` places.
fn printed_up_to(v: &Value, out: &mut Vec<usize>) {
    match v {
        Value::Obj(m) => {
            let n = member(v, "count")
                .filter(|_| is_spec(v))
                .and_then(|c| member(c, "UpTo"))
                .filter(|c| small_constant(c))
                .and_then(|c| member(c, "args")?.int());
            out.extend(n.and_then(|n| usize::try_from(n).ok()));
            m.iter().for_each(|(_, x)| printed_up_to(x, out));
        }
        Value::Arr(a) => a.iter().for_each(|x| printed_up_to(x, out)),
        _ => {}
    }
}

/// Member `k` of object `v`, read without the front's field tally.
fn member<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, x)| x),
        _ => None,
    }
}

/// Whether `v` is a number written on the card of at most eight.
fn small_constant(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("Constant")
        && member(v, "args")
            .and_then(Value::int)
            .is_some_and(|n| n <= PLACES)
}

/// Whether a number is at most the players of a game: a count of players (an eight-seat game).
fn players(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("CountPlayers")
}

/// Whether a target spec's count can pass eight (CR 601.2c, 115.1d). A per-player word is one
/// target for each opponent (CR 115.1c), so at most seven, and a count of players is at most the
/// eight seats.
fn can_pass_eight(c: &Value) -> bool {
    if c.str() == Some("AnyNumber") {
        return true;
    }
    if let Some(v) = member(c, "Exactly").or_else(|| member(c, "UpTo")) {
        return !small_constant(v) && !players(v);
    }
    if member(c, "AtLeast").is_some() {
        return true;
    }
    member(c, "Between")
        .is_some_and(|b| member(b, "maximum").is_none_or(|m| !small_constant(m)))
}

/// Whether `v` is a target spec of the parsed card.
fn is_spec(v: &Value) -> bool {
    ["count", "slot", "filter", "kind"]
        .iter()
        .all(|k| member(v, k).is_some())
}

/// Whether a target spec names players only: no more than the eight players of a game.
fn names_players(v: &Value) -> bool {
    member(v, "kind").and_then(Value::str) == Some("Player")
}

/// Whether a target spec takes its number from another spec's limit: "up to X creatures and/or
/// creature cards" is one word, printed as two specs (CR 115.1, 601.2c).
fn shares_a_limit(v: &Value) -> bool {
    matches!(member(v, "constraints"), Some(Value::Arr(a))
        if a.iter().any(|c| member(c, "SharesLimitWith").is_some()))
}

/// The target words in `v` whose number can pass eight.
fn words(v: &Value) -> usize {
    match v {
        Value::Obj(m) => {
            let own = usize::from(
                is_spec(v)
                    && !names_players(v)
                    && !shares_a_limit(v)
                    && member(v, "count").is_some_and(can_pass_eight),
            );
            own + m.iter().map(|(_, x)| words(x)).sum::<usize>()
        }
        Value::Arr(a) => a.iter().map(words).sum(),
        _ => 0,
    }
}

/// The distinct compiled routines of `rows` that read a run word.
fn run_words(rows: &[Row]) -> usize {
    let mut seen = BTreeSet::new();
    for r in rows {
        if r.run_word != 0 {
            seen.insert(format!("spell {:?} {:?}", r.ops, r.targets));
        }
        for a in r.abilities.iter().filter(|a| a.run_word != 0) {
            seen.insert(format!("ability {:?} {:?}", a.ops, a.targets));
        }
        for t in r.triggers.iter().filter(|t| t.run_word != 0) {
            seen.insert(format!("trigger {:?} {:?}", t.ops, t.targets));
        }
    }
    seen.len()
}

/// What the compiled rows of one card hold, for both censuses.
struct Held {
    /// The variable target words the card prints (0: none).
    words: usize,
    /// Its rows' run words.
    run: usize,
    /// The fewest places a spread word of it is held to (a card with one).
    places: usize,
    /// The modes its announced mode lists print (0: none).
    printed_modes: usize,
    /// The modes its rows choose among.
    modes: usize,
}

/// One read of the release and one compile of each card either census asks about.
struct Pass {
    /// The pool cards that print a variable target word, and those that print modes.
    with_words: usize,
    with_modes: usize,
    /// The compiled ones, by Oracle id.
    cards: BTreeMap<String, Held>,
}

/// The pass both censuses read, made once for the test binary: the faces are decoded and each
/// card is compiled one time (a second pass for the modes census cost this file's tests a
/// third more instructions). None without the release.
fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let dir = ogram::default_dir()?;
        let rel = ogram::Release::open(&dir).expect("the pinned release checks");
        // Per Oracle id: the words, the "up to N" numbers and the modes its pool faces print.
        let mut want = BTreeMap::<String, (usize, Vec<usize>, usize)>::new();
        rel.faces(|f, _| {
            if !f.pool {
                return;
            }
            let n = words(&f.card);
            let mut lists = BTreeMap::new();
            printed_modes(&f.card, &mut lists);
            let m: usize = lists.values().sum();
            if n == 0 && m == 0 {
                return;
            }
            let e = want.entry(f.oracle_id.clone()).or_default();
            e.0 += n;
            e.2 += m;
            if n > 0 {
                printed_up_to(&f.card, &mut e.1);
            }
        })
        .expect("the faces decode");
        let cards = lower::cached_shared(&rel).expect("the faces decode");
        let st = Subtypes::default();
        // CR 201.4: a name a granted ability names resolves against the program's cards, as in
        // the pipeline census, so the same cards compile.
        st.set_card_names(
            cards
                .iter()
                .enumerate()
                .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
        );
        let mut out = BTreeMap::new();
        for l in cards.iter() {
            st.next_judged();
            let Some((words, printed, printed_modes)) = want.get(&l.oracle_id) else {
                continue;
            };
            let faces: Vec<&gx_ir::card::Card> =
                std::iter::once(&l.card).chain(&l.faces).collect();
            let levels: Vec<gx_compile::class::ClassBar> = l
                .levels
                .iter()
                .map(|lv| gx_compile::class::ClassBar {
                    cost: lv.cost,
                    first: lv.first,
                })
                .collect();
            let case = l.case.map(|m| gx_compile::case::CaseBar {
                to_solve: m.to_solve,
                solved_first: m.solved_first,
            });
            let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else {
                continue;
            };
            let run = run_words(&rows);
            let places = if *words > run {
                spread_places(&rows, printed).into_iter().min().unwrap_or(0)
            } else {
                0
            };
            out.insert(
                l.oracle_id.clone(),
                Held {
                    words: *words,
                    run,
                    places,
                    printed_modes: *printed_modes,
                    modes: compiled_modes(&rows),
                },
            );
        }
        Some(Pass {
            with_words: want.values().filter(|w| w.0 > 0).count(),
            with_modes: want.values().filter(|w| w.2 > 0).count(),
            cards: out,
        })
    })
    .as_ref()
}

#[test]
fn every_compiled_word_spread_to_eight_places_is_listed() {
    let Some(pass) = pass() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let (mut compiled, mut on_run, mut beside) = (0, BTreeSet::new(), 0);
    let mut spread = BTreeSet::new();
    let mut held = BTreeMap::<&str, usize>::new();
    for (id, c) in pass.cards.iter().filter(|(_, c)| c.words > 0) {
        compiled += 1;
        if c.run > 0 {
            on_run.insert(id.as_str());
        }
        if c.words > c.run {
            spread.insert(id.as_str());
            beside += usize::from(c.run > 0);
            held.insert(id, c.places);
        }
    }
    let places = listed(LISTED);
    let list: BTreeSet<&str> = places.keys().copied().collect();
    println!(
        "census: spread-words cards-with-a-word {} compiled {compiled} on-a-run-word {} spread {} \
         (beside a run word {beside}) listed {}",
        pass.with_words,
        on_run.len(),
        spread.len(),
        list.len()
    );
    for id in list.difference(&spread) {
        println!("census: spread-words stale, remove me: {id}");
    }
    assert!(
        on_run.contains(RUN_WORD_CARD) && !spread.contains(RUN_WORD_CARD),
        "the census no longer sees {RUN_WORD_CARD}'s run word"
    );
    let new: Vec<String> = spread
        .difference(&list)
        .map(|id| format!("{id} (held to {} places)", held.get(id).copied().unwrap_or(0)))
        .collect();
    assert!(
        new.is_empty(),
        "compiled cards whose target word can pass eight but is spread over places (CR \
         601.2c): lower it to a run word (gx-front::lower::xrun), or list the id in \
         census_spread_words.ids with its places and why it stays capped: {new:?}"
    );
    let mut lower = Vec::new();
    for (id, &have) in &held {
        match places.get(id) {
            Some(&said) if have < said => lower.push(format!("{id} (listed {said}, held to {have})")),
            Some(&said) if have > said => {
                println!("census: spread-words raise me: {id} is held to {have} places, not {said}")
            }
            _ => {}
        }
    }
    assert!(
        lower.is_empty(),
        "compiled cards whose spread target word is held to fewer places than \
         census_spread_words.ids says (CR 601.2c): give the word its places back, or lower \
         the line's number in a reviewed diff that says why: {lower:?}"
    );
}

/// `v` as text without the number the data gives each instruction's result: a list of modes given
/// twice, for a player who names one and for chance, differs in nothing else.
fn as_printed(v: &Value) -> String {
    match v {
        Value::Obj(m) => {
            let kept = m.iter().filter(|(k, _)| &**k != "result");
            let kept: Vec<_> = kept.map(|(k, x)| format!("{k}:{}", as_printed(x))).collect();
            format!("{{{}}}", kept.join(","))
        }
        Value::Arr(a) => format!("[{}]", a.iter().map(as_printed).collect::<String>()),
        _ => format!("{v:?},"),
    }
}

/// The option lists of the modal announcements in `v` whose modes are announced (CR 700.2a,
/// 601.2b), each once: a cost branch prints one list in both of its arms. Modes the text only
/// implies ("target spell or permanent") lower to one body with no mode choice.
fn printed_modes(v: &Value, out: &mut BTreeMap<String, usize>) {
    match v {
        Value::Obj(m) => {
            let modes = member(v, "modes").filter(|x| {
                member(x, "mechanism").and_then(Value::str) != Some("Implied")
            });
            if let Some(o) = modes.and_then(|x| member(x, "options")).and_then(Value::arr) {
                out.insert(o.iter().map(as_printed).collect(), o.len());
            }
            m.iter().for_each(|(_, x)| printed_modes(x, out));
        }
        Value::Arr(a) => a.iter().for_each(|x| printed_modes(x, out)),
        _ => {}
    }
}

/// How many modes the distinct routines of `rows` choose among.
fn compiled_modes(rows: &[Row]) -> usize {
    let mut seen = BTreeMap::new();
    for r in rows {
        seen.insert(format!("spell {:?} {:?}", r.ops, r.targets), r.modes);
        for a in &r.abilities {
            seen.insert(format!("ability {:?} {:?}", a.ops, a.targets), a.modes);
        }
        for t in &r.triggers {
            seen.insert(format!("trigger {:?} {:?}", t.ops, t.targets), t.modes);
        }
    }
    seen.values().map(|&m| usize::from(m)).sum()
}

#[test]
fn every_compiled_modal_card_holds_its_printed_modes() {
    let Some(pass) = pass() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let (mut compiled, mut fewer, mut more) = (0, Vec::new(), 0);
    for (id, c) in pass.cards.iter().filter(|(_, c)| c.printed_modes > 0) {
        compiled += 1;
        more += usize::from(c.modes > c.printed_modes);
        if c.modes < c.printed_modes {
            fewer.push(format!("{id} (prints {}, holds {})", c.printed_modes, c.modes));
        }
    }
    println!(
        "census: modes cards-with-modes {} compiled {compiled} with-more-rows-than-printed {more} \
         with-fewer {}",
        pass.with_modes,
        fewer.len()
    );
    assert!(
        fewer.is_empty(),
        "compiled cards whose rows hold fewer modes than the card prints (CR 700.2a): a mode \
         was dropped or merged without a refusal: {fewer:?}"
    );
}

#[test]
fn the_optional_words_of_a_routine_leave_out_its_run_word() {
    // Places 0 to 3 are one "up to" word, place 4 a required target.
    assert_eq!(optional_words(5, 0x0e0f, (0, 0)), [4]);
    // Two words of four places each.
    assert_eq!(optional_words(8, 0xeeff, (0, 0)), [4, 4]);
    // A run word's own place is no spread word: by its count bit, or the last place.
    assert_eq!(optional_words(2, 0x0001, (0x0001, 3)), [0usize; 0]);
    assert_eq!(optional_words(2, 0x0003, (0, 3)), [1]);
    assert_eq!(optional_words(1, 0x0001, (0, 2)), [0usize; 0]);
    assert_eq!(optional_words(0, 0, (0, 0)), [0usize; 0]);
}

#[test]
fn the_list_holds_oracle_ids_once_each_in_order() {
    let rows = lines(LISTED);
    for (id, places, why) in &rows {
        // The places a word is held to, and the issue that tracks why: digits after a `#`.
        assert!(
            (1..=PLACES as usize).contains(places),
            "{id}: the second field is the places its word is held to, 1 to {PLACES}"
        );
        let issue = why.split('#').skip(1).any(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        assert!(issue, "{id}: the line says why it stays capped and names its issue (#N)");
    }
    let ids: Vec<&str> = rows.iter().map(|r| r.0).collect();
    for id in &ids {
        let ok = id.len() == 36
            && id.chars().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == '-'
                } else {
                    c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
                }
            });
        assert!(ok, "not an Oracle id: {id:?}");
    }
    assert!(
        ids.windows(2).all(|w| w[0] < w[1]),
        "census_spread_words.ids is sorted with no repeats"
    );
}

#[test]
fn a_word_can_pass_eight_by_its_count() {
    let p = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let k = |n: i64| format!(r#"{{"kind":"Constant","args":{n}}}"#);
    let x = r#"{"kind":"AnnouncedX","args":null}"#;
    assert!(can_pass_eight(&p(r#""AnyNumber""#)));
    assert!(can_pass_eight(&p(&format!(r#"{{"Exactly":{x}}}"#))));
    assert!(can_pass_eight(&p(&format!(r#"{{"UpTo":{x}}}"#))));
    assert!(can_pass_eight(&p(&format!(r#"{{"UpTo":{}}}"#, k(9)))));
    assert!(can_pass_eight(&p(&format!(r#"{{"AtLeast":{}}}"#, k(1)))));
    assert!(!can_pass_eight(&p(&format!(r#"{{"UpTo":{}}}"#, k(8)))));
    assert!(!can_pass_eight(&p(&format!(r#"{{"Exactly":{}}}"#, k(3)))));
    assert!(!can_pass_eight(&p(&format!(
        r#"{{"Between":{{"minimum":{},"maximum":{}}}}}"#,
        k(1),
        k(3)
    ))));
    assert!(!can_pass_eight(&p(r#"{"PerPlayer":null}"#)));
    let players = r#"{"UpTo":{"kind":"CountPlayers","args":null}}"#;
    assert!(!can_pass_eight(&p(players)));
}

#[test]
fn two_specs_of_one_limit_are_one_word() {
    let spec = |constraints: &str| {
        format!(
            r#"{{"count":{{"UpTo":{{"kind":"AnnouncedX"}}}},"slot":0,"filter":null,"kind":null,"constraints":[{constraints}]}}"#
        )
    };
    let two = |second: &str| {
        let text = format!("[{},{}]", spec(""), spec(second));
        words(&gx_front::json::parse(text.as_bytes()).expect("json"))
    };
    assert_eq!(two(r#"{"SharesLimitWith":0}"#), 1);
    assert_eq!(two(""), 2);
}
