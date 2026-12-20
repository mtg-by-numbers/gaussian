//! A four-seat Commander game of real cards from everything the pipeline
//! compiles (`gx_bench::real_cmdr`): four legal 100-card decks (CR 903.5a,
//! 903.5b, 903.5c), a commander at every seat in the command zone (903.6),
//! 40 life (903.7), commander tax (903.8), commander damage (903.10a), and
//! the game played by a fixed policy to its end (104.2a) under the armed
//! checking allocator. Prints counts only (no card names or text); skips,
//! saying so, when the release is absent.
//!
//! Also the deck-list report: lists by Oracle id in the gitignored
//! `.cards/oracle-grammar/decks/*.txt`, how many cards of each compile, and
//! what blocks the rest (ids and refusal kinds only).

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_bench::real_cmdr;
use gx_bench::transition::n4;

/// Turns a game may take before the test calls it stuck.
const TURNS: u32 = 240;

fn skip() {
    println!("real_commander: SKIP: {}", gx_front::ogram::ABSENT);
}

/// CR 903.5: every deck passes the Commander row's deck check, holds 99
/// cards and a commander.
#[test]
fn the_four_decks_are_legal_commander_decks() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    println!("real_commander: program cards={}", c.book.len());
    for k in 0..4 {
        assert_eq!(c.decks[k].len(), 99, "deck {k}: 99 cards and a commander");
        c.check(k).unwrap_or_else(|e| panic!("deck {k}: {e:?}"));
        let mut per: BTreeMap<&str, usize> = BTreeMap::new();
        let mut spells = c.decks[k].clone();
        spells.sort_unstable();
        spells.dedup();
        for &card in &spells {
            let lands = c
                .book
                .row(card)
                .is_some_and(|r| r.types & gx_compile::layout::types::LAND != 0);
            if !lands {
                *per.entry(c.family(card)).or_default() += 1;
            }
        }
        let mv = c.book.row(c.commanders[k]).map_or(0, |r| r.mana_value);
        println!(
            "real_commander: deck {k} commander_mana_value={mv} identity={:#07b} nonland={} families={}",
            c.facts[usize::from(c.commanders[k])].identity.bits(),
            per.values().sum::<usize>(),
            per.len()
        );
        for (f, n) in &per {
            println!("real_commander: deck {k} family {f}\t{n}");
        }
    }
}

