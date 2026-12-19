//! The pipeline census as floors: every tracked-format pool card of the
//! pinned release is lowered (`gx-front::lower`) and compiled
//! (`gx-compile::layout`); a card the front end refuses counts under its
//! missing kinds, one it lowers but the compiler or the engine cannot take
//! under the compile refusal (`engine:` or `compile:` kinds). Four floors hold:
//! `census.counts` has three (cards, lowered, compiled) and `census.ids` the
//! sorted Oracle ids of every card that compiles. A count may rise with no
//! edit to either file; a fall below a floor, a missing or malformed line, or
//! one listed id that stops compiling fails, so a change that loses cards
//! cannot hide behind one that gains as many. The top refusing kinds are
//! printed, never pinned, so two branches that each lower more cards never
//! edit the same number. Only the `pins` workflow (`tools/ci/pins.py`)
//! raises the floors, on main after merges, with `GX_CENSUS_PIN=1`: it
//! writes the larger of each floor and this run's count and the union of the
//! id sets, and refuses when any is below its floor.
//! A floor is lowered only by a hand edit in a reviewed diff. Skips, saying
//! so, when the release is absent.
//!
//! One ceiling holds beside the floors (#3536): the members present in a
//! compiled card's IR that its lowering neither read nor consumed with a
//! reason (`gx_front::fields::tallied`), pinned per card in `census.counts`
//! (`unread-card<TAB>oracle id<TAB>count`, one line per card that has any;
//! `unread<TAB>total` is their sum, for the pages). A card over its own line,
//! or a compiled card with no line that has any, fails, so a change that lets
//! a compiled card drop a field is red on its own pull request. Per card, not
//! one total: two changes that each passed under a total ceiling with room left
//! (the room the cards read since the last re-pin left) crossed it together
//! on main (12-19, three merges, 4846 over 4837); a per-card line has no room
//! another change can use up. The `pins` workflow writes each card's count
//! (never above its line: it refuses a rise). Before it first writes the card
//! lines the total `unread` line is the ceiling, as before.
//!
//! The `lowered` floor is held per card the same way: `lowered-id<TAB>oracle
//! id` lines name the cards that lowered without compiling at a re-pin (the
//! union over re-pins, like `census.ids`), and one that stops lowering fails.
//! With `census.ids` they hold every card the floors count, so the count
//! floors only restate them: a change that loses a card the last re-pin saw
//! fails on its own pull request, and no change can spend room another left.

gx_alloc::install!();

use gx_front::census::Census;
use gx_front::{lower, ogram};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Top refusing kinds printed.
const TOP: usize = 20;

/// The floor keys, in file order.
const KEYS: [&str; 3] = ["cards", "lowered", "compiled"];

/// The ceiling key, after the floors: members present and not read (#3536).
const UNREAD: &str = "unread";

/// The per-card ceiling key: `unread-card<TAB>oracle id<TAB>count`.
const UNREAD_CARD: &str = "unread-card";

/// The key of a card that lowered without compiling at a re-pin: `lowered-id<TAB>oracle id`.
const LOWERED_ID: &str = "lowered-id";

/// The `lowered-id` cards of a `census.counts` text.
fn lowered_ids(text: &str) -> BTreeSet<&str> {
    text.lines()
        .filter_map(|l| l.strip_prefix(LOWERED_ID)?.strip_prefix('\t'))
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect()
}

const PINNED: &str = include_str!("census.counts");
const PINNED_IDS: &str = include_str!("census.ids");

/// The three floors of a `census.counts` text; a missing or malformed line is an error naming
/// its key, never a zero.
fn floors(text: &str) -> Result<[usize; 3], String> {
    let mut out = [0; 3];
    for (slot, key) in out.iter_mut().zip(KEYS) {
        let line = text
            .lines()
            .find(|l| l.split('\t').next() == Some(key))
            .ok_or_else(|| format!("census.counts has no `{key}` line"))?;
        *slot = line
            .split('\t')
            .nth(1)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("census.counts: the `{key}` line is not `{key}<TAB>number`"))?;
    }
    Ok(out)
}

