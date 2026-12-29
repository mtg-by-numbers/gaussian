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
//! No ceiling holds beside the floors (#3536, #6229): a compiled card's IR may
//! hold no member that its lowering neither read nor consumed with a reason
//! (`gx_front::fields::tallied`). One that does fails the census, which lists
//! each such card by Oracle id with its member paths, so a change that lets a
//! compiled card drop a field is red on its own pull request. Nothing is
//! pinned for it: the check compares with zero, never with a number the
//! `pins` workflow writes, and a re-pin refuses while any compiled card has
//! one. The `unread<TAB>total` line a re-pin writes is that zero, for the
//! pages; older `unread-card` lines are not read, and the next re-pin drops
//! them. It is a census failure, not a front-end refusal: four cards that
//! lower and do not compile hold unread members (a refusal would drop them
//! below the `lowered` floor), and the ledger doubles a lowering pass, which
//! only the census pays.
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

/// The key after the floors: compiled cards' members present and not read, always 0 on a
/// passing run (#3536).
const UNREAD: &str = "unread";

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

/// A compiled card's Oracle id and the member paths its lowering never read.
type Unread<'a> = (&'a str, &'a [String]);

/// Why compiled cards with unread members fail, naming each card and its paths, or `None`
/// when no compiled card has one. Zero is the bar: no ceiling, nothing pinned.
fn unread_failure(cards: &[Unread]) -> Option<String> {
    let total: usize = cards.iter().map(|(_, p)| p.len()).sum();
    (total > 0).then(|| {
        let each: Vec<String> = cards
            .iter()
            .filter(|(_, p)| !p.is_empty())
            .map(|(id, p)| format!("{id} {}", p.join(" ")))
            .collect();
        format!(
            "{} compiled cards hold {total} members their lowering never read: {}",
            each.len(),
            each.join(", ")
        )
    })
}

/// The counts and the total unread, as the run prints them and the file starts.
fn render_counts(c: [usize; 3], unread: usize) -> String {
    format!(
        "cards\t{}\nlowered\t{}\ncompiled\t{}\n{UNREAD}\t{unread}\n",
        c[0], c[1], c[2]
    )
}

/// The floors file's text for these counts and these cards that lowered without compiling
/// (`unread` is 0: a re-pin with any unread member is refused).
fn render(c: [usize; 3], lowered: &BTreeSet<&str>) -> String {
    let mut out = render_counts(c, 0);
    for id in lowered {
        out.push_str(&format!("{LOWERED_ID}\t{id}\n"));
    }
    out
}