/// One seed played to its end: zero allocations while armed, zero counted
/// stalls, four commanders, a winner (CR 104.2a). Returns the chain hash,
/// or `None` when the release is absent. The eight seeds are one test
/// function each (`seed_tests!`), so Bazel runs them as separate targets.
fn commander_game(seed: u64) -> Option<u64> {
    let Some(r) = n4::real_cmdr_play(seed, TURNS).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"))
    else {
        skip();
        return None;
    };
    let s = &r.stats;
    let tax = r
        .casts
        .iter()
        .flatten()
        .map(|&c| u32::from(c.saturating_sub(1)) * 2)
        .max()
        .unwrap_or(0);
    let from_command: u32 = r.casts.iter().flatten().map(|&c| u32::from(c)).sum();
    let dealt: u32 = r.cmd_damage.iter().map(|d| d.0).sum();
    println!(
        "real_commander: seed {seed} turns={} decisions={} casts={} commander_casts={from_command} highest_tax={tax} activations={} commander_damage={dealt} trigger_puts={} trigger_drops={} over={} winners={:#06b} life={:?}",
        s.turns,
        s.decisions,
        s.casts,
        r.cmdr.activations,
        r.reach.puts,
        r.reach.drops,
        s.over,
        s.winners,
        s.life
    );
    println!(
        "real_commander: seed {seed} repl_max={} control_max={}",
        r.cmdr.repl_max, r.cmdr.control_max
    );
    println!(
        "real_commander: seed {seed} by_kind[priority,mana,attackers,blockers,choose,mulligan,order]={:?} by_topic[plain,mana,target,announce,hand,permanent,yesno,replacement,state]={:?}",
        s.by_kind, r.cmdr.by_topic
    );
    // Each loser by cause: life (704.5a), commander damage (704.6c),
    // poison (704.5c), an empty library (704.5b), else other.
    let mut lost = [0usize; 5];
    for seat in 0..4 {
        if s.winners & (1 << seat) != 0 {
            continue;
        }
        let cause = if s.life[seat] <= 0 {
            0
        } else if r.cmd_damage[seat].1 >= 21 {
            1
        } else if r.poison[seat] >= 10 {
            2
        } else if r.drew_empty & (1 << seat) != 0 {
            3
        } else {
            4
        };
        lost[cause] += 1;
    }
    assert_eq!(s.allocs, 0, "seed {seed}: the engine allocated while armed");
    assert_eq!(r.cmdr.stalls, 0, "seed {seed}: capacity stalls");
    assert_eq!(s.commanders, 4, "seed {seed}: every seat has a commander");
    assert!(
        s.over && s.winners != 0,
        "seed {seed}: the game ended with a winner"
    );
    let mut fam_cards: BTreeMap<&str, (usize, usize, usize, usize)> = BTreeMap::new();
    for fam in &r.families {
        fam_cards.entry(fam).or_default().0 += 1;
    }
    for (k, fam) in r.families.iter().enumerate() {
        let id = k + 1;
        let e = fam_cards.entry(fam).or_default();
        if r.reach.counts.cast[id] > 0 {
            e.1 += 1;
        }
        if r.reach.counts.activated[id] > 0 {
            e.2 += 1;
        }
        if r.reach.counts.triggered[id] > 0 {
            e.3 += 1;
        }
    }
    println!(
        "real_commander: seed {seed} losers life={} commander_damage={} poison={} empty_library={} other={}",
        lost[0], lost[1], lost[2], lost[3], lost[4]
    );
    println!(
        "real_commander: seed {seed} family\tcards\tcast\tactivated\ttriggered (cards of the seed's four decks)"
    );
    for (f, (n, c, a, t)) in &fam_cards {
        println!("real_commander: seed {seed} family {f}\t{n}\t{c}\t{a}\t{t}");
    }
    Some(r.reach.hash())
}

macro_rules! seed_tests {
    ($($name:ident: $seed:expr,)*) => {
        $(
            #[test]
            fn $name() {
                commander_game($seed);
            }
        )*
    };
}

seed_tests! {
    a_commander_game_ends_with_a_winner_seed_1_shard_a: 1,
    a_commander_game_ends_with_a_winner_seed_2_shard_a: 2,
    a_commander_game_ends_with_a_winner_seed_3_shard_a: 3,
    a_commander_game_ends_with_a_winner_seed_4_shard_b: 4,
    a_commander_game_ends_with_a_winner_seed_5_shard_b: 5,
    a_commander_game_ends_with_a_winner_seed_6_shard_b: 6,
    a_commander_game_ends_with_a_winner_seed_7_shard_c: 7,
    a_commander_game_ends_with_a_winner_seed_8_shard_c: 8,
}

/// Determinism: a seed played twice gives the same chain hash (no pinned
/// number).
#[test]
fn the_same_seed_gives_the_same_chain_hash_shard_c() {
    let first = commander_game(1);
    let again = commander_game(1);
    assert_eq!(again, first, "the same seed gives the same chain hash");
}