/// The `unread` ceiling of a `census.counts` text; `None` before the pins workflow first writes
/// it, and a malformed line is an error naming its key.
fn ceiling(text: &str) -> Result<Option<usize>, String> {
    let Some(line) = text.lines().find(|l| l.split('\t').next() == Some(UNREAD)) else {
        return Ok(None);
    };
    line.split('\t')
        .nth(1)
        .and_then(|v| v.parse().ok())
        .map(Some)
        .ok_or_else(|| format!("census.counts: the `{UNREAD}` line is not `{UNREAD}<TAB>number`"))
}

/// Unread counts by Oracle id.
type PerCard<'a> = std::collections::BTreeMap<&'a str, usize>;

/// The per-card unread lines of a `census.counts` text; `None` before the pins workflow first
/// writes them, and a malformed line is an error naming it.
fn card_ceilings(text: &str) -> Result<Option<PerCard<'_>>, String> {
    let mut out = PerCard::new();
    for line in text
        .lines()
        .filter(|l| l.split('\t').next() == Some(UNREAD_CARD))
    {
        let mut w = line.split('\t').skip(1);
        let (Some(id), Some(Ok(n)), None) = (w.next(), w.next().map(str::parse), w.next()) else {
            return Err(format!(
                "census.counts: `{line}` is not `{UNREAD_CARD}<TAB>oracle id<TAB>number`"
            ));
        };
        out.insert(id, n);
    }
    Ok((!out.is_empty()).then_some(out))
}

/// The cards over their pinned unread count (a card with no line has none), as
/// `id count (ceiling n)`; empty when none is.
fn over(pinned: &PerCard, now: &PerCard) -> Vec<String> {
    now.iter()
        .filter_map(|(id, n)| {
            let cap = pinned.get(id).copied().unwrap_or(0);
            (*n > cap).then(|| format!("{id} {n} (ceiling {cap})"))
        })
        .collect()
}

/// Why this run's unread members fail against a `census.counts` text, or `None`: the per-card
/// lines when there are any, else the total `unread` line (none yet: nothing to fail).
fn unread_problem(text: &str, unread: usize, now: &PerCard) -> Result<Option<String>, String> {
    if let Some(pinned) = card_ceilings(text)? {
        let bad = over(&pinned, now);
        return Ok((!bad.is_empty()).then(|| format!("{UNREAD_CARD} {}", bad.join(", "))));
    }
    Ok(ceiling(text)?
        .filter(|c| unread > *c)
        .map(|c| format!("{UNREAD} {unread} (ceiling {c})")))
}

/// The counts and the total unread, as the run prints them and the file starts.
fn render_counts(c: [usize; 3], unread: usize) -> String {
    format!(
        "cards\t{}\nlowered\t{}\ncompiled\t{}\n{UNREAD}\t{unread}\n",
        c[0], c[1], c[2]
    )
}

/// The floors file's text for these counts, these per-card unread counts and these cards that
/// lowered without compiling.
fn render(c: [usize; 3], cards: &PerCard, lowered: &BTreeSet<&str>) -> String {
    let mut out = render_counts(c, cards.values().sum());
    for (id, n) in cards.iter().filter(|(_, n)| **n > 0) {
        out.push_str(&format!("{UNREAD_CARD}\t{id}\t{n}\n"));
    }
    for id in lowered {
        out.push_str(&format!("{LOWERED_ID}\t{id}\n"));
    }
    out
}