/// The text a re-pin writes: the larger of each floor and `now` and the union of the
/// `lowered-id` cards and `lowered` (this run's cards that lowered without compiling); an
/// error, writing nothing, when any count is below its floor or a compiled card has an unread
/// member (`unread`).
fn repin(
    old: &str,
    now: [usize; 3],
    unread: &[Unread],
    lowered: &BTreeSet<&str>,
) -> Result<String, String> {
    let up = unread_failure(unread);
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
        st.next_judged();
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
            repin(PINNED, counts, &unread_cards, &compile_refused).unwrap_or_else(|e| panic!("{e}"));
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
    if let Some(why) = unread_failure(&unread_cards) {
        for (id, paths) in &unread_cards {
            println!("census: unread card {id}\t{}", paths.join(" "));
        }
        panic!(
            "{why}; read each one where the lowering decides, or consume it with a reason \
             (`gx_front::fields::consume`); the `census: unread card` lines above list them"
        );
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

    /// The `lowered-id` lines are a union over re-pins, and a card that compiles later stays
    /// listed (it lowers still); `lost` names a listed card that stopped lowering.
    #[test]
    fn the_lowered_ids_are_a_union_and_a_lost_one_is_named() {
        let first = repin(OK, [10, 4, 2], &[], &["b", "a"].into()).unwrap();
        assert_eq!(
            first,
            format!("{OK}unread\t0\nlowered-id\ta\nlowered-id\tb\n")
        );
        let second = repin(&first, [10, 4, 2], &[], &["c"].into()).unwrap();
        assert_eq!(lowered_ids(&second), ["a", "b", "c"].into());
        let now: BTreeSet<&str> = ["a", "c", "d"].into();
        assert_eq!(lost(&lowered_ids(&second), &now), ["b"]);
    }

    #[test]
    fn a_repin_never_lowers_a_floor() {
        let lo = BTreeSet::new();
        let e = repin(OK, [10, 3, 2], &[], &lo).unwrap_err();
        assert!(e.contains("lowered 3 (floor 4)"), "{e}");
        assert_eq!(repin(OK, [12, 4, 5], &[], &lo), Ok(render([12, 4, 5], &lo)));
        assert!(repin("cards\t1\n", [9, 9, 9], &[], &lo).is_err());
    }

    /// #6229: one unread member of one compiled card fails, whatever `census.counts` holds; a
    /// re-pin refuses it, and with none it writes `unread` 0 and drops the old ceiling lines.
    #[test]
    fn any_unread_member_fails_with_no_ceiling() {
        let one = ["characteristics.defense".to_owned()];
        let read: [String; 0] = [];
        assert_eq!(unread_failure(&[("a", &read)]), None);
        let why = unread_failure(&[("a", &read), ("b", &one)]).expect("b fails");
        assert!(why.contains("1 compiled cards hold 1 members"), "{why}");
        assert!(why.contains("b characteristics.defense"), "{why}");
        let old = format!("{OK}unread\t96\nunread-card\tb\t2\n");
        let e = repin(&old, [10, 4, 2], &[("b", &one)], &BTreeSet::new()).unwrap_err();
        assert!(e.contains("b characteristics.defense"), "{e}");
        let lo = BTreeSet::new();
        assert_eq!(
            repin(&old, [10, 4, 2], &[("b", &read)], &lo),
            Ok(format!("{OK}unread\t0\n"))
        );
    }

    /// An invented creature face carrying a member no lowering reads (as a release that adds a
    /// field would): it lowers and compiles, and the census fails naming the card and member.
    /// Without the member the same face passes.
    #[test]
    fn an_invented_card_with_an_unread_member_fails() {
        use gx_front::{fields, json, ogram::FaceRec};
        let unread_of = |extra: &str| -> Vec<String> {
            let card = format!(
                r#"{{"abilities":[],"characteristics":{{"card_types":["Creature"],
                "color_indicator":[],"defense":null,"loyalty":null,
                "mana_cost":[{{"Generic":1}},{{"Color":"Green"}}],"power_toughness":[2,2],
                "subtypes":["Bear"],"supertypes":[]}}{extra}}}"#
            );
            let f = FaceRec {
                oracle_id: "stub-unread".into(),
                face_index: 0,
                name: "Stub Unread Bear".into(),
                layout: "normal".into(),
                status: "unique".into(),
                readings: 1,
                printed_pt: "Known".into(),
                meld: None,
                pool: true,
                card: json::parse(card.as_bytes()).expect("the face parses"),
            };
            let s = json::parse(br#"{"schema":{"types":{}}}"#).expect("schema JSON");
            let schema = gx_front::census::Schema::new(&s).expect("schema");
            let (l, tally) = fields::tallied(|| lower::judge(&schema, &f));
            let l = l.expect("the face lowers");
            let st = gx_compile::filter::Subtypes::default();
            gx_compile::layout::compile_lowered(&[&l.card], l.layout, &[], None, &st)
                .expect("the card compiles");
            tally[&(f.oracle_id.clone(), 0)].clone()
        };
        let clean = unread_of("");
        assert_eq!(unread_failure(&[("stub-unread", &clean)]), None);
        let dropped = unread_of(r#","invented_member":3"#);
        assert_eq!(dropped, ["invented_member"]);
        let why = unread_failure(&[("stub-unread", &dropped)]).expect("the census fails");
        assert!(why.contains("stub-unread invented_member"), "{why}");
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