/// The deck-list report: per list in `.cards/oracle-grammar/decks/`, the
/// cards that compile and the refusals blocking the rest (ids and kinds
/// only). Ignored by default because the fetch does not provide deck lists;
/// run with `--ignored`, where a missing list is a failure.
#[test]
#[ignore = "report: needs <release>/decks/*.txt, which the fetch does not provide; run with --ignored"]
fn deck_lists_report() {
    let reports = match real_cmdr::lists::report() {
        Ok(r) => r,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    if reports.is_empty() {
        panic!("deck_lists: no list in <release>/decks/*.txt (one `<oracle id> <count>` per line)");
    }
    for r in &reports {
        assert!(r.cards > 0, "deck_lists: {}: empty list", r.name);
        assert!(
            r.distinct <= r.cards as usize,
            "deck_lists: {}: distinct ({}) > cards ({})",
            r.name,
            r.distinct,
            r.cards
        );
        assert!(
            r.compiled <= r.cards,
            "deck_lists: {}: compiled ({}) > cards ({})",
            r.name,
            r.compiled,
            r.cards
        );
        assert!(
            !r.seatable || r.compiled == r.cards,
            "deck_lists: {}: seatable with compiled ({}) != cards ({})",
            r.name,
            r.compiled,
            r.cards
        );
        println!(
            "deck_lists: {} cards={} distinct={} compiled={} seatable={}",
            r.name, r.cards, r.distinct, r.compiled, r.seatable
        );
        for (k, n) in &r.reasons {
            println!("deck_lists: {} reason {k}\t{n}", r.name);
        }
        for (id, ks) in &r.blocked {
            println!("deck_lists: {} blocked {id}\t{}", r.name, ks.join(","));
        }
    }
}

#[test]
fn list_lines_parse() {
    let l = real_cmdr::lists::parse("# a deck\n\nabc 2\ndef\n").expect("parses");
    assert_eq!(l, vec![("abc".to_string(), 2), ("def".to_string(), 1)]);
    assert!(real_cmdr::lists::parse("abc two").is_err());
}

/// The WUBRG bits of a release record's `source.color_identity`, with its
/// `source.name` (kept in memory only, to join the decks' names).
fn release_identity(line: &[u8]) -> Option<(String, u8)> {
    let v = gx_front::json::parse(line).expect("a face line parses");
    let src = v.get("source")?;
    let name = src.get("name")?.str()?.to_string();
    let ids = src.get("color_identity")?.arr()?;
    let bits = ids
        .iter()
        .filter_map(|c| c.str())
        .fold(0, |b, c| b | "WUBRG".find(c).map_or(0, |i| 1u8 << i));
    Some((name, bits))
}

/// CR 903.4, 903.5c: no card of a built-in deck has a release colour
/// identity outside its commander's. A spell's own mana symbols count in
/// identity (`layout::produced` walks the spell), so the five-colour spell
/// the third deck used to hold is not eligible for it. Counts only.
#[test]
fn no_deck_card_is_off_its_commanders_release_identity() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let dir = gx_front::ogram::default_dir().expect(gx_front::ogram::ABSENT);
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let mut release: BTreeMap<String, u8> = BTreeMap::new();
    // A two-faced card's face records carry no colour identity: its card's
    // is the release's by Oracle id (CR 903.4), named by its front face.
    let by_id = rel.color_identities().expect("the source decodes");
    rel.faces(|f, line| {
        if f.pool && f.face_index == 0 {
            match release_identity(line) {
                Some((name, bits)) => {
                    release.insert(name, bits);
                }
                None => {
                    if let Some(&bits) = by_id.get(&f.oracle_id) {
                        release.insert(f.name.clone(), bits);
                    }
                }
            }
        }
    })
    .expect("the faces decode");
    let of = |card: u16| {
        let name = c.names.get(usize::from(card) - 1).expect("a card's name");
        *release.get(name).expect("a deck card is in the release")
    };
    for k in 0..4 {
        let ci = of(c.commanders[k]);
        let off = c.decks[k].iter().filter(|&&d| of(d) & !ci != 0).count();
        println!(
            "real_commander: deck {k} cards off the commander's release identity={off} (commander identity {ci:#07b})"
        );
        assert_eq!(off, 0, "deck {k}: cards outside the commander's identity");
        c.check(k).unwrap_or_else(|e| panic!("deck {k}: {e:?}"));
    }
}