/// The text a re-pin writes: the larger of each floor and `now`, this run's per-card unread
/// counts and the union of the `lowered-id` cards and `lowered` (this run's cards that lowered
/// without compiling); an error, writing nothing, when any count is below its floor or a card is
/// over its unread line (the total `unread` line before there are card lines).
fn repin(
    old: &str,
    now: [usize; 3],
    cards: &PerCard,
    lowered: &BTreeSet<&str>,
) -> Result<String, String> {
    let unread: usize = cards.values().sum();
    let up = unread_problem(old, unread, cards)?;
    let all: BTreeSet<&str> = lowered_ids(old).union(lowered).copied().collect();
    let old = floors(old)?;
    let mut bad: Vec<String> = KEYS
        .iter()
        .zip(old.iter().zip(now))
        .filter(|(_, (f, n))| n < *f)
        .map(|(k, (f, n))| format!("{k} {n} (floor {f})"))
        .collect();
    bad.extend(up);
    if !bad.is_empty() {
        return Err(format!(
            "refusing to re-pin past the floors: {}; move one by hand in a reviewed diff",
            bad.join(", ")
        ));
    }
    Ok(render(
        [old[0].max(now[0]), old[1].max(now[1]), old[2].max(now[2])],
        cards,
        &all,
    ))
}

/// A member path with its array indexes dropped, for counting unread members by where they sit.
fn shape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut in_index = false;
    for ch in path.chars() {
        match ch {
            '[' => {
                in_index = true;
                out.push_str("[]");
            }
            ']' => in_index = false,
            _ if in_index => {}
            _ => out.push(ch),
        }
    }
    out
}

/// The floor ids of a `census.ids` text: one per line, blank lines ignored.
fn id_set(text: &str) -> BTreeSet<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect()
}

/// Up to ten floor ids that are not in `now`; empty when every one still compiles.
fn lost<'a>(floor: &BTreeSet<&'a str>, now: &BTreeSet<&str>) -> Vec<&'a str> {
    floor
        .iter()
        .filter(|i| !now.contains(**i))
        .take(10)
        .copied()
        .collect()
}

/// The text a re-pin writes for the ids: the union of the old set and `now`, sorted.
fn repin_ids(old: &str, now: &BTreeSet<&str>) -> String {
    let all: BTreeSet<&str> = id_set(old).union(now).copied().collect();
    all.iter().map(|i| format!("{i}\n")).collect()
}