/// CR 903.5a, 903.5b, 903.5c: the four pinned Commander decks are legal
/// 100-card decks (99 cards plus a commander) and play seed 3 with zero
/// allocations while armed and zero capacity stalls.
#[test]
fn fixed_decks_are_pinned_legal_and_play() {
    let c = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    for k in 0..4 {
        assert_eq!(c.decks[k].len(), 99, "deck {k}: 99 cards and a commander");
        assert!(c.commanders[k] > 0, "deck {k}: has a commander");
        c.check(k).unwrap_or_else(|e| panic!("deck {k}: {e:?}"));
        // CR 100.2a: every deck slot holds a card, a face with at least one card type.
        for &card in core::iter::once(&c.commanders[k]).chain(&c.decks[k]) {
            assert_ne!(
                c.card_types(card),
                0,
                "deck {k}: {} has no card type",
                c.oracle_ids[usize::from(card) - 1]
            );
        }
    }
    let Some(r) = n4::real_cmdr_play_fixed(3, TURNS).unwrap_or_else(|e| panic!("seed 3: {e:?}"))
    else {
        return skip();
    };
    println!(
        "real_commander: fixed seed 3 stalls={} mana_approx={} mana_approx_max={}",
        r.cmdr.stalls, r.cmdr.mana_approx, r.cmdr.mana_approx_max
    );
    println!("real_commander: fixed seed 3 repl_max={} control_max={}", r.cmdr.repl_max, r.cmdr.control_max);
    assert!(r.cmdr.control_max > 0, "fixed seed 3: control stack read");
    assert!(r.cmdr.control_max as usize <= 6 * gx_state::store::n4::S, "fixed seed 3: control_max past 6 x S");
    assert!(r.cmdr.repl_max >= 1, "fixed seed 3: the 903.9b entry was seen");
    assert_eq!(r.stats.allocs, 0, "fixed seed 3: allocated while armed");
    assert_eq!(r.cmdr.stalls, 0, "fixed seed 3: capacity stalls");
    assert!(
        r.cmdr.mana_approx >= r.cmdr.mana_approx_max,
        "fixed seed 3: mana_approx ({}) < mana_approx_max ({})",
        r.cmdr.mana_approx,
        r.cmdr.mana_approx_max
    );
}

/// `CmdrStats::absorb` sums stalls and approximated mana listings with
/// saturation and keeps the largest single-environment `mana_approx`.
#[test]
fn absorb_keeps_the_sum_and_the_maximum() {
    let mut s = n4::CmdrStats::default();
    s.absorb(3, 2);
    s.absorb(0, 5);
    assert_eq!(s.stalls, 3);
    assert_eq!(s.mana_approx, 7);
    assert_eq!(s.mana_approx_max, 5);
    s.absorb(u32::MAX, u32::MAX);
    assert_eq!(s.stalls, u32::MAX);
    assert_eq!(s.mana_approx, u32::MAX);
    assert_eq!(s.mana_approx_max, u32::MAX);
    s.absorb(0, 1);
    assert_eq!(s.mana_approx_max, u32::MAX);
}

/// Adding a newly lowered stand-in card to the lowered pool does not change
/// the four pinned decks or their card ids (`real_cmdr::load_fixed_from`).
#[test]
fn fixed_decks_ignore_a_newly_lowered_card() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        return skip();
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let mut all = gx_front::lower::cached(&rel).expect("lowered cache");
    let legal = rel.legalities().expect("legalities");
    let before = real_cmdr::load_fixed().expect("load_fixed before");
    let whole = real_cmdr::load_fixed_from(&all, &legal).expect("load_fixed_from the whole pool");
    assert_eq!(whole.commanders, before.commanders, "index: commanders");
    assert_eq!(whole.decks, before.decks, "index: decks");
    assert_eq!(whole.oracle_ids, before.oracle_ids, "index: oracle ids");
    assert_eq!(whole.names, before.names, "index: names");
    assert_eq!(whole.families, before.families, "index: families");
    assert_eq!(whole.facts, before.facts, "index: deck facts");
    let tail = gx_front::lower::Lowered {
        oracle_id: "zzzzzzzz-zzzz-zzzz-zzzz-zzzzzzzzzzzz".into(),
        name: "standin-0001".into(),
        ..Default::default()
    };
    all.push(tail);
    assert!(all.is_sorted_by(|a, b| a.oracle_id <= b.oracle_id));
    let after = real_cmdr::load_fixed_from(&all, &legal).expect("load_fixed_from after push");
    assert_eq!(
        after.commanders, before.commanders,
        "commander ids unchanged"
    );
    assert_eq!(after.decks, before.decks, "deck card ids unchanged");
    assert_eq!(
        after.oracle_ids, before.oracle_ids,
        "oracle id table unchanged"
    );
    let head = gx_front::lower::Lowered {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "standin-0000".into(),
        ..Default::default()
    };
    all.insert(0, head);
    assert!(all.is_sorted_by(|a, b| a.oracle_id <= b.oracle_id));
    let shifted = real_cmdr::load_fixed_from(&all, &legal).expect("load_fixed_from after shift");
    assert_eq!(
        shifted.commanders, before.commanders,
        "commander ids unchanged after shift"
    );
    assert_eq!(
        shifted.decks, before.decks,
        "deck card ids unchanged after shift"
    );
    assert_eq!(
        shifted.oracle_ids, before.oracle_ids,
        "oracle id table unchanged after shift"
    );
}