#[test]
fn census_ratchet() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let (front, cards) = (&run.census, Arc::clone(&run.cards));
    // The pipeline census: the front end's refusals, then the compiler's.
    let mut c = Census::default();
    for (k, n) in &front.refusing {
        c.refusing.insert(k.clone(), *n);
    }
    let mut compiled = 0;
    let (mut unread, mut unread_cards) = (0, Vec::new());
    let mut shapes = std::collections::BTreeMap::<String, usize>::new();
    let mut ids = BTreeSet::new();
    let mut compile_refused = BTreeSet::new();
    let mut families = std::collections::BTreeMap::<&str, usize>::new();
    let mut layouts = std::collections::BTreeMap::<gx_ir::card::Layout, usize>::new();
    let st = gx_compile::filter::Subtypes::default();
    // CR 201.4: a name a granted ability names resolves against the program's cards.
    st.set_card_names(
        cards
            .iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    for l in cards.iter() {
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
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
        match gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, &st) {
            Ok(rows) => {
                compiled += 1;
                ids.insert(l.oracle_id.as_str());
                let paths = run.unread.get(&l.oracle_id).map_or(&[][..], Vec::as_slice);
                unread += paths.len();
                if !paths.is_empty() {
                    unread_cards.push((l.oracle_id.as_str(), paths));
                }
                for p in paths {
                    *shapes.entry(shape(p)).or_default() += 1;
                }
                *families
                    .entry(gx_compile::family::family(&l.card, &l.kinds, &rows[0]))
                    .or_default() += 1;
                *layouts.entry(l.layout).or_default() += 1;
            }
            Err(k) => {
                compile_refused.insert(l.oracle_id.as_str());
                *c.refusing.entry(k).or_default() += 1;
            }
        }
    }
    tokens(&run.verdicts, &compile_refused, &run.token_faces);
    for (f, n) in &families {
        println!("census: family {f}\t{n}");
    }
    for (layout, n) in &layouts {
        println!("census: layout {layout:?}\t{n}");
    }
    let per_card: PerCard = unread_cards.iter().map(|(id, p)| (*id, p.len())).collect();
    print!(
        "census:\n{}",
        render_counts([front.cards, front.lowerable, compiled], unread)
    );
    for (name, n) in c.top(TOP) {
        println!("census: top {name}\t{n}");
    }
    let mut sole: Vec<_> = front.sole.iter().collect();
    sole.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, n) in sole.into_iter().take(TOP) {
        println!("census: sole {k}\t{n}");
    }
    // Every reason, for the measures page's full list: the cards it refuses,
    // and the cards on which it is the only gap.
    for (k, n) in &c.refusing {
        println!("census: kind {k}\t{n}");
    }
    for (k, n) in &front.sole {
        println!("census: alone {k}\t{n}");
    }
    for (k, n) in c
        .refusing
        .iter()
        .filter(|(k, _)| k.starts_with("engine:") || k.starts_with("compile:"))
    {
        println!("census: compile {k}\t{n}");
    }
    // #3536: members of compiled cards present and not read, by where they sit.
    let mut by_shape: Vec<_> = shapes.iter().collect();
    by_shape.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (p, n) in by_shape.into_iter().take(TOP) {
        println!("census: unread shape {p}\t{n}");
    }
    println!("census: unread cards\t{}", unread_cards.len());
    let counts = [front.cards, front.lowerable, compiled];
    if std::env::var_os("GX_CENSUS_PIN").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let text =
            repin(PINNED, counts, &per_card, &compile_refused).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(dir.join("census.counts"), text).expect("write the pin");
        std::fs::write(dir.join("census.ids"), repin_ids(PINNED_IDS, &ids)).expect("write the ids");
        return;
    }
    let fl = floors(PINNED).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        counts.iter().zip(fl).all(|(n, f)| *n >= f),
        "the census fell: cards {} (floor {}), lowered {} (floor {}), compiled {compiled} \
         (floor {})",
        counts[0],
        fl[0],
        counts[1],
        fl[1],
        fl[2]
    );
    let pinned_cards = card_ceilings(PINNED).unwrap_or_else(|e| panic!("{e}"));
    match unread_problem(PINNED, unread, &per_card).unwrap_or_else(|e| panic!("{e}")) {
        Some(why) => {
            for (id, paths) in &unread_cards {
                let cap = pinned_cards.as_ref().and_then(|p| p.get(id).copied());
                if pinned_cards.is_none() || cap.unwrap_or(0) < paths.len() {
                    println!("census: unread card {id}\t{}", paths.join(" "));
                }
            }
            panic!(
                "compiled cards hold members their lowering never read, over the pinned ceiling: \
                 {why}; read the new one, or consume it with a reason (`gx_front::fields::consume`); \
                 the `census: unread card` lines above list each card by Oracle id"
            );
        }
        None if ceiling(PINNED).ok().flatten().is_none() && pinned_cards.is_none() => {
            println!("census: {UNREAD} has no ceiling yet: the pins workflow writes it")
        }
        None => {}
    }
    let lowered_now: BTreeSet<&str> = ids.union(&compile_refused).copied().collect();
    let unlowered = lost(&lowered_ids(PINNED), &lowered_now);
    assert!(
        unlowered.is_empty(),
        "cards in census.counts' lowered-id lines no longer lower (first {}): {}",
        unlowered.len(),
        unlowered.join(" ")
    );
    let gone = lost(&id_set(PINNED_IDS), &ids);
    assert!(
        gone.is_empty(),
        "cards in census.ids no longer compile (first {}): {}",
        gone.len(),
        gone.join(" ")
    );
}