/// Snapshot helper: prints the four dynamic decks' Oracle ids as Rust `const`
/// tables for `crates/gx-bench/src/real_cmdr/fixed.rs`. Ids only, no names.
#[test]
#[ignore = "snapshot helper: prints pinned Oracle-id tables; run with --ignored --nocapture"]
fn print_fixed_ids() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let oid = |card: u16| c.oracle_ids[usize::from(card) - 1].as_str();
    println!("pub const COMMANDERS: [&str; 4] = [");
    for k in 0..4 {
        println!("    \"{}\",", oid(c.commanders[k]));
    }
    println!("];\n");
    println!("pub const SPELLS: [[&str; super::SPELLS]; 4] = [");
    for k in 0..4 {
        println!("    [");
        for &card in &c.decks[k][..real_cmdr::SPELLS] {
            println!("        \"{}\",", oid(card));
        }
        println!("    ],");
    }
    println!("];\n");
    println!("pub const BASICS: [&str; 4] = [");
    for k in 0..4 {
        let basic = c.decks[k][real_cmdr::SPELLS];
        assert!(
            c.decks[k][real_cmdr::SPELLS..].iter().all(|&x| x == basic),
            "deck {k}: basic land tail differs"
        );
        println!("    \"{}\",", oid(basic));
    }
    println!("];");
}

/// CR 712.1, 701.42a: a melded card is no card of a deck or a pool. Neither the Commander decks'
/// program, nor the proof-of-concept pool holds one, and the link pool refuses its Oracle id by name
/// (a list line, the stand-in stock). Counts only.
#[test]
fn no_deck_and_no_pool_holds_a_melded_card() {
    use gx_bench::real_cmdr::link::{MELD_RESULT, Pool};
    let dir = gx_front::ogram::default_dir();
    let Some(dir) = dir else { return skip() };
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let all = gx_front::lower::cached(&rel).expect("the release lowers");
    let melded: Vec<_> = all.iter().filter(|l| l.is_meld_result()).collect();
    assert!(!melded.is_empty(), "the pool holds melded cards");
    let names: std::collections::BTreeSet<&str> = melded.iter().map(|l| l.name.as_str()).collect();
    println!("real_commander: melded cards in the release={}", names.len());
    let c = real_cmdr::load().unwrap_or_else(|_| panic!("the decks load"));
    assert!(c.names.iter().all(|n| !names.contains(n.as_str())), "a deck's program holds one");
    let p = gx_bench::real::load().unwrap_or_else(|_| panic!("the pool loads"));
    assert!(p.names.iter().all(|n| !names.contains(n.as_str())), "the proof-of-concept pool holds one");
    let pool = Pool::load().unwrap_or_else(|_| panic!("the link pool loads"));
    for l in &melded {
        assert_eq!(pool.reasons(&l.oracle_id), [MELD_RESULT], "{}", l.oracle_id);
    }
}