/// Token making (B26): the token-making operations of every pool card
/// (`all`, what the census refused before token making lowered) and of
/// every one the pipeline still refuses (`refused`), by recipe, count, who,
/// entry and the characteristics a defined recipe names; the top 30 rows of
/// each, printed, never pinned.
fn tokens(
    front: &std::collections::BTreeMap<String, Vec<lower::Refusal>>,
    compile: &BTreeSet<&str>,
    faces: &[(String, Vec<String>)],
) {
    let mut all = std::collections::BTreeMap::<&str, usize>::new();
    let mut ref_rows = std::collections::BTreeMap::<&str, usize>::new();
    for (id, profs) in faces {
        let is_refused =
            front.get(id).is_some_and(|k| !k.is_empty()) || compile.contains(id.as_str());
        for s in profs {
            *all.entry(s.as_str()).or_default() += 1;
            if is_refused {
                *ref_rows.entry(s.as_str()).or_default() += 1;
            }
        }
    }
    for (what, rows) in [("all", all), ("refused", ref_rows)] {
        let mut top: Vec<_> = rows.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let total: usize = rows.values().sum();
        println!(
            "census: tokens {what}: {} rows, {total} card rows",
            rows.len()
        );
        for (k, n) in top.into_iter().take(30) {
            println!("census: tokens {what} {n}\t{k}");
        }
    }
}

#[cfg(test)]
mod floor_rules {
    use super::*;

    const OK: &str = "cards\t10\nlowered\t4\ncompiled\t2\n";

    #[test]
    fn a_missing_or_malformed_line_is_an_error_not_zero() {
        assert_eq!(floors(OK), Ok([10, 4, 2]));
        let e = floors("cards\t10\nlowered\t4\n").unwrap_err();
        assert!(e.contains("compiled"), "{e}");
        let e = floors("cards\t10\nlowered\tx\ncompiled\t2\n").unwrap_err();
        assert!(e.contains("lowered"), "{e}");
        assert!(floors("").is_err());
    }

    const NONE: BTreeSet<&str> = BTreeSet::new();

    fn cards<'a>(rows: &[(&'a str, usize)]) -> PerCard<'a> {
        rows.iter().copied().collect()
    }

    /// The `lowered-id` lines are a union over re-pins, and a card that compiles later stays
    /// listed (it lowers still); `lost` names a listed card that stopped lowering.
    #[test]
    fn the_lowered_ids_are_a_union_and_a_lost_one_is_named() {
        let first = repin(OK, [10, 4, 2], &PerCard::new(), &["b", "a"].into()).unwrap();
        assert_eq!(
            first,
            format!("{OK}unread\t0\nlowered-id\ta\nlowered-id\tb\n")
        );
        let second = repin(&first, [10, 4, 2], &PerCard::new(), &["c"].into()).unwrap();
        assert_eq!(lowered_ids(&second), ["a", "b", "c"].into());
        let now: BTreeSet<&str> = ["a", "c", "d"].into();
        assert_eq!(lost(&lowered_ids(&second), &now), ["b"]);
    }

    #[test]
    fn a_repin_never_lowers_a_floor() {
        let none = PerCard::new();
        let e = repin(OK, [10, 3, 2], &none, &BTreeSet::new()).unwrap_err();
        assert!(e.contains("lowered 3 (floor 4)"), "{e}");
        let seven = cards(&[("x", 7)]);
        let lo = BTreeSet::new();
        assert_eq!(
            repin(OK, [12, 4, 5], &seven, &lo),
            Ok(render([12, 4, 5], &seven, &lo))
        );
        assert!(repin("cards\t1\n", [9, 9, 9], &none, &lo).is_err());
    }

    /// #3536: the first re-pin writes a line per card; later ones only lower a card's line, and
    /// refuse a rise. A file with only the total line (before the first per-card pin) holds the
    /// total as the ceiling.
    #[test]
    fn the_unread_ceiling_only_falls_per_card() {
        assert_eq!(ceiling(OK), Ok(None));
        assert_eq!(card_ceilings(OK), Ok(None));
        let total = format!("{OK}unread\t9\n");
        let e = repin(&total, [10, 4, 2], &cards(&[("a", 6), ("b", 4)]), &NONE).unwrap_err();
        assert!(e.contains("unread 10 (ceiling 9)"), "{e}");
        let pinned =
            repin(&total, [10, 4, 2], &cards(&[("a", 6), ("b", 3)]), &NONE).expect("the first pin");
        assert_eq!(
            pinned,
            format!("{OK}unread\t9\nunread-card\ta\t6\nunread-card\tb\t3\n")
        );
        assert_eq!(
            card_ceilings(&pinned),
            Ok(Some(cards(&[("a", 6), ("b", 3)])))
        );
        let lower = repin(&pinned, [10, 4, 2], &cards(&[("a", 5)]), &NONE).expect("a read member");
        assert_eq!(lower, format!("{OK}unread\t5\nunread-card\ta\t5\n"));
        let e = repin(&pinned, [10, 4, 2], &cards(&[("a", 6), ("b", 4)]), &NONE).unwrap_err();
        assert!(e.contains("b 4 (ceiling 3)"), "{e}");
        let e = card_ceilings(&format!("{OK}unread-card\ta\tx\n")).unwrap_err();
        assert!(e.contains("unread-card"), "{e}");
        let e = ceiling(&format!("{OK}unread\tx\n")).unwrap_err();
        assert!(e.contains("unread"), "{e}");
    }

    /// 12-19: three changes each passed a total ceiling with room left and crossed it together.
    /// Per card there is no shared room: each change that adds an unread member to a card fails
    /// on its own base, whatever the others read, and changes that add none pass in any order.
    #[test]
    fn crossed_changes_fail_on_their_own_base_not_on_main() {
        let base = render([10, 4, 2], &cards(&[("a", 3), ("b", 2)]), &NONE);
        // one change read a member of `a` after the pin: main holds 4, the pin still 5
        let read_a = cards(&[("a", 2), ("b", 2)]);
        assert_eq!(unread_problem(&base, 4, &read_a), Ok(None));
        // a change on that main compiles a new card `c` with one unread member: 5, at a total
        // ceiling of 5, passes (the room `read_a` left); per card it fails on its own base
        let new_c = cards(&[("a", 2), ("b", 2), ("c", 1)]);
        assert_eq!(
            unread_problem(&render_counts([10, 4, 2], 5), 5, &new_c),
            Ok(None)
        );
        let why = unread_problem(&base, 5, &new_c)
            .unwrap()
            .expect("c has no line");
        assert!(why.contains("c 1 (ceiling 0)"), "{why}");
        // the pins bot re-pins after `read_a` merged; a change that adds nothing still passes
        let after = repin(&base, [10, 4, 2], &read_a, &NONE).unwrap();
        assert_eq!(unread_problem(&after, 4, &read_a), Ok(None));
    }

    #[test]
    fn a_shape_drops_array_indexes() {
        assert_eq!(
            shape("abilities[12].args.cost[0]"),
            "abilities[].args.cost[]"
        );
        assert_eq!(
            shape("faces[1].characteristics.defense"),
            "faces[].characteristics.defense"
        );
    }

    #[test]
    fn a_swap_fails_naming_the_lost_id() {
        let floor = id_set("a\nb\nc\n");
        let now: BTreeSet<&str> = ["a", "c", "d"].into();
        assert_eq!(now.len(), floor.len(), "the net count is unchanged");
        assert_eq!(lost(&floor, &now), ["b"]);
        assert!(lost(&floor, &["a", "b", "c", "d"].into()).is_empty());
        let many: String = (0..30).map(|i| format!("{i:02}\n")).collect();
        assert_eq!(lost(&id_set(&many), &BTreeSet::new()).len(), 10);
    }

    #[test]
    fn the_id_repin_is_a_sorted_union() {
        let now: BTreeSet<&str> = ["c", "a"].into();
        assert_eq!(repin_ids("b\na\n", &now), "a\nb\nc\n");
    }
}
