//! Tests of the engine-neutral adapter half, built on a development machine:
//!
//!   rustc --edition 2024 --test tools/xengine/third-party/test_canon_map.rs -o target/tcm && target/tcm
//!
//! Includes `canon_map.rs` and gaussian's `canon.rs` and `trace.rs` by path (on the quarantine box the build
//! places copies of the latter two next to `xengine.rs`). Never links the third-party engine.

#![allow(dead_code)]

#[allow(unused_imports)]
#[path = "../../../crates/gx-oracle/src/canon.rs"]
mod canon;
#[path = "canon_map.rs"]
mod canon_map;
#[path = "../../../crates/gx-oracle/src/trace.rs"]
mod trace;
// The driver's file readers name nothing of the engine either: compiled here so they build off the box.
#[path = "xe_files.rs"]
mod xe_files;
#[path = "test_unless_pay.rs"]
mod unless_pay;

use canon::{
    CanonCtx, CanonFixed, CanonPolicy, CanonRandom, MAX_SEATS, act, created_ref, dealt_ref, kind, owner_flag, pack, seat_ref,
    step, unpack,
};
use canon_map::*;

const POLICY_GOLDEN: &str = include_str!("../parity/golden/policy.tsv");

const START: &str = r#"{"schema":1,"game":3,"seed":42,"first":1,"life":40,"seats":[{"deck":"a.txt","commanders":[],"hand":[4,0,2],"library":[1,3]},{"deck":"b.txt","commanders":[9],"hand":[0,1],"library":[2]}]}"#;

fn rec(k: u8, source: u16, target: u16, owner: Option<u8>) -> OptRec {
    OptRec { kind: k, source, target, owner, ..OptRec::default() }
}

#[test]
fn start_line_gives_per_seat_order() {
    let d = parse_start(START).unwrap();
    assert_eq!((d.game, d.seed, d.first, d.life), (3, 42, 1, 40));
    assert_eq!(d.seats.len(), 2);
    assert_eq!(d.seats[0].deck, "a.txt");
    assert_eq!(d.seats[0].order, [4, 0, 2, 1, 3]);
    assert_eq!(d.seats[0].hand_len, 3);
    assert_eq!(d.seats[1].commanders, [9]);
    assert_eq!(d.seats[1].order, [0, 1, 2]);
    // Commanders take the first positions of their seat.
    assert_eq!(d.ref_of(0, 0), dealt_ref(0, 0));
    assert_eq!(d.ref_of(1, 0), dealt_ref(1, 1));
    let deck: Vec<String> = ["w", "x", "y", "z", "v"].iter().map(|s| s.to_string()).collect();
    assert_eq!(names_in_order(&d.seats[0], &deck).unwrap(), ["v", "w", "y", "x", "z"]);
    assert!(names_in_order(&d.seats[1], &deck[..2]).is_err());
}

#[test]
fn start_line_errors() {
    assert!(parse_start("not json").is_err());
    let bad_first = START.replace("\"first\":1", "\"first\":2");
    assert!(parse_start(&bad_first).is_err());
}

#[test]
fn refs_for_dealt_and_created_objects() {
    let mut m: RefMap<u64> = RefMap::default();
    m.deal(1000, dealt_ref(0, 0));
    m.deal(1001, dealt_ref(0, 1));
    // The dealt card becomes a new object on a zone change and keeps its ref.
    m.follow(|id| (id == 1000).then_some(2000));
    assert_eq!(m.get(2000), Some(dealt_ref(0, 0)));
    assert_eq!(m.get(1001), Some(dealt_ref(0, 1)));
    // A batch of creations: by source ref, then as listed; known objects keep theirs.
    m.create(&[(7, 300), (8, 200), (9, 200), (2000, 5)]);
    assert_eq!(m.get(8), Some(created_ref(0)));
    assert_eq!(m.get(9), Some(created_ref(1)));
    assert_eq!(m.get(7), Some(created_ref(2)));
    assert_eq!(m.get(2000), Some(dealt_ref(0, 0)));
    assert_eq!(m.get_or_create(11, 0), created_ref(3));
    assert_eq!(m.get_or_create(11, 0), created_ref(3));
    assert_eq!(m.get(404), None);
}

/// A cast that is taken back (CR 733.1) leaves its stack object's id to the next object made: that one is the card it
/// was made from, whichever of the two was dealt first, or a token (#6122).
#[test]
fn an_object_id_used_again_after_a_cast_is_taken_back_names_the_new_object() {
    for (first, then) in [(11, 10), (10, 11)] {
        let mut m: RefMap<u64> = RefMap::default();
        m.deal(10, 16);
        m.deal(11, 17);
        let ref_of = |id: u64| Some(if id == 10 { 16 } else { 17 });
        m.follow(|id| (id == first).then_some(50));
        assert_eq!(m.get(50), ref_of(first));
        // Taken back, and 50 is the other card's cast, which resolves as 51.
        m.follow(|_| None);
        assert_eq!(m.get(first), ref_of(first));
        let other = |id: u64| if id == then { Some(50) } else { (id == 50).then_some(51) };
        m.follow(other);
        assert_eq!([m.get(50), m.get(51), m.get(first)], [ref_of(then), ref_of(then), ref_of(first)]);
        // The same where nothing looked in between, and the first card is still followed when it moves at last.
        let mut m: RefMap<u64> = RefMap::default();
        m.deal(10, 16);
        m.deal(11, 17);
        m.follow(|id| (id == first).then_some(50));
        m.follow(|id| other(id).or((id == first).then_some(52)));
        assert_eq!([m.get(51), m.get(52)], [ref_of(then), ref_of(first)]);
    }
    let mut m: RefMap<u64> = RefMap::default();
    m.deal(10, 16);
    m.follow(|id| (id == 10).then_some(50));
    m.follow(|_| None);
    assert_eq!(m.get_or_create(50, 0), created_ref(0), "a token is no card");
}

#[test]
fn options_sort_and_map_back() {
    let land = rec(act::PLAY_LAND, dealt_ref(0, 5), 0, Some(0));
    let cast = OptRec { ability: 1, ..rec(act::CAST, dealt_ref(0, 2), 0, Some(0)) };
    let pass = OptRec::new(act::PASS);
    let recs = [land, pass, cast];
    let c = canonicalize(&recs);
    assert!(c.codes.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(c.codes[0], pass.encode());
    assert_eq!(c.origin, [1, 0, 2].map(|i| i)); // pass (0x00), land (0x10), cast (0x30)
    assert_eq!(records_of(&c.codes), [pass, land, cast]);
    // Every kind round-trips through its code, owner flag and counted operands included.
    let mode = OptRec { kind: act::MODE, mode: 3, ..OptRec::default() };
    let number = OptRec { kind: act::NUMBER, mode: 7, ..OptRec::default() };
    let tgt = rec(act::TARGET, 0, seat_ref(2), None);
    let atk = rec(act::ATTACK, dealt_ref(1, 1), seat_ref(0), None);
    for r in [land, cast, pass, mode, number, tgt, atk] {
        assert_eq!(OptRec::decode(r.encode()), r);
    }
    // The chosen index maps to the record the engine listed.
    let origin_of_choice = c.origin[2];
    assert_eq!(recs[origin_of_choice], cast);
}

#[test]
fn elision_and_decisions() {
    let at = At { turn: 1, step: canon::step::PRECOMBAT_MAIN, active: 0, stack_empty: true };
    let mut s = Session::new(PolicyName::Fixed, 0, 42, 2, false);
    // One option: elided, counted, no k, no line.
    assert_eq!(s.decide(0, kind::PRIORITY, 0, &[OptRec::new(act::PASS)], &at), Some(0));
    assert_eq!((s.k, s.elided), (0, 1));
    assert!(s.lines.is_empty());
    assert_eq!(s.decide(0, kind::PRIORITY, 0, &[], &at), None);
    // Two options: the policy plays the land; one D line.
    let land = rec(act::PLAY_LAND, dealt_ref(0, 5), 0, Some(0));
    let recs = [OptRec::new(act::PASS), land];
    assert_eq!(s.decide(0, kind::PRIORITY, purpose(act::PASS, 0), &recs, &at), Some(1));
    assert_eq!(s.k, 1);
    assert_eq!(s.lines.lines().count(), 1);
    assert!(s.lines.starts_with("D\t0\t0\t0\t0\t"));
    let (text, digest) = s.finish(0, 3);
    assert!(text.ends_with("E\t0\t0\t3\t1\t0\t1\n"));
    assert_ne!(digest, HASH_INIT);
    assert_ne!(fold_hash(HASH_INIT, digest), HASH_INIT);
    let h = header_line("third-party", "abc", PolicyName::Random, "00", 2);
    assert_eq!(h, "# engine=third-party commit=abc policy=canon-random view=masked start=00 seats=2 trace=2\n");
    assert_eq!(PolicyName::parse("canon-fixed"), Some(PolicyName::Fixed));
    assert_eq!(PolicyName::parse("fixed"), None);
}

#[test]
fn per_creature_declarations() {
    let refs = [dealt_ref(0, 9), dealt_ref(0, 2), dealt_ref(0, 5)];
    let order = creature_order(&refs);
    assert_eq!(order, [(dealt_ref(0, 2), 1), (dealt_ref(0, 5), 2), (dealt_ref(0, 9), 0)]);
    let defenders = [(seat_ref(1), None), (seat_ref(2), None)];
    let a = attack_recs(dealt_ref(0, 2), Some(0), &defenders);
    assert_eq!(a.len(), 3);
    assert_eq!(a[2].kind, act::NO_ATTACK);
    assert_eq!((a[0].kind, a[0].target), (act::ATTACK, seat_ref(1)));
    // A lone creature with nobody to attack: one option, elided.
    assert!(elides(attack_recs(dealt_ref(0, 2), Some(0), &[]).len()));
    let b = block_recs(dealt_ref(1, 0), Some(1), &[(dealt_ref(0, 2), Some(0))]);
    assert_eq!((b[0].kind, b[0].target, b[1].kind), (act::BLOCK, dealt_ref(0, 2), act::DONE));
    // The fixed policy attacks the lowest live opponent and never blocks, one creature at a time.
    let at = At { turn: 2, step: step::DECLARE_ATTACKERS, active: 0, stack_empty: true };
    let mut s = Session::new(PolicyName::Fixed, 0, 1, 3, false);
    let pick = s.decide(0, kind::ATTACK, purpose(act::ATTACK, 0), &a, &at).unwrap();
    assert_eq!((a[pick].kind, a[pick].target), (act::ATTACK, seat_ref(1)));
    let pick = s.decide(1, kind::BLOCK, 0, &[block_recs(dealt_ref(1, 0), Some(1), &[(dealt_ref(0, 2), Some(0))])].concat(), &at).unwrap();
    assert_eq!(b[pick].kind, act::DONE);
}

/// The contract's declaration codes, as `parity/golden/policy.tsv` writes them: an `ATTACK` carries only the
/// defender's owner flag (`7000950119000003`, `7000950000000000` against a seat), a `NO_ATTACK` carries none
/// (`7100950000000000`), and a block list closes with a bare `DONE` (`f000000000000000`; `NO_BLOCK` is retired).
#[test]
fn declaration_flags_match_the_contract() {
    let creature = dealt_ref(1, 5);
    let a = attack_recs(creature, Some(1), &[(seat_ref(0), None)]);
    assert_eq!(a[0].encode(), 0x7000_9500_0000_0000);
    assert_eq!(a[0].owner, None, "an ATTACK on a seat carries no flag");
    let no = attack_recs(7, Some(2), &[(3, None)]).pop().expect("a NO_ATTACK record");
    assert_eq!(no.owner, None, "NO_ATTACK packs no owner flag: {no:?}");
    assert_eq!(unpack(no.encode()).flags, 0, "NO_ATTACK flags word: {no:?}");
    assert_eq!(OptRec::decode(no.encode()).owner, None);
    let no = attack_recs(creature, Some(1), &[]).pop().expect("a NO_ATTACK record");
    assert_eq!(no.encode(), 0x7100_9500_0000_0000, "the golden NO_ATTACK code");
    // An ATTACK on an object carries that object's owner, in `b`.
    let obj = attack_recs(creature, Some(1), &[(dealt_ref(2, 9), Some(2))]);
    assert_eq!(obj[0].encode(), 0x7000_9501_1900_0003, "the golden ATTACK-on-an-object code");
    let b = block_recs(dealt_ref(2, 3), Some(2), &[(creature, Some(1))]);
    assert_eq!(b.last().map(OptRec::encode), Some(0xF000_0000_0000_0000), "the golden block-list DONE code");
}

/// Grain rule 10: an attack's purpose is `0`; a cast or activation in progress carries its own act, its
/// source ref and its owner flag (`pack(CAST, ref, 0, 0, owner_flag)`).
#[test]
fn purpose_words_match_the_contract() {
    assert_eq!(purpose_of(act::ATTACK, 7, None), 0, "an attack declaration has no purpose");
    assert_eq!(purpose_of(act::CAST, 7, Some(1)), pack(act::CAST, 7, 0, 0, 2));
    assert_eq!(purpose_of(act::ACTIVATE, 9, Some(0)), pack(act::ACTIVATE, 9, 0, 0, owner_flag(Some(0))));
    assert_eq!(purpose_of(act::ORDER, 9, Some(2)), pack(act::ORDER, 9, 0, 0, owner_flag(Some(2))));
    // An in-progress cast whose owner is unknown still names the act and the ref, with flags 0.
    assert_eq!(purpose_of(act::CAST, 7, None), pack(act::CAST, 7, 0, 0, 0));
    // Every decision that is not a cast or activation in progress is 0 (combat, priority, resolution).
    for asking in [act::PASS, act::PLAY_LAND, act::NO_BLOCK, act::TARGET, act::DONE] {
        assert_eq!(purpose_of(asking, 7, Some(1)), 0, "act {asking:#04x} has no purpose");
    }
}

/// The `ACTIVATE` ordinal counts only the object's activated, non-mana abilities (the contract's
/// "ability ordinal in printed order, never a mana ability").
#[test]
fn activate_ordinal_counts_activated_non_mana_abilities() {
    // static, activated, activated, triggered-or-mana: the engine's index 2 is the second true.
    let kinds = [false, true, true, false];
    assert_eq!(ability_ordinal(&kinds, 0), None);
    assert_eq!(ability_ordinal(&kinds, 1), Some(0));
    assert_eq!(ability_ordinal(&kinds, 2), Some(1), "the second activated ability is ordinal 1");
    assert_eq!(ability_ordinal(&kinds, 3), None);
    assert_eq!(ability_ordinal(&kinds, 4), None, "past the end is None");
    assert_eq!(ability_ordinal(&[], 0), None);
    assert_eq!(ability_ordinal(&[true, false, true], 2), Some(1));
}

fn src(source: u16, produces: &[usize]) -> PaySource {
    PaySource { source, produces: produces.iter().fold(0, |m, &c| m | color_bit(c)), opt: false, creature: false }
}

fn creature_src(source: u16, produces: &[usize]) -> PaySource {
    PaySource { creature: true, ..src(source, produces) }
}

const W: usize = 0;
const U: usize = 1;
const R: usize = 3;
const G: usize = 4;

#[test]
fn payment_ascending_ref_order() {
    // {1}{G}: the optimal set of non-creature sources is refs [10, 25] (beats [20, 25] and [10, 30]), tapped
    // in ascending ref order: 10 for generic, 25 for green.
    let sources = [src(30, &[G]), src(20, &[W]), src(25, &[G]), src(10, &[R])];
    let owed = Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() };
    let plan = plan_payment(&owed, &sources).unwrap();
    assert_eq!(plan, [(3, None), (2, Some(G))]);
}

#[test]
fn payment_looks_past_a_pick_that_leaves_a_symbol_short() {
    // {W}{G} from a white-green land (ref 10) and a basic white source (ref 20): ref 10 pays green and ref 20
    // pays white, tapped in ascending ref order.
    let sources = [src(10, &[W, G]), src(20, &[W])];
    let owed = Owed { colored: [1, 0, 0, 0, 1], generic: 0, ..Owed::default() };
    let plan = plan_payment(&owed, &sources).unwrap();
    assert_eq!(plan, [(0, Some(G)), (1, Some(W))]);
    // A cost no assignment pays is still short.
    let owed = Owed { colored: [0, 0, 0, 0, 2], generic: 0, ..Owed::default() };
    assert_eq!(plan_payment(&owed, &sources), None);
}

#[test]
fn payment_lowest_ref_wins() {
    let sources = [src(50, &[R]), src(40, &[R]), src(60, &[R])];
    let owed = Owed { colored: [0, 0, 0, 2, 0], generic: 0, ..Owed::default() };
    let plan = plan_payment(&owed, &sources).unwrap();
    assert_eq!(plan, [(1, Some(R)), (0, Some(R))]);
    // Generic spends the lowest ref among every source, whatever it makes.
    let owed = Owed { generic: 3, ..Owed::default() };
    let plan: Vec<usize> = plan_payment(&owed, &sources).unwrap().iter().map(|p| p.0).collect();
    assert_eq!(plan, [1, 0, 2]);
}

#[test]
fn payment_source_making_two_colors() {
    // Grain rule 2c: {20, 30} beats {20, 40} on ascending refs, so 20 pays blue and 30 pays white.
    let sources = [src(20, &[W, U]), src(30, &[W]), src(40, &[U])];
    let owed = Owed { colored: [1, 1, 0, 0, 0], generic: 0, ..Owed::default() };
    assert_eq!(plan_payment(&owed, &sources).unwrap(), [(0, Some(U)), (1, Some(W))]);
    // Two sources of one permanent pay once.
    let twin = [src(20, &[W]), src(20, &[U]), src(30, &[U])];
    assert_eq!(plan_payment(&owed, &twin).unwrap(), [(0, Some(W)), (2, Some(U))]);
    // A pool entry is paid ahead of every source and several entries each pay.
    let pool = [src(20, &[G]), src(POOL_REF, &[G]), src(POOL_REF, &[G])];
    let owed = Owed { colored: [0, 0, 0, 0, 2], generic: 0, ..Owed::default() };
    assert_eq!(plan_payment(&owed, &pool).unwrap(), [(1, Some(G)), (2, Some(G))]);
}

#[test]
fn payment_names_the_option_not_a_raw_entry() {
    // A pool entry and the `AssignMana` option that names it are two sources at the same ref: the payment is
    // made through the option, whichever index it sits at, so a bare pool entry stands in only for affordability.
    let raw = PaySource { source: POOL_REF, produces: color_bit(W), opt: false, creature: false };
    let named = PaySource { source: POOL_REF, produces: color_bit(W), opt: true, creature: false };
    let owed = Owed { colored: [1, 0, 0, 0, 0], generic: 0, ..Owed::default() };
    let sources = [raw, named];
    assert_eq!(next_payment(&owed, &sources, &[false, false]), Pick::Source(1, Some(W)));
    assert_eq!(plan_payment(&owed, &sources), Some(vec![(1, Some(W))]));
    // The other order: still the option, so the rule is the option and not the index.
    let sources = [named, raw];
    assert_eq!(next_payment(&owed, &sources, &[false, false]), Pick::Source(0, Some(W)));
    assert_eq!(plan_payment(&owed, &sources), Some(vec![(0, Some(W))]));
}

#[test]
fn payment_unpayable() {
    let sources = [src(20, &[W]), src(30, &[U])];
    // A color nothing makes.
    assert_eq!(plan_payment(&Owed { colored: [0, 0, 0, 1, 0], generic: 0, ..Owed::default() }, &sources), None);
    // More generic than sources.
    assert_eq!(plan_payment(&Owed { generic: 3, ..Owed::default() }, &sources), None);
    // The rule is greedy: a dual source spent on the first color leaves none for the second.
    let dual = [src(10, &[W, U])];
    assert_eq!(plan_payment(&Owed { colored: [1, 1, 0, 0, 0], generic: 0, ..Owed::default() }, &dual), None);
    // Nothing owed pays with nothing.
    assert_eq!(plan_payment(&Owed::default(), &[]), Some(vec![]));
    assert_eq!(next_payment(&Owed::default(), &sources, &[false, false]), Pick::Done);
    assert_eq!(next_payment(&Owed { generic: 1, ..Owed::default() }, &sources, &[true, true]), Pick::Short);
}

#[test]
fn payment_colorless_source_pays_generic_only() {
    let sources = [PaySource { source: 5, produces: COLORLESS, opt: false, creature: false }, src(9, &[G])];
    assert_eq!(plan_payment(&Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() }, &sources).unwrap(), [(0, None), (1, Some(G))]);
    assert_eq!(plan_payment(&Owed { colored: [0, 0, 0, 0, 2], generic: 0, ..Owed::default() }, &sources), None);
}

/// A `{C}` symbol in the cost is a sixth symbol that only a source with `COLORLESS` pays; chosen sources are
/// tapped in ascending ref order.
#[test]
fn payment_colorless_symbol() {
    let sources = [PaySource { source: 9, produces: COLORLESS, opt: true, creature: false }];
    let owed = Owed { colorless: 1, ..Owed::default() };
    assert_eq!(next_payment(&owed, &sources, &[false]), Pick::Source(0, None));
    assert_eq!(plan_payment(&owed, &sources), Some(vec![(0, None)]));
    // A source that makes only a color cannot pay it.
    assert_eq!(plan_payment(&owed, &[src(9, &[G])]), None);
    // {C}{1}: chosen set is {4, 9}, tapped in ascending ref order (4 generic, 9 colorless).
    let two = [PaySource { source: 9, produces: COLORLESS, opt: true, creature: false }, src(4, &[W])];
    let owed = Owed { colorless: 1, generic: 1, ..Owed::default() };
    assert_eq!(plan_payment(&owed, &two), Some(vec![(1, None), (0, None)]));
    // {G}{C}: chosen set is {3, 5}, tapped in ascending ref order (3 colorless, 5 green).
    let both = [PaySource { source: 3, produces: COLORLESS, opt: true, creature: false }, src(5, &[G])];
    let owed = Owed { colored: [0, 0, 0, 0, 1], colorless: 1, generic: 0 };
    assert_eq!(plan_payment(&owed, &both), Some(vec![(0, None), (1, Some(G))]));
}

/// Steps `next_payment` one pick at a time (marking the chosen permanent used and decrementing `owed`), so tests
/// can check that incremental payment agrees with `plan_payment`.
fn run_next_steps(mut owed: Owed, sources: &[PaySource]) -> Option<Vec<(usize, Option<usize>)>> {
    let mut used = vec![false; sources.len()];
    let mut out = Vec::new();
    loop {
        match next_payment(&owed, sources, &used) {
            Pick::Done => return Some(out),
            Pick::Short => return None,
            Pick::Source(i, sym) => {
                match sym {
                    Some(c) => owed.colored[c] -= 1,
                    None if owed.colorless > 0 && (sources[i].produces & COLORLESS) != 0 => owed.colorless -= 1,
                    None => owed.generic -= 1,
                }
                let r = sources[i].source;
                for (j, s) in sources.iter().enumerate() {
                    if j == i || (r != POOL_REF && s.source == r) {
                        used[j] = true;
                    }
                }
                out.push((i, sym));
            }
        }
    }
}

#[test]
fn payment_land_beats_lower_ref_creature() {
    // Grain rule 2: a lower-ref creature that makes any colour is left untapped when lands can pay {1}{G}{G}.
    let sources = [
        creature_src(16, &[W, U, 2, R, G]),
        src(20, &[G]),
        src(21, &[G]),
        src(22, &[G]),
    ];
    let owed = Owed { colored: [0, 0, 0, 0, 2], generic: 1, ..Owed::default() };
    assert_eq!(next_payment(&owed, &sources, &[false; 4]), Pick::Source(1, Some(G)));
    let plan = plan_payment(&owed, &sources).unwrap();
    let refs: Vec<u16> = plan.iter().map(|&(i, _)| sources[i].source).collect();
    assert_eq!(refs, [20, 21, 22]);
    assert_eq!(run_next_steps(owed, &sources), Some(plan));
}

#[test]
fn payment_creature_pays_when_it_is_the_only_way() {
    // Two lands and one lower-ref creature for {1}{G}{G}: all three must pay, tapped in ascending ref order.
    let sources = [
        creature_src(16, &[W, U, 2, R, G]),
        src(20, &[G]),
        src(21, &[G]),
    ];
    let owed = Owed { colored: [0, 0, 0, 0, 2], generic: 1, ..Owed::default() };
    let plan = plan_payment(&owed, &sources).unwrap();
    let refs: Vec<u16> = plan.iter().map(|&(i, _)| sources[i].source).collect();
    assert_eq!(refs, [16, 20, 21]);
    assert_eq!(run_next_steps(owed, &sources), Some(plan));

    // Only the creature makes blue, while a higher-ref land covers the generic pip: 1 creature + 1 land beats 2 creatures.
    let mixed = [
        creature_src(10, &[U]),
        creature_src(11, &[G]),
        src(30, &[G]),
    ];
    let owed = Owed { colored: [0, 1, 0, 0, 0], generic: 1, ..Owed::default() };
    let plan = plan_payment(&owed, &mixed).unwrap();
    assert_eq!(plan, [(0, Some(U)), (2, None)]);
    assert_eq!(run_next_steps(owed, &mixed), Some(plan));
}

#[test]
fn payment_pool_paid_first_and_saves_creatures() {
    // Pool {W} pays generic, higher-ref green land pays {G}, lower-ref creature stays untapped.
    let sources = [
        creature_src(16, &[G]),
        src(25, &[G]),
        PaySource { source: POOL_REF, produces: color_bit(W), opt: true, creature: false },
    ];
    let owed = Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() };
    assert_eq!(next_payment(&owed, &sources, &[false; 3]), Pick::Source(2, None));
    let plan = plan_payment(&owed, &sources).unwrap();
    assert_eq!(plan, [(2, None), (1, Some(G))]);
    assert_eq!(run_next_steps(owed, &sources), Some(plan));
}

#[test]
fn payment_large_board_avoids_creatures() {
    // More than 14 permanents (18 lands + 2 lower-ref creatures): still avoids every creature and picks lowest-ref lands.
    let mut sources = vec![creature_src(16, &[W, U, 2, R, G]), creature_src(17, &[G])];
    for r in 30..48u16 {
        sources.push(src(r, &[G]));
    }
    let owed = Owed { colored: [0, 0, 0, 0, 2], generic: 3, ..Owed::default() };
    let plan = plan_payment(&owed, &sources).unwrap();
    let refs: Vec<u16> = plan.iter().map(|&(i, _)| sources[i].source).collect();
    assert_eq!(refs, [30, 31, 32, 33, 34]);
}

/// Every golden `policy.tsv` row, through `canon_map`: options decoded to records, sorted back to the same
/// codes, and the canonical policy's pick equal to the row's expected index.
#[test]
fn golden_policy_rows_through_canon_map() {
    let mut fixed = CanonFixed::new();
    let mut random = CanonRandom::new();
    let (mut rows, mut via_session) = (0, 0);
    for line in POLICY_GOLDEN.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        assert_eq!(c.len(), 15, "{line}");
        let hex = |s: &str| u64::from_str_radix(s, 16).unwrap();
        let mut commanders = [0u8; MAX_SEATS];
        for (i, t) in c[10].split(',').enumerate() {
            commanders[i] = t.parse().unwrap();
        }
        let cx = CanonCtx {
            seed: hex(c[2]),
            seat: c[3].parse().unwrap(),
            k: c[4].parse().unwrap(),
            turn: c[5].parse().unwrap(),
            step: c[6].parse().unwrap(),
            active: c[7].parse().unwrap(),
            stack_empty: c[8] == "1",
            live: c[9].parse().unwrap(),
            commanders,
        };
        let dec_kind: u8 = c[11].parse().unwrap();
        let purpose_word = hex(c[12]);
        let codes: Vec<u64> = c[13].split(',').filter(|s| !s.is_empty()).map(hex).collect();
        let expected: u16 = c[14].parse().unwrap();

        let recs = records_of(&codes);
        let canonical = canonicalize(&recs);
        assert_eq!(canonical.codes, codes, "options survive the records: {line}");
        let reset = c[1] == "1";
        let got = match c[0] {
            "fixed" => {
                if reset {
                    fixed.reset(cx.seed, cx.seat);
                }
                fixed.pick(&canonical.codes, dec_kind, purpose_word, &cx)
            }
            "random" => {
                if reset {
                    random.reset(cx.seed, cx.seat);
                }
                random.pick(&canonical.codes, dec_kind, purpose_word, &cx)
            }
            other => panic!("unknown policy {other}"),
        };
        assert_eq!(got, expected, "{line}");
        rows += 1;

        // The session poses the same decision (a fresh policy per game, so only reset rows).
        if reset && codes.len() > 1 {
            let name = if c[0] == "fixed" { PolicyName::Fixed } else { PolicyName::Random };
            let mut s = Session::new(name, 0, cx.seed, 8, false);
            s.k = cx.k;
            s.live = cx.live;
            s.commanders = cx.commanders;
            let at = At { turn: cx.turn, step: cx.step, active: cx.active, stack_empty: cx.stack_empty };
            let idx = s.decide(cx.seat, dec_kind, purpose_word, &recs, &at).unwrap();
            assert_eq!(idx, usize::from(expected), "session: {line}");
            assert_eq!(s.k, cx.k + 1);
            via_session += 1;
        }
    }
    assert!(rows >= 60, "{rows} golden rows");
    assert!(via_session >= 10, "{via_session} session rows");
}

#[test]
fn arrange_bounds_scry_and_surveil() {
    // Scry 2: any number may go to the bottom; every card may stay or leave.
    let any = (0, u32::MAX);
    assert_eq!(away_bounds(2, any, any), Some((0, 2)));
    assert_eq!(arrange_destinations(0, 1, 0, 2), (true, true));
    // Exactly one of three leaves: the last card is forced once the others decided.
    let (lo, hi) = away_bounds(3, (2, 2), any).unwrap();
    assert_eq!((lo, hi), (1, 1));
    assert_eq!(arrange_destinations(0, 0, lo, hi), (false, true), "none left yet, the last must leave");
    assert_eq!(arrange_destinations(1, 1, lo, hi), (true, false), "one left already, the rest stay");
    // No split fits.
    assert_eq!(away_bounds(2, (3, 3), any), None);
    assert_eq!(decision_kind(act::NEXT_ON_TOP), kind::ARRANGE);
}

#[test]
fn order_occurrence_renumbers_over_the_unplaced() {
    let refs = [7u16, 7, 7, 9];
    assert_eq!(order_occurrences(&refs, &[0, 1, 2, 3]), [0, 1, 2, 0]);
    // the first of source 7 is placed: the other two are 0 and 1 now, not 1 and 2
    assert_eq!(order_occurrences(&refs, &[1, 2, 3]), [0, 1, 0]);
    // the middle one is placed: the rest count among themselves
    assert_eq!(order_occurrences(&refs, &[0, 2, 3]), [0, 1, 0]);
    assert_eq!(order_occurrences(&refs, &[2, 3]), [0, 0]);
}

/// CR 603.3b, 603.2: three instances of one printed ability of one source (one per creature that died in one event),
/// listed by the engine in event order with refs 0x30, 0x10, 0x20: the lowest ref is index 0 whatever the list order,
/// and equal refs keep event order. A source's other ability (place 2) follows both.
#[test]
fn order_instances_by_event_object_ref() {
    let refs = [7u16, 7, 7, 7];
    let left = order_by_event_ref(&[1, 1, 1, 2], &[0x30, 0x10, 0x20, 0x05]);
    assert_eq!(left, [1, 2, 0, 3]);
    let occ = order_occurrences(&refs, &left);
    // index by trigger: trigger 1 (ref 0x10) is 0, trigger 2 is 1, trigger 0 is 2, the other ability 3
    let mut by_trigger = [0u16; 4];
    for (k, &i) in left.iter().enumerate() {
        by_trigger[i as usize] = occ[k];
    }
    assert_eq!(by_trigger, [2, 0, 1, 3]);
    assert_eq!(order_by_event_ref(&[1, 1], &[0x20, 0x20]), [0, 1]);
    // The seat the event names sorts before the object's ref: seat 0 (key byte 1) first, though listed second.
    assert_eq!(order_by_event_ref(&[1, 1], &[event_key(2, 0), event_key(1, 0)]), [1, 0]);
}

/// CR 509.1c: attacker 10 must be blocked if able, 11 may be: blocking 11 with the only blocker leaves the requirement
/// unmet, with one more blocker it does not. An attacker with menace (702.111b) takes two.
#[test]
fn a_block_is_listed_only_if_the_requirements_can_still_be_met() {
    let obeyed = |b: &[(u8, u8)]| u32::from(b.iter().any(|p| p.1 == 10));
    let reach = |allowed: &[(u8, u8)], chosen: &[(u8, u8)], limits: &[(u8, u32, u32)]| blocks_reach(allowed, chosen, limits, &[], &obeyed, 1, &mut 100);
    let one = [(1, 10), (1, 11)];
    assert_eq!([reach(&one, &[], &[]), reach(&one, &[(1, 11)], &[]), reach(&one, &[(1, 10)], &[])], [Some(true), Some(false), Some(true)]);
    let two = [(1, 10), (1, 11), (2, 10), (2, 11)];
    assert_eq!(reach(&two, &[(1, 11)], &[]), Some(true));
    let menace = [(10, 2, u32::MAX)];
    assert_eq!([reach(&two, &[(1, 10)], &menace), reach(&two, &[(1, 11)], &menace)], [Some(true), Some(false)]);
    assert_eq!(blocks_reach(&two, &[(1, 11)], &[], &[], &obeyed, 1, &mut 0), None);
    // A blocker with capacity 2 (CR 509.1b) can block 11 and still satisfy a requirement on 10, but once it blocks
    // two other attackers it can no longer reach 10.
    let caps = [(1u8, 2u32)];
    let three = [(1, 10), (1, 11), (1, 12)];
    assert_eq!(blocks_reach(&three, &[(1, 11)], &[], &caps, &obeyed, 1, &mut 100), Some(true));
    assert_eq!(blocks_reach(&three, &[(1, 11), (1, 12)], &[], &caps, &obeyed, 1, &mut 100), Some(false));
}

/// CR 603.3b, 113.2c: one source's triggers are numbered as printed, a keyword's at its keyword (702.74a, 702.157a).
#[test]
fn a_triggers_place_is_the_line_that_prints_it() {
    let evoked = "Flash\nWhen this creature enters, exile a card.\nEvoke\u{2014}Discard a card.";
    assert_eq!(printed_line(evoked, "When Alpha enters, if its evoke cost was paid, its controller sacrifices it."), 2);
    assert_eq!(printed_line(evoked, "When Alpha enters, exile a card."), 1);
    let squad = "Squad {2} (When this creature enters, create that many tokens.)\nOath \u{2014} When this creature enters, draw a card.";
    assert_eq!(printed_line(squad, "Squad: When this creature enters, if its squad cost was paid, create tokens."), 0);
    assert_eq!(printed_line(squad, "Oath \u{2014} When this creature enters, draw a card."), 1);
    let two = "Whenever this creature attacks, draw a card.\nWhenever this creature blocks, gain 1 life.";
    assert_eq!([printed_line(two, "Whenever Alpha blocks, you gain 1 life."), printed_line(two, "Whenever Alpha attacks, draw.")], [1, 0]);
}

#[test]
fn observed_shuffle_is_an_r_line_and_relabels_the_library() {
    // The library before the answer, top first, by ref; a search took 17, then the engine shuffled.
    let line = observed_shuffle(7, 3, 1, &[16, 17, 18, 19], &[19, 16, 18]).unwrap();
    // gaussian's format (`canon_chance.rs` `r_line`): the old position of each new card, then the old refs.
    assert_eq!(line, "R\t7\t3\t1\t3\t2,0,1\t16,18,19");
    assert_eq!(observed_shuffle(7, 3, 0, &[], &[]).unwrap(), "R\t7\t3\t0\t0\t");
    // Cards shuffled in from elsewhere stand above the ones the library held (CR 701.24b).
    assert_eq!(shuffled_cards(&[16, 17], &[17, 20, 5]).unwrap(), [5, 20, 17]);
    assert_eq!(observed_shuffle(7, 3, 1, &[16, 17], &[17, 20, 5]).unwrap(), "R\t7\t3\t1\t3\t2,1,0\t5,20,17");
    // A card with no ref, or a ref twice, cannot be named.
    assert_eq!(observed_shuffle(7, 3, 1, &[16, 17], &[17, canon::REF_NONE]), None);
    assert_eq!(observed_shuffle(7, 3, 1, &[16, 17], &[17, 17]), None);
    // After the shuffle the card at each position carries the ref of the card that stood there before.
    let mut refs: RefMap<u32> = RefMap::default();
    for (id, r) in [(10, 16), (12, 18), (13, 19)] {
        refs.deal(id, r);
    }
    refs.relabel(&[13, 10, 12], &[16, 18, 19]);
    assert_eq!([refs.get(13), refs.get(10), refs.get(12)], [Some(16), Some(18), Some(19)]);
    refs.follow(|id| (id == 13).then_some(14));
    assert_eq!(refs.get(14), Some(16), "a followed card keeps its new ref");
    // The session writes the line as side data: no digest change.
    let mut s = Session::new(PolicyName::Fixed, 7, 42, 2, false);
    s.side(&line);
    let (text, roll) = s.finish(0, 1);
    assert!(text.starts_with(&format!("{line}\n")));
    assert_eq!(roll, Session::new(PolicyName::Fixed, 7, 42, 2, false).finish(0, 1).1);
}

/// gaussian's hybrid and Phyrexian split (`gx-core` `cast/flex.rs`): each symbol in printed order takes its first
/// way that some completion of the cast pays; a Phyrexian symbol's life way needs 2 life per symbol.
#[test]
fn flex_split_takes_each_symbols_first_payable_way() {
    // A hybrid symbol is ordered as printed: {G/U}, not {U/G}.
    assert_eq!(Flex::hybrid(U, G), Flex::Hybrid(G, U));
    assert_eq!(Flex::hybrid(W, U), Flex::Hybrid(W, U));
    assert_eq!(Flex::hybrid(R, W), Flex::Hybrid(R, W));
    let none = Owed { colored: [0; 5], colorless: 0, generic: 0 };
    let island_forest = [src(0x10, &[U]), src(0x11, &[G])];
    // {G/U}{G/U} with one Forest and one Island: the first takes G, the second U.
    let (o, life) = flex_split(&none, &[Flex::hybrid(G, U); 2], &island_forest, 20).unwrap();
    assert_eq!((o.colored, life), ([0, 1, 0, 0, 1], 0));
    // Islands only: both take U.
    let islands = [src(0x10, &[U]), src(0x12, &[U])];
    assert_eq!(flex_split(&none, &[Flex::hybrid(G, U); 2], &islands, 20).unwrap().0.colored, [0, 2, 0, 0, 0]);
    // {G/P}: green when a source makes it, else 2 life, else nothing pays.
    assert_eq!(flex_split(&none, &[Flex::Phyrexian(G)], &island_forest, 20).unwrap(), (Owed { colored: [0, 0, 0, 0, 1], ..none }, 0));
    assert_eq!(flex_split(&none, &[Flex::Phyrexian(G)], &islands, 20).unwrap(), (none, 2));
    assert_eq!(flex_split(&none, &[Flex::Phyrexian(G)], &islands, 1), None);
    // {2/W}: white first, else two generic.
    let plains = [src(0x10, &[W])];
    assert_eq!(flex_split(&none, &[Flex::Two(W)], &plains, 20).unwrap().0.colored, [1, 0, 0, 0, 0]);
    let mountains = [src(0x10, &[R]), src(0x13, &[R])];
    assert_eq!(flex_split(&none, &[Flex::Two(W)], &mountains, 20).unwrap().0.generic, 2);
    // The base cost is paid as well: {1}{G/U} with one Island cannot be paid.
    let one = Owed { generic: 1, ..none };
    assert_eq!(flex_split(&one, &[Flex::hybrid(G, U)], &islands[..1], 20), None);
}

/// A multi-mana source is not spent last (`canon.rs` grain rule 2): a {1} cost with a two-mana rock at the lower
/// ref and a land takes the rock alone, as gaussian's planner does, and the surplus stays in the pool.
#[test]
fn payment_does_not_spend_multi_mana_sources_last() {
    let c = |source| PaySource { source, produces: COLORLESS, opt: true, creature: false };
    // The rock's two units (the second past every permanent's ref, as the glue gives it) and a land.
    let sources = [c(0x10), c(0xE001), c(0x11)];
    let owed = Owed { generic: 1, ..Owed::default() };
    assert_eq!(plan_payment(&owed, &sources), Some(vec![(0, None)]));
}

/// A cost with two hybrid symbols is split once: step by step, the sources tapped are the ones the whole-cost
/// split pays with (CR 107.4e), and the engine's remaining cost after each tap gives the same ones.
#[test]
fn hybrid_cost_is_split_once() {
    let none = Owed::default();
    let (b, r) = (2, R);
    let lands = [src(16, &[b]), src(17, &[r]), src(18, &[b])];
    let pips = [Flex::hybrid(b, r); 2];
    let (owed, life) = flex_split(&none, &pips, &lands, 20).unwrap();
    assert_eq!((owed.colored, life), ([0, 0, 2, 0, 0], 0));
    assert_eq!(plan_payment(&owed, &lands), Some(vec![(0, Some(b)), (2, Some(b))]));
    // After the first tap the engine's remaining cost is one hybrid and the lands left are 17 and 18.
    let (rest, _) = flex_split(&none, &pips[..1], &lands[1..], 20).unwrap();
    assert_eq!(plan_payment(&rest, &lands[1..]), Some(vec![(1, Some(b))]));
}

/// Every source pays as though its mana were of another kind where a static ability says so (CR 609.4b).
#[test]
fn spend_as_any_type_widens_every_source() {
    let forests = [src(10, &[G]), src(11, &[G])];
    // {B}{G}: no black source.
    let owed = Owed { colored: [0, 0, 1, 0, 1], ..Owed::default() };
    assert_eq!(plan_payment(&owed, &forests), None);
    let mut any = forests;
    widen(&mut any, Some(true));
    assert_eq!(plan_payment(&owed, &any), Some(vec![(0, Some(2)), (1, Some(G))]).map(|mut v| {
        // The lowest ref pays the first symbol it can: black.
        v.sort();
        v
    }));
    // Any type pays `{C}` too; any colour does not.
    let c = Owed { colorless: 1, ..Owed::default() };
    assert_eq!(plan_payment(&c, &forests), None);
    let mut col = forests;
    widen(&mut col, Some(false));
    assert_eq!(plan_payment(&c, &col), None);
    assert!(plan_payment(&owed, &col).is_some());
    let mut ty = forests;
    widen(&mut ty, Some(true));
    assert!(plan_payment(&c, &ty).is_some());
    // No static ability: nothing changes; a source that makes nothing stays so.
    let mut same = forests;
    widen(&mut same, None);
    assert_eq!(same, forests);
    let mut nothing = [PaySource { produces: 0, ..src(12, &[]) }];
    widen(&mut nothing, Some(true));
    assert_eq!(nothing[0].produces, 0);
}

/// The ways the flex symbols take, for the answer to partner B's question which Phyrexian symbols to pay with life.
#[test]
fn flex_split_ways_names_the_symbols_paid_with_life() {
    let none = Owed::default();
    let swamps = [src(10, &[2]), src(11, &[2])];
    // {B/P}{B/P}{B/P} with two Swamps: the first two take black, the third life.
    let (o, life, ways) = flex_split_ways(&none, &[Flex::Phyrexian(2); 3], &swamps, 20).unwrap();
    assert_eq!((o.colored, life, ways), ([0, 0, 2, 0, 0], 2, vec![0, 0, 1]));
    // No black source: every symbol takes life; too little life pays nothing.
    let (_, life, ways) = flex_split_ways(&none, &[Flex::Phyrexian(2); 2], &[src(10, &[G])], 20).unwrap();
    assert_eq!((life, ways), (4, vec![1, 1]));
    assert_eq!(flex_split_ways(&none, &[Flex::Phyrexian(2); 2], &[src(10, &[G])], 3), None);
}

/// A counted yield names what it counts and whose permanents (CR 106.1): "you control" or "on the battlefield".
#[test]
fn counted_yield_nouns() {
    assert_eq!(counted_noun("creature you control."), Some(("creature", true)));
    assert_eq!(counted_noun("Elf on the battlefield."), Some(("Elf", false)));
    assert_eq!(counted_noun("Elf you control and its friends"), Some(("Elf", true)));
    assert_eq!(counted_noun("creature with flying you control"), None);
    assert_eq!(counted_noun("card in your hand"), None);
    assert_eq!(counted_noun("creature you control with defender."), None);
}

/// The card an activation cost takes (CR 602.2b), by the ability's place among those that are no mana abilities.
#[test]
fn a_cost_names_the_card_it_takes() {
    let land = "This land enters tapped.\n{T}: Add {B}.\n{1}{B}, {T}, Exile a creature card from your graveyard: Create a token.";
    let cost_card = |text, ordinal| cost_cards(text, ordinal).map(|c| c.0);
    assert_eq!(cost_cards("{4}{B}, Exile another creature card from your graveyard: Return this.", 0), Some((CostCard::GraveyardCreature, 1, true)));
    assert_eq!(cost_cards("{B}, Exile three creature cards from your graveyard: Draw a card.", 0), Some((CostCard::GraveyardCreature, 3, false)));
    assert_eq!(cost_card(land, 0), Some(CostCard::GraveyardCreature));
    assert_eq!(cost_card(land, 1), None);
    assert_eq!(cost_card("{2}, {T}, Discard a card at random: Regenerate target creature.", 0), Some(CostCard::Hand));
    assert_eq!(cost_card("{1}: Draw a card.\n{T}, Exile a card from your graveyard: Scry 1.", 1), Some(CostCard::Graveyard));
    assert_eq!(cost_card("{T}: Draw a card, then discard a card.", 0), None);
    assert_eq!(cost_card("{G}, Discard a creature card: Seven Goats gain 9 life.", 0), Some(CostCard::HandCreature));
    assert_eq!(cost_life("{T}: Add {B}.\n{B}, Pay 7 life: Seven Goats untap.", 0), Some(7));
    // A station line is the first ability of its text (CR 702.184a).
    let station = "{T}: Add {B}.\nStation (Tap another Goat you control: Put charge counters on this.)\n9+ | {B}, Pay 2 life: Draw a card.";
    assert_eq!([cost_life(station, 0), cost_life(station, 1)], [None, Some(2)]);
    assert!(taps_untapped("Tap seven untapped Goats you control: Add {U}{R}."));
    assert!(!taps_untapped("Sacrifice seven Goats: Untap five Goats."));
    assert_eq!(cost_life("{B}: You may pay 7 life. If you do, seven Goats untap.", 0), None);
    assert_eq!(cost_cards("{1}{B}, Exile an instant or sorcery card from your graveyard: Return this card from your graveyard to the battlefield.", 0), Some((CostCard::GraveyardInstantOrSorcery, 1, false)));
    assert_eq!(cast_cost_cards("As an additional cost to cast this spell, discard a card.\nTarget player draws two cards."), Some((CostCard::Hand, 1, true)));
    assert_eq!(cast_cost_cards("As an additional cost to cast this spell, discard two cards.\nDraw three cards."), Some((CostCard::Hand, 2, true)));
    assert_eq!(cast_cost_cards("As an additional cost to cast this spell, discard a creature card.\nDraw two cards."), Some((CostCard::HandCreature, 1, true)));
    for optional in [
        "As an additional cost to cast this spell, discard a card or pay {2}.",
        "As an additional cost to cast this spell, sacrifice a creature or discard a card.",
        "As an additional cost to cast this spell, you may discard a card.",
        "Squad {1}, discard a card. (As an additional cost to cast this spell, you may pay its squad cost any number of times.)",
    ] {
        assert_eq!(cast_cost_cards(optional), None, "{optional}");
    }
}

/// A yield is read off the text only where one amount is printed (CR 106.1).
#[test]
fn a_printed_yield_is_one_line_of_symbols() {
    let red = color_bit(3);
    assert_eq!(printed_yield("{T}, Exile a card from your graveyard: Add {R}. When you do, it deals 1 damage."), Some(vec![red]));
    assert_eq!(printed_yield("{T}: Add {C}{C}."), Some(vec![COLORLESS; 2]));
    for none in [
        "{T}: Add {G}. If you control a big creature, add {G}{G} instead.",
        "{T}: Add {G} for each creature you control.",
        "{T}: Add {U} or {R}.",
        "{T}: Add two mana in any combination of colors.",
        "{T}: Add {C}.\n{1}, {T}: Add {U}{R}.",
    ] {
        assert_eq!(printed_yield(none), None, "{none}");
    }
}

/// Mana whose colours are picked one by one is read with the colours each unit may take (CR 106.1b, 605.3b).
#[test]
fn a_combined_yield_is_read_off_the_ability() {
    let (wu, rg) = (color_bit(W) | color_bit(U), color_bit(R) | color_bit(G));
    assert_eq!(combined_yield("{W/U}, {T}: Add {W}{W}, {W}{U}, or {U}{U}."), Some(vec![wu; 2]));
    assert_eq!(combined_yield("{5}, {T}: Add five mana in any combination of colors"), Some(vec![0b1_1111; 5]));
    assert_eq!(combined_yield("{T}, Sacrifice a Forest: Add three mana in any combination of {R} and/or {G}."), Some(vec![rg; 3]));
    let three = color_bit(U) | color_bit(2) | color_bit(R);
    assert_eq!(combined_yield("{T}: Add 2 mana in any combination of {U}, {B}, and/or {R}."), Some(vec![three; 2]));
    for none in ["{1}, {T}: Add {W}{U}.", "{T}: Add {W}, {U}, or {B}.", "{T}: Add {W} or {U}.", "{T}: Add X mana in any combination of colors, where X is 2."] {
        assert_eq!(combined_yield(none), None, "{none}");
    }
}

/// A two-colour filter land (`{W/U}, {T}`) is a costed source for each half of its symbol (CR 107.4e), taps once, and
/// makes the pair the payment needs, the first printed where any does.
#[test]
fn a_two_colour_filter_land_makes_the_pair_the_cost_needs() {
    let wu = color_bit(W) | color_bit(U);
    let half = |c: usize| CostedSource { cost: Owed { colored: std::array::from_fn(|i| u8::from(i == c)), ..Owed::default() }, ..costed(0x15, 0, &[wu; 2]) };
    let (filter, owed) = ([half(W), half(U)], |w, u| Owed { colored: [w, u, 0, 0, 0], ..Owed::default() });
    for (w, u, makes) in [(2, 0, [0, 0]), (1, 1, [0, 1]), (0, 2, [1, 1]), (1, 0, [0, 0]), (0, 1, [0, 1])] {
        for pays in [W, U] {
            assert_eq!(costed_taps(owed(w, u), &filter, &[src(0x10, &[pays])]).is_some(), true, "{w}{u}");
        }
        assert_eq!(spread_units(&[color_bit(W), color_bit(U)], 2, &[0; 6], &[], &|s| plan_payment(&owed(w, u), s)), makes);
    }
    // Two lands pay a cost of two before one creature that makes both.
    let (elf, big) = (PaySource { creature: true, ..src(0x10, &[G]) }, costed(0x15, 2, &[color_bit(W); 3]));
    let both = [elf, PaySource { source: EXTRA_REF, ..elf }, src(0x11, &[G]), src(0x12, &[G])];
    assert_eq!(costed_taps(owed(3, 0), &[big], &both), Some(vec![(0x11, false), (0x12, false), (0x15, true)]));
    // No other colour pays for it, and it does not tap twice.
    assert_eq!(costed_taps(owed(1, 0), &filter, &[src(0x10, &[R])]), None);
    assert_eq!(costed_taps(owed(2, 1), &filter, &[src(0x10, &[W])]), None);
}

/// A spell whose text ties `X` to a target's mana value takes the mana values of its candidate targets (CR 601.2b-c).
#[test]
fn x_fixed_by_the_target() {
    let text = "Counter target spell with mana value X.";
    assert_eq!(fixed_x_values(text, &[4, 4, 1]), Some(vec![4, 1]));
    assert_eq!(fixed_x_values(text, &[]), None);
    // X names a mana value of each permanent, not of a target: no fixing.
    assert_eq!(fixed_x_values("{X}: Destroy each permanent with mana value X.", &[3]), None);
    assert_eq!(fixed_x_values("Exile target permanent with mana value X or less.", &[3]), None);
    assert_eq!(fixed_x_values("Draw X cards.", &[4]), None);
    // Two Islands pay {X}{U} for X = 1 and not for X = 4.
    let islands = [src(10, &[U]), src(11, &[U])];
    assert!(plan_payment(&Owed { colored: [0, 1, 0, 0, 0], generic: 1, ..Owed::default() }, &islands).is_some());
    assert!(plan_payment(&Owed { colored: [0, 1, 0, 0, 0], generic: 4, ..Owed::default() }, &islands).is_none());
}

/// A filter ("{1}, {T}: Add one mana of any color") is one unit of any colour paid for by another source: it adds
/// the mana it spends to what is owed (CR 605.1a).
#[test]
fn filter_source_adds_its_cost_to_what_is_owed() {
    let (b, g) = (2, G);
    let islands = [src(10, &[U]), src(11, &[U])];
    let filter = src(12, &[W, U, b, R, g]);
    // {1}{G} with two Islands cannot be paid without the filter, and with it as {1}{G} plus the filter's {1}.
    let cost = Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() };
    assert!(plan_payment(&cost, &islands).is_none());
    let mut with = islands.to_vec();
    with.push(filter);
    let paid = Owed { generic: cost.generic + 1, ..cost };
    assert_eq!(plan_payment(&paid, &with).map(|p| p.len()), Some(3));
    // One Island and the filter pay {G} (the Island pays the filter's {1}) but not {1}{G}.
    let one = [islands[0], filter];
    assert!(plan_payment(&Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() }, &one).is_some());
    assert!(plan_payment(&Owed { colored: [0, 0, 0, 0, 1], generic: 2, ..Owed::default() }, &one).is_none());
}

/// A kicked cast is its own option: the plain cast's code with `FLAG_KICKED` (`canon.rs`, flags bit 4).
#[test]
fn kicked_cast_record_carries_the_kicked_flag() {
    let plain = OptRec { kind: act::CAST, source: 0x15, owner: Some(0), ..OptRec::default() };
    let kicked = OptRec { kicked: true, ..plain };
    assert_eq!(kicked.encode(), plain.encode() | u64::from(canon::FLAG_KICKED));
    assert_eq!(OptRec::decode(kicked.encode()), kicked);
    assert_eq!(OptRec::decode(plain.encode()), plain);
}

/// The glue's copy of the contract's creature-type list is the golden file's, and a name is found by its
/// letters and digits.
#[test]
fn creature_type_list_matches_the_golden_file() {
    let golden = include_str!("../parity/golden/creature_types.tsv").trim_end_matches('\n').replace('\t', "|");
    assert_eq!(CREATURE_TYPES, golden);
    assert_eq!(creature_type_rank("Advisor"), Some(0));
    assert_eq!(creature_type_rank("AssemblyWorker"), creature_type_rank("Assembly-Worker"));
    assert!(creature_type_rank("AssemblyWorker").is_some());
    assert_eq!(creature_type_rank("TimeLord"), creature_type_rank("Time Lord"));
    assert_eq!(creature_type_rank("Zubera"), Some(CREATURE_TYPES.split('|').count() as u16 - 1));
    assert_eq!(creature_type_rank("Nonesuch"), None);
}

/// Menace / minimum-blocker filtering (CR 702.111b): an unblocked attacker whose remaining available blockers
/// cannot reach its minimum is withheld, and an attacker already blocked below its minimum (owed menace) must
/// receive the next blocker before any other attacker is offered.
#[test]
fn block_pairs_enforce_menace_minimums() {
    let limits = [(10u16, 2u32, u32::MAX), (20, 1, u32::MAX)];
    // Two blockers (1, 2) can block both menace attacker 10 and normal attacker 20.
    let allowed = [(1u16, 10u16), (1, 20), (2, 10), (2, 20)];
    // Initially all 4 pairs are legal.
    assert_eq!(filter_block_pairs(&allowed, &[], &limits, &[]), allowed);
    // After blocker 1 blocks normal attacker 20, only blocker 2 remains: menace attacker 10 cannot reach 2.
    assert_eq!(filter_block_pairs(&allowed, &[(1, 20)], &limits, &[]), vec![(2, 20)]);
    // After blocker 1 blocks menace attacker 10, attacker 10 is owed a second blocker: only (2, 10) is offered.
    assert_eq!(filter_block_pairs(&allowed, &[(1, 10)], &limits, &[]), vec![(2, 10)]);
    // Once attacker 10 has 2 blockers (with a 3rd blocker free), normal pairs reopen.
    let allowed3 = [(1, 10), (2, 10), (3, 10), (3, 20)];
    assert_eq!(filter_block_pairs(&allowed3, &[(1, 10), (2, 10)], &limits, &[]), vec![(3, 10), (3, 20)]);
}

/// Blocker capacities above 1 (CR 509.1b): a blocker with capacity 2 stays open for a second distinct attacker
/// and keeps a menace attacker's minimum reachable alongside another blocker; it cannot block the same attacker
/// twice, cannot block a third attacker, and alone still cannot satisfy menace.
#[test]
fn block_pairs_honor_blocker_capacities() {
    let limits = [(10u16, 2u32, u32::MAX), (20, 1, u32::MAX), (30, 1, u32::MAX)];
    let caps = [(1u16, 2u32)];
    let allowed = [(1u16, 10u16), (1, 20), (1, 30), (2, 10), (2, 20), (2, 30)];
    // After blocker 1 (cap 2) blocks 20, it may still block 10 or 30 (not 20 again), and menace 10 stays reachable.
    assert_eq!(
        filter_block_pairs(&allowed, &[(1, 20)], &limits, &caps),
        vec![(1, 10), (1, 30), (2, 10), (2, 20), (2, 30)]
    );
    // Still says no: once blocker 1 blocks 20 and 30 (at capacity 2), blocker 1 is closed and menace 10 is unreachable.
    assert_eq!(filter_block_pairs(&allowed, &[(1, 20), (1, 30)], &limits, &caps), vec![(2, 20), (2, 30)]);
    // Still says no: a lone capacity-2 blocker cannot satisfy menace (min 2 distinct blockers) by itself.
    assert_eq!(filter_block_pairs(&[(1u16, 10u16), (1, 20)], &[], &limits, &caps), vec![(1, 20)]);
    // Still says no: a capacity-1 blocker (absent from `capacities`) stays closed after one block.
    assert_eq!(filter_block_pairs(&allowed, &[(2, 20)], &limits, &caps), vec![(1, 20), (1, 30)]);
}

/// Two-colour mana choices ("add {R} or {G}") map to `MODE(0), MODE(1)` (`Effect::ChooseOne`, CR 608.2d),
/// while five-colour or restricted-from-five choices keep WUBRG ordinals (CR 105.1).
#[test]
fn color_choice_modes_collapses_two_color_add() {
    assert_eq!(color_choice_modes(&[3, 4]), vec![0, 1]);
    assert_eq!(color_choice_modes(&[0, 1, 2, 3, 4]), vec![0, 1, 2, 3, 4]);
    assert_eq!(color_choice_modes(&[1, 2, 3, 4]), vec![1, 2, 3, 4]);
}

/// Modal spell casts during resolution (CR 608.2g, 700.2a) carry `CAST` purpose, while modal triggers carry `ORDER`.
#[test]
fn modal_purpose_distinguishes_resolution_spells_from_triggers() {
    assert_eq!(modal_purpose_act(true, false), act::CAST);
    assert_eq!(modal_purpose_act(false, true), act::CAST);
    assert_eq!(modal_purpose_act(false, false), act::ORDER);
}

/// Optional two-way resolution cost phrasing ("you may X or Y. If you do, ...") matches only cost pairs.
#[test]
fn optional_or_cost_matcher_is_narrow() {
    assert!(is_optional_or_cost(
        "Whenever this creature attacks, you may sacrifice an artifact or discard a card. If you do, draw a card."
    ));
    assert!(is_optional_or_cost(
        "When this creature enters, you may discard a card or sacrifice an artifact. If you do, put a +1/+1 counter on it."
    ));
    assert!(is_optional_or_cost(
        "You may sacrifice an artifact or discard a card. If you do, draw two cards."
    ));
    assert!(is_optional_or_cost(
        "You may discard a card or sacrifice a land. If you do, draw two cards."
    ));
    assert!(!is_optional_or_cost("Whenever a land enters, add {R} or {G}."));
    assert!(!is_optional_or_cost("Target player sacrifices a creature unless they pay {2}."));
    assert!(!is_optional_or_cost("You may draw a card or gain 2 life."));
    // Single-object compound type filters ("an artifact or creature") are one pick list, not an either-or cost.
    assert!(!is_optional_or_cost(
        "When this creature enters, you may sacrifice an artifact or creature. If you do, draw a card."
    ));
    assert!(!is_optional_or_cost(
        "You may discard a creature or land card. If you do, draw two cards."
    ));
    assert!(!is_optional_or_cost(
        "You may tap an untapped artifact or creature you control. If you do, draw a card."
    ));
}

/// Optional either-or resolution cost records follow `spell-pay-as-mode` (`MODE x=0` pays, `MODE x=1` declines)
/// for resolving spells (CR 118.12, 608.2d; `decisions.tsv`) and `trigger-cost-pay` (`YES` / `NO`) for abilities.
#[test]
fn optional_or_cost_recs_distinguishes_spells_from_abilities() {
    let spell = canonicalize(&optional_or_cost_recs(true));
    assert_eq!(spell.codes, vec![0x9100_0000_0000_0000, 0x9100_0000_0000_0100]);
    assert_eq!(canon::options_hash(&spell.codes), 0x3b83_7bf5_1a6d_8bda);
    assert_eq!(spell.origin, vec![0, 1]);

    let ability = canonicalize(&optional_or_cost_recs(false));
    assert_eq!(ability.codes, vec![0xa000_0000_0000_0000, 0xa100_0000_0000_0000]);
    assert_eq!(canon::options_hash(&ability.codes), 0x65aa_243c_8024_86f2);
    assert_eq!(ability.origin, vec![0, 1]);
}

#[test]
fn take_backs_trip_past_the_cap_in_one_turn() {
    let mut t = TakeBacks::default();
    assert!(!t.over(5, false), "a first declaration is no take-back");
    for _ in 0..MAX_ATTACK_TAKE_BACKS {
        assert!(!t.over(5, true), "up to the cap the declaration is asked again");
    }
    assert!(t.over(5, true), "one more take-back in the same turn ends the game");
}

#[test]
fn take_backs_count_afresh_each_turn() {
    let mut t = TakeBacks::default();
    for _ in 0..MAX_ATTACK_TAKE_BACKS {
        assert!(!t.over(7, true));
    }
    assert!(!t.over(8, true), "a new turn starts the count again");
    assert!(!t.over(8, false), "a declaration not taken back adds nothing");
    for _ in 1..MAX_ATTACK_TAKE_BACKS {
        assert!(!t.over(8, true));
    }
    assert!(t.over(8, true));
}

#[test]
fn turn_decisions_trip_past_the_cap_and_reset_each_turn() {
    let mut t = TurnDecisions::default();
    for _ in 0..MAX_TURN_DECISIONS {
        assert!(!t.over(3));
    }
    assert!(t.over(3), "one decision past the cap ends the game");
    assert!(!t.over(4), "a new turn starts the count again");
}

#[test]
fn special_actions_encode_by_ordinal_and_map_back() {
    use canon::special;
    let r = dealt_ref(0, 4);
    let mk = |ord: u16| OptRec { ability: ord, ..rec(act::SPECIAL, r, 0, Some(0)) };
    let (up, plot, foretell) = (mk(special::TURN_UP), mk(special::PLOT), mk(special::FORETELL));
    let pass = OptRec::new(act::PASS);
    // The three actions of one object differ only in `x` (the ordinal), and each is the code the contract packs.
    assert_eq!(up.encode(), pack(act::SPECIAL, r, 0, special::TURN_UP, owner_flag(Some(0))));
    assert_eq!(plot.encode(), pack(act::SPECIAL, r, 0, special::PLOT, owner_flag(Some(0))));
    assert_eq!(foretell.encode(), pack(act::SPECIAL, r, 0, special::FORETELL, owner_flag(Some(0))));
    let recs = [foretell, up, pass, plot];
    let c = canonicalize(&recs);
    assert!(c.codes.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(c.origin, [2, 1, 3, 0]); // pass, then turn up, plot, foretell by ascending ordinal
    assert_eq!(records_of(&c.codes), [pass, up, plot, foretell]);
    for r in [up, plot, foretell] {
        assert_eq!(OptRec::decode(r.encode()), r);
    }
    // No target or mode is asked while one is taken, so its decisions carry no purpose (grain rule 10).
    assert_eq!(purpose_of(act::SPECIAL, 9, Some(1)), 0);
}

/// Madness may-cast gating (CR 702.35a-b, 601.2f-h, 608.2g): when a discarded madness stand-in's cost has no
/// payable plan, the glue declines silently without posing a decision or counting an elision; when payable,
/// it poses `YES` / `NO` (`kind::CHOOSE`).
#[test]
fn madness_may_cast_gates_on_payable_plan() {
    let at = At { turn: 4, step: STEP_OTHER, active: 0, stack_empty: false };
    let madness_1r = Owed { colored: [0, 0, 0, 1, 0], generic: 1, ..Owed::default() };

    // All lands tapped, empty pool: madness {1}{R} has no payable plan and must not surface a decision.
    let mut s = Session::new(PolicyName::Fixed, 1, 42, 2, false);
    let payable = has_payable_plan(&madness_1r, &[], &[], &[], 20);
    assert!(!payable, "madness {{1}}{{R}} with empty board and pool is unpayable");
    assert!(!decide_madness_may(&mut s, 0, 0, payable, &at));
    assert_eq!((s.k, s.elided), (0, 0), "unpayable madness must not pose or elide a decision");
    assert!(s.lines.is_empty());

    // Short by one mana (1 red land) or wrong colours (2 green lands): still unpayable, no decision.
    assert!(!has_payable_plan(&madness_1r, &[], &[src(0x10, &[R])], &[], 20));
    assert!(!has_payable_plan(&madness_1r, &[], &[src(0x10, &[G]), src(0x11, &[G])], &[], 20));

    // Two untapped red lands: payable, poses YES / NO (1 decision, 1 D line).
    let two_red = [src(0x10, &[R]), src(0x11, &[R])];
    let payable = has_payable_plan(&madness_1r, &[], &two_red, &[], 20);
    assert!(payable, "two untapped red lands pay madness {{1}}{{R}}");
    assert!(decide_madness_may(&mut s, 0, 0, payable, &at));
    assert_eq!((s.k, s.elided), (1, 0));
    assert_eq!(s.lines.lines().count(), 1);
    assert!(s.lines.starts_with(&format!("D\t1\t0\t0\t{}\t", kind::CHOOSE)));

    // One red land plus a mana creature, floating colourless mana, or two blue lands plus a filter: all payable.
    assert!(has_payable_plan(&madness_1r, &[], &[src(0x10, &[R]), creature_src(0x12, &[G])], &[], 20));
    assert!(has_payable_plan(
        &madness_1r,
        &[],
        &[src(0x10, &[R]), PaySource { source: POOL_REF, produces: COLORLESS, opt: false, creature: false }],
        &[],
        20,
    ));
    let filter = costed(0x15, 1, &[0b1_1111]);
    assert!(has_payable_plan(&madness_1r, &[], &[src(0x10, &[U]), src(0x11, &[U])], std::slice::from_ref(&filter), 20));
    // Lone filter with no other mana source cannot pay its own activation plus madness {1}{R}.
    assert!(!has_payable_plan(&madness_1r, &[], &[], std::slice::from_ref(&filter), 20));

    // Madness {0}: payable with no sources; taxed to {1} with no sources: unpayable.
    let zero = Owed::default();
    assert!(has_payable_plan(&zero, &[], &[], &[], 20));
    let taxed = Owed { generic: 1, ..zero };
    assert!(!has_payable_plan(&taxed, &[], &[], &[], 20));

    // Flex madness cost ({R/P}): payable with 2 life, unpayable with 1 life and no red source.
    assert!(has_payable_plan(&zero, &[Flex::Phyrexian(R)], &[], &[], 2));
    assert!(!has_payable_plan(&zero, &[Flex::Phyrexian(R)], &[], &[], 1));
}

/// Issue #5992 (CR 608.2d, 601.2): a "you may" whose subject is one known object it would move (the land on top of
/// the library, the exiled card) is gaussian's `CHOOSE` of `[PICK(object), DONE]`, purpose 0, never `YES` / `NO`;
/// `DONE` is no. The golden row is the `D` line of the standing game's decision.
#[test]
fn may_on_one_known_object_is_a_pick_list() {
    let at = At { turn: 3, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let card = dealt_ref(0, 9);
    let want = [pack(act::PICK, card, 0, 0, owner_flag(Some(0))), pack(act::DONE, 0, 0, 0, 0)];
    let mut yes = 0;
    for seed in 0..32u64 {
        let mut s = Session::new(PolicyName::Random, 0, seed, 2, false);
        let said = decide_may_object(&mut s, 0, (card, Some(0)), &at);
        assert_eq!((s.k, s.elided), (1, 0), "one decision, never elided");
        let line = format!("D\t0\t0\t0\t{}\t{:016x}\t2\t{:016x}\t", kind::CHOOSE, 0u64, canon::options_hash(&want));
        assert!(s.lines.starts_with(&line), "golden row: {}", s.lines);
        let index: usize = s.lines.trim_end().rsplit('\t').nth(1).unwrap().parse().unwrap();
        assert_eq!(said, index == 0, "PICK is yes, DONE is no");
        assert!(!s.lines.contains(&format!("{:016x}", pack(act::YES, 0, 0, 0, 0))));
        yes += usize::from(said);
    }
    assert!(0 < yes && yes < 32, "both answers are drawn: {yes}");
}

/// Issue #6601 (CR 707.5, 614.12, 733.2): a copy of a copier is asked again, without the permanent it already copied;
/// another entering object still has it. With none left nothing is asked, and the answer is no.
#[test]
fn a_copier_is_not_offered_the_permanent_it_copied_again() {
    assert_eq!(not_copied_yet(9, &[(1, 'a'), (2, 'b'), (3, 'a')], &[(9, 'a'), (8, 'b')]), vec![(2, 'b')]);
    assert_eq!(not_copied_yet(9, &[(1, 'a')], &[(9, 'a')]), vec![]);
    let at = At { turn: 3, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: true };
    let mut s = Session::new(PolicyName::Random, 0, 7, 2, false);
    assert_eq!((decide_optional_pick(&mut s, 0, 0, &[], &at), s.k), (None, 0));
}

/// Issue #6614 (CR 118.12, 608.2d): partner B's words for the payments of the standing games, in both directions. A
/// consequence of declining makes it `PAY` / `DECLINE`; a gain from paying alone is `YES` / `NO`.
#[test]
fn a_payment_is_unless_only_where_declining_costs() {
    assert_eq!(declining_costs("pay {cost} to create a token that's a copy of {subject}?", "If you don't, you create a token"), Some(true));
    assert_eq!(declining_costs("pay {cost} so that you don't blight 2?", ""), Some(true));
    assert_eq!(declining_costs("pay {cost}? {subject} can't be countered", "Declining counters nothing"), Some(true), "a ward");
    assert_eq!(declining_costs("pay {X}?", "If you do, reveal the top X cards"), Some(false));
    assert_eq!(declining_costs("pay {cost}?", "When you do, target creature you control deals damage"), Some(false));
    assert_eq!(declining_costs("pay {2}?", "If you do, put a counter on it"), Some(false), "a bare payment too");
    assert_eq!(declining_costs("remove a vitality counter from this Aura?", "If you do, you gain 1 life"), Some(false));
    assert_eq!(declining_costs("remove a counter?", "Otherwise it is destroyed"), None);
    assert_eq!(declining_costs("pay {cost}, or sacrifice {subject}?", "Echo: it came under your control"), None);
    assert_eq!(declining_costs("pay {cost} to untap {subject}?", ""), None);
}

/// Issue #4186 repro 1 (CR 608.2d, 701.21a): permanent with an enters trigger "you may sacrifice another
/// creature", one other creature in play (plus multi-candidate order and zero candidates). Poses one
/// `CHOOSE` pick list (`PICK.. ; DONE`, purpose 0), remembers the pick for partner B's follow-up
/// `ChooseCards` without posing a second decision, and skips silently with zero candidates.
#[test]
fn repro1_optional_sacrifice_one_pick_list() {
    let at = At { turn: 3, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let ally = dealt_ref(0, 4);
    let source = 100u32;
    let ally_id = 200u32;

    // One other creature in play: poses ONE `CHOOSE` with `[PICK(ally), DONE]`, purpose 0 (never YES/NO).
    let mut s = Session::new(PolicyName::Fixed, 1, 7, 2, false);
    let picked = decide_optional_pick(&mut s, 0, 0, &[(ally, Some(0))], &at);
    assert_eq!(picked, Some(0));
    let mut pending = picked.map(|_| PendingPick { seat: 0, source, card: ally_id });
    assert_eq!((s.k, s.elided), (1, 0), "single pick list must not elide or double-pose");
    let want_codes = [pack(act::PICK, ally, 0, 0, owner_flag(Some(0))), pack(act::DONE, 0, 0, 0, 0)];
    let expected_line = format!(
        "D\t1\t0\t0\t{}\t{:016x}\t2\t{:016x}\t0\t{:016x}",
        kind::CHOOSE,
        0u64,
        canon::options_hash(&want_codes),
        want_codes[0],
    );
    assert_eq!(s.lines.trim_end(), expected_line);
    // Mismatched seat or source does not consume the pending pick; matching follow-up consumes it unposed.
    assert_eq!(PendingPick::take_for(&mut pending, 1, source), None);
    assert_eq!(PendingPick::take_for(&mut pending, 0, source + 1), None);
    assert_eq!(PendingPick::take_for(&mut pending, 0, source), Some(ally_id));
    assert_eq!(pending, None);
    assert_eq!((s.k, s.elided), (1, 0), "follow-up ChooseCards consumes pick with no second decision");

    // Two candidates listed out of ref order: options sort ascending (`PICK(lo)`, `PICK(hi)`, `DONE`) and
    // return the index of `lo` in the caller's slice.
    let (lo, hi) = (dealt_ref(0, 2), dealt_ref(0, 9));
    let mut s2 = Session::new(PolicyName::Fixed, 2, 7, 2, false);
    assert_eq!(decide_optional_pick(&mut s2, 0, 0, &[(hi, Some(0)), (lo, Some(0))], &at), Some(1));
    assert_eq!((s2.k, s2.elided), (1, 0));

    // Zero other creatures in play: returns None with no decision and no elision (matches gaussian Choose::run).
    let mut s0 = Session::new(PolicyName::Fixed, 3, 7, 2, false);
    assert_eq!(decide_optional_pick(&mut s0, 0, 0, &[], &at), None);
    assert_eq!((s0.k, s0.elided), (0, 0));
    assert!(s0.lines.is_empty());
}

/// Cards looked at go back to one end of the library in the order their owner picks (CR 401.4): one `PICK` per card with
/// no `DONE`, the last card no decision.
#[test]
fn cards_put_on_one_end_of_a_library_are_ordered_one_pick_each() {
    let at = At { turn: 2, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let cards = [dealt_ref(0, 9), dealt_ref(0, 4), dealt_ref(0, 7)].map(|r| (r, Some(0)));
    let mut s = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    let order = put_in_order(&mut s, 0, &cards, &at);
    assert_eq!(order.len(), 3);
    assert_eq!((s.k, s.elided), (2, 0), "{}", s.lines);
    assert!(!s.lines.contains(&format!("{:016x}", pack(act::DONE, 0, 0, 0, 0))), "{}", s.lines);
    assert_eq!(put_in_order(&mut s, 0, &cards[..1], &at), [0]);
    assert_eq!(s.k, 2, "one card has one order");
}

/// A cost that removes a counter from one of several permanents (CR 601.2h, 602.2b) is one `PICK` per permanent
/// (a permanent once, however many kinds it holds); one permanent left is elided; one pick per counter removed.
#[test]
fn removing_counters_from_among_permanents_is_one_pick_each() {
    let at = At { turn: 2, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let (a, b) = ((dealt_ref(0, 4), Some(0)), (dealt_ref(0, 7), Some(0)));
    let mut s = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    let taken = pick_counter_pools(&mut s, 0, 0, &[(a, 1), (a, 2), (b, 1)], 1, &at);
    assert_eq!(taken.iter().sum::<u32>(), 1);
    assert_eq!((s.k, s.elided), (1, 0), "{}", s.lines);
    assert!(!s.lines.contains(&format!("{:016x}", pack(act::DONE, 0, 0, 0, 0))), "{}", s.lines);
    let mut one = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    assert_eq!(pick_counter_pools(&mut one, 0, 0, &[(a, 1), (b, 0)], 1, &at), [1, 0]);
    assert_eq!((one.k, one.elided), (0, 1));
    let mut two = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    assert_eq!(pick_counter_pools(&mut two, 0, 0, &[(a, 1), (b, 1)], 2, &at), [1, 1]);
    assert_eq!((two.k, two.elided), (1, 1));
}

/// "Put one into your hand" of two cards looked at is one `PICK`; "up to one" lists `DONE` beside them; a place that
/// takes every card left, or none, asks nothing (grain rule 3).
#[test]
fn a_place_for_some_of_the_cards_is_one_pick_each() {
    let at = At { turn: 2, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let cards = [dealt_ref(0, 4), dealt_ref(0, 7)].map(|r| (r, Some(0)));
    let done = format!("{:016x}", pack(act::DONE, 0, 0, 0, 0));
    let mut one = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    assert_eq!(pick_some(&mut one, 0, 0, &cards, 1, 1, &at).len(), 1);
    assert_eq!(one.k, 1);
    assert!(!one.lines.contains(&done), "{}", one.lines);
    let mut up_to = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    pick_some(&mut up_to, 0, 0, &cards, 0, 1, &at);
    assert_eq!(up_to.k, 1);
    assert!(up_to.lines.contains(&done), "{}", up_to.lines);
    let mut none = Session::new(PolicyName::Fixed, 1, 7, 2, true);
    assert_eq!(pick_some(&mut none, 0, 0, &cards, 2, 2, &at), [0, 1]);
    assert!(pick_some(&mut none, 0, 0, &[], 0, 1, &at).is_empty());
    assert_eq!(none.k, 0);
}

/// Issue #4186 repro 2 (CR 608.2d, 118.12): land with "sacrifice this unless you tap an untapped permanent
/// you control", one untapped permanent in play. Poses `CHOOSE` (`PICK(perm) ; DONE`, purpose 0) rather than
/// `UNLESS` (`PAY | DECLINE`); choosing `DONE` leaves `PendingPick` empty so the first request declines.
#[test]
fn repro2_unless_tap_permanent_one_pick_list() {
    let at = At { turn: 2, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: false };
    let perm = dealt_ref(0, 2);
    let want_codes = [pack(act::PICK, perm, 0, 0, owner_flag(Some(0))), pack(act::DONE, 0, 0, 0, 0)];
    let want_hash = canon::options_hash(&want_codes);

    // Fixed policy picks the permanent (index 0): one `CHOOSE` D line, purpose 0, saved for follow-up.
    let mut s = Session::new(PolicyName::Fixed, 10, 42, 2, false);
    let idx = decide_optional_pick(&mut s, 0, 0, &[(perm, Some(0))], &at);
    assert_eq!(idx, Some(0));
    let mut pending = idx.map(|_| PendingPick { seat: 0, source: 77, card: 88 });
    assert_eq!((s.k, s.elided), (1, 0));
    assert!(s.lines.starts_with(&format!("D\t10\t0\t0\t{}\t0000000000000000\t2\t{want_hash:016x}\t0\t", kind::CHOOSE)));
    assert_eq!(PendingPick::take_for(&mut pending, 0, 77), Some(88));

    // Random policy that chooses `DONE`: returns `None`, leaves `PendingPick` empty, records `DONE` as chosen.
    let done_seed = (0u64..1000)
        .find(|&seed| {
            let mut r = Session::new(PolicyName::Random, 10, seed, 2, false);
            decide_optional_pick(&mut r, 0, 0, &[(perm, Some(0))], &at).is_none()
        })
        .expect("a seed where CanonRandom chooses DONE");
    let mut r = Session::new(PolicyName::Random, 10, done_seed, 2, false);
    assert_eq!(decide_optional_pick(&mut r, 0, 0, &[(perm, Some(0))], &at), None);
    assert_eq!((r.k, r.elided), (1, 0));
    assert!(r.lines.trim_end().ends_with(&format!("\t1\t{:016x}", want_codes[1])));

    // Zero untapped permanents: no decision, no elision.
    let mut empty = Session::new(PolicyName::Fixed, 10, 42, 2, false);
    assert_eq!(decide_optional_pick(&mut empty, 0, 0, &[], &at), None);
    assert_eq!((empty.k, empty.elided), (0, 0));
    assert!(empty.lines.is_empty());
}

/// Issue #4186 repro 3 (CR 608.2d, 118.12, 701.9a): draw spell followed by "discard two cards unless you
/// discard a creature card", one creature card in hand. Poses `CHOOSE` (`PICK(creature) ; DONE`, purpose 0)
/// rather than `UNLESS` (`PAY | DECLINE`); non-object payments still keep `UNLESS` (`PAY | DECLINE`).
#[test]
fn repro3_unless_discard_creature_one_pick_list() {
    let at = At { turn: 4, step: step::POSTCOMBAT_MAIN, active: 1, stack_empty: false };
    let creature_card = dealt_ref(1, 5);
    let want_codes = [pack(act::PICK, creature_card, 0, 0, owner_flag(Some(1))), pack(act::DONE, 0, 0, 0, 0)];
    let want_hash = canon::options_hash(&want_codes);

    // One creature card in hand: poses one `CHOOSE` pick list with owner flag for seat 1 (`own=1` -> flags 2).
    let mut s = Session::new(PolicyName::Fixed, 20, 99, 2, false);
    let idx = decide_optional_pick(&mut s, 1, 0, &[(creature_card, Some(1))], &at);
    assert_eq!(idx, Some(0));
    let mut pending = idx.map(|_| PendingPick { seat: 1, source: 300, card: 301 });
    assert_eq!((s.k, s.elided), (1, 0));
    let expected_line = format!(
        "D\t20\t0\t1\t{}\t0000000000000000\t2\t{want_hash:016x}\t0\t{:016x}",
        kind::CHOOSE,
        want_codes[0],
    );
    assert_eq!(s.lines.trim_end(), expected_line);
    assert_eq!(PendingPick::take_for(&mut pending, 1, 300), Some(301));

    // Zero creature cards in hand: returns None with no decision and no elision (spell proceeds to discard 2).
    let mut s0 = Session::new(PolicyName::Fixed, 21, 99, 2, false);
    assert_eq!(decide_optional_pick(&mut s0, 1, 0, &[], &at), None);
    assert_eq!((s0.k, s0.elided), (0, 0));
    assert!(s0.lines.is_empty());

    // Non-object payments (e.g. mana or life) still encode as `UNLESS` (`PAY | DECLINE`), not `PICK | DONE`.
    let unless_recs = canonicalize(&[OptRec::new(act::PAY), OptRec::new(act::DECLINE)]);
    assert_eq!(unless_recs.codes, vec![0xc500_0000_0000_0000, 0xc600_0000_0000_0000]);
    assert_eq!(canon::options_hash(&unless_recs.codes), 0xcc76_df80_533a_a7ec);
}

/// Pays `generic` plus `colored` the way partner B asks for it (traced, #3906), with `lands` as its mana abilities
/// and `later` as the creatures, artifacts or graveyard cards of a convoke, improvise or delve cast. Mana phase:
/// `remaining` is net of the mana made, only mana abilities are listed, and confirming ends it. Tap phase: the
/// whole cost is owed again, floating mana is assigned to it, and `later` is listed. The refs used, in order.
fn two_phase_payment(owed: Owed, lands: &[PaySource], later: &[PaySource]) -> Vec<u16> {
    let (mut net, mut whole, mut mana_done) = (owed, owed, false);
    let (mut pool, mut used): (Vec<PaySource>, Vec<u16>) = (Vec::new(), Vec::new());
    let pay = |o: &mut Owed, s: &PaySource, sym: Option<usize>| match (0..5).find(|&c| sym == Some(c) || s.produces & color_bit(c) != 0 && o.colored[c] > 0) {
        Some(c) if o.colored[c] > 0 => o.colored[c] -= 1,
        _ => o.generic -= 1,
    };
    for _ in 0..40 {
        let left = |v: &[PaySource]| -> Vec<PaySource> { v.iter().copied().filter(|s| !used.contains(&s.source)).collect() };
        let abilities = if mana_done { Vec::new() } else { left(lands) };
        mana_done |= abilities.is_empty();
        let phase = PayPhase::of(true, false, !abilities.is_empty(), true);
        // As `Canon::pay` builds it: what is listed can be acted on, what the tap phase will list cannot yet.
        let (ow, mut srcs, unlisted) = match phase {
            PayPhase::Mana => (net, abilities, left(later)),
            _ => (whole, pool.iter().copied().chain(left(later)).collect(), Vec::new()),
        };
        let mut actionable = vec![true; srcs.len()];
        srcs.extend(&unlisted);
        actionable.resize(srcs.len(), false);
        if ow == Owed::default() {
            return used;
        }
        match next_pay_decision(&ow, &srcs, &[], &actionable) {
            PayDecision::Act(i, sym) if phase == PayPhase::Mana => {
                used.push(srcs[i].source);
                pay(&mut net, &srcs[i], sym);
                pool.push(PaySource { source: POOL_REF, ..srcs[i] });
            }
            PayDecision::Act(i, sym) => {
                pay(&mut whole, &srcs[i], sym);
                if i < pool.len() { drop(pool.remove(i)) } else { used.push(srcs[i].source) }
            }
            PayDecision::Confirm => mana_done = true,
            PayDecision::Short => panic!("cast given up in {phase:?} after {used:?}"),
        }
    }
    panic!("payment did not finish: {used:?}");
}

/// Which prompts are which phase: an ordinary cast never counts its pool again, whatever it is offered.
#[test]
fn pay_phase_of_each_prompt() {
    assert_eq!(PayPhase::of(false, false, true, false), PayPhase::Net);
    assert_eq!(PayPhase::of(false, false, false, true), PayPhase::Net);
    assert_eq!(PayPhase::of(true, false, true, false), PayPhase::Net);
    assert_eq!(PayPhase::of(true, false, true, true), PayPhase::Mana);
    assert_eq!(PayPhase::of(true, false, false, true), PayPhase::Tap);
    // A permanent that gives the spell improvise (CR 613.1f): nothing on the card says so, only what is listed.
    assert_eq!(PayPhase::of(false, true, false, true), PayPhase::Tap);
    // Only Tap resets `remaining` to the whole cost, so only Tap re-adds floating / held mana.
    assert!(!PayPhase::Net.counts_pool());
    assert!(!PayPhase::Mana.counts_pool());
    assert!(PayPhase::Tap.counts_pool());
}

/// CR 601.2g-h, 702.126a: restricted mana made during `PayPhase::Mana` is already deducted from `remaining` by
/// partner B; re-adding `held` during `PayPhase::Mana` would double-count it and confirm one mana early, whereas
/// `PayPhase::Tap` resets `remaining` to the whole cost and MUST count `held`.
#[test]
fn restricted_held_mana_is_counted_only_in_tap_phase() {
    let u = color_bit(1);
    let w = color_bit(0);
    let owed1 = Owed { generic: 1, ..Owed::default() };
    let owed5 = Owed { generic: 5, ..Owed::default() };
    let held = [u];
    // In PayPhase::Mana with remaining = {1} after tapping a restricted source and 1 untapped land left:
    // pool/held must NOT be injected, so the last land is tapped rather than confirming early.
    let mana_phase = PayPhase::of(true, false, true, true);
    assert!(!mana_phase.counts_pool());
    let mut mana_srcs = vec![PaySource { source: 0x9d, produces: w, opt: true, creature: false }];
    if mana_phase.counts_pool() {
        mana_srcs.extend(floating(held));
    }
    let mana_act: Vec<bool> = mana_srcs.iter().map(|s| s.opt).collect();
    assert_eq!(next_pay_decision(&owed1, &mana_srcs, &[], &mana_act), PayDecision::Act(0, None));
    // Still says no: in PayPhase::Mana with remaining = {1}, held = [{U}], and 0 sources left, must return Short (not Confirm).
    let mut empty_mana_srcs: Vec<PaySource> = Vec::new();
    if mana_phase.counts_pool() {
        empty_mana_srcs.extend(floating(held));
    }
    assert_eq!(next_pay_decision(&owed1, &empty_mana_srcs, &[], &[]), PayDecision::Short);
    // In PayPhase::Tap with remaining = {5}, 3 unrestricted pool + 1 held restricted + 1 TapToPay artifact -> taps artifact.
    let tap_phase = PayPhase::of(true, true, false, true);
    assert!(tap_phase.counts_pool());
    let mut tap_srcs = vec![PaySource { source: 0x90, produces: GENERIC_ONLY, opt: true, creature: false }];
    tap_srcs.extend(floating([u, w, w]));
    if tap_phase.counts_pool() {
        tap_srcs.extend(floating(held));
    }
    let tap_act: Vec<bool> = tap_srcs.iter().map(|s| s.opt).collect();
    assert_eq!(next_pay_decision(&owed5, &tap_srcs, &[], &tap_act), PayDecision::Act(0, None));
}

/// Convoke (CR 702.51a, 601.2g-h): `{3}` with one land and two creatures ends the mana phase and taps both; with
/// three lands it leaves the creatures alone, a lower ref or not; a colourless creature pays `{1}`, never `{C}`.
#[test]
fn convoke_ends_the_mana_phase_and_taps_only_what_lands_leave() {
    let land = |r| PaySource { source: r, produces: color_bit(W), opt: true, creature: false };
    let creature = |r, produces| PaySource { source: r, produces, opt: true, creature: true };
    let owed3 = Owed { generic: 3, ..Owed::default() };
    let two = [creature(5, color_bit(W)), creature(6, GENERIC_ONLY)];
    assert_eq!(two_phase_payment(owed3, &[land(10)], &two), [10, 5, 6]);
    assert_eq!(two_phase_payment(owed3, &[land(10), land(11), land(12)], &two), [10, 11, 12]);
    assert_eq!(two_phase_payment(owed3, &[land(10), land(11), land(12), land(13)], &two), [10, 11, 12]);
    // A creature of the colour the lands do not make pays it.
    let green = Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() };
    assert_eq!(two_phase_payment(green, &[land(10)], &[creature(5, color_bit(4))]), [10, 5]);
    assert_eq!(plan_payment(&Owed { colorless: 1, ..Owed::default() }, &[creature(8, GENERIC_ONLY)]), None);
}

/// Improvise (CR 702.126a): an artifact pays generic `{1}` only, never a colour or `{C}`, also under CR 609.4b.
#[test]
fn improvise_taps_artifacts_for_generic_after_the_mana_phase() {
    let island = |r| PaySource { source: r, produces: color_bit(U), opt: true, creature: false };
    let art = |r| PaySource { source: r, produces: GENERIC_ONLY, opt: true, creature: false };
    let owed = Owed { colored: [0, 1, 0, 0, 0], generic: 2, ..Owed::default() };
    assert_eq!(two_phase_payment(owed, &[island(20)], &[art(15), art(16)]), [20, 15, 16]);
    let mut two_arts = [art(15), art(16)];
    widen(&mut two_arts, Some(true));
    assert_eq!(plan_payment(&Owed { generic: 1, ..owed }, &two_arts), None);
    assert_eq!(plan_payment(&Owed { colorless: 1, ..Owed::default() }, &two_arts), None);
}

/// Issue #3906 (CR 601.2g-h, 702.51a, 702.126a; grain rule 2 of `canon.rs`): where the lands pay the whole cost no creature
/// is tapped, also one with a lower ref than every land. An improvise artifact is no creature: it ties with a land, and
/// the lowest refs pay.
#[test]
fn lands_that_pay_it_all_leave_creatures_alone_and_tie_with_artifacts() {
    let land = |r| PaySource { source: r, produces: color_bit(U), opt: true, creature: false };
    let owed = Owed { colored: [0, 1, 0, 0, 0], generic: 2, ..Owed::default() };
    let paid = |later: PaySource| {
        let mut used = two_phase_payment(owed, &[land(20), land(21), land(22)], &[later]);
        used.sort_unstable();
        used
    };
    assert_eq!(paid(PaySource { source: 5, produces: color_bit(U), opt: true, creature: true }), [20, 21, 22]);
    let artifact = |source| PaySource { source, produces: GENERIC_ONLY, opt: true, creature: false };
    assert_eq!((paid(artifact(30)), paid(artifact(5))), (vec![20, 21, 22], vec![5, 20, 21]));
}

/// Delve (CR 702.66a): `{3}{B}` with two Swamps and three graveyard cards exiles exactly two.
#[test]
fn delve_exiles_what_the_lands_leave() {
    let swamp = |r| PaySource { source: r, produces: color_bit(2), opt: true, creature: false };
    let yard = |r| PaySource { source: r, produces: GENERIC_ONLY, opt: true, creature: false };
    let owed = Owed { colored: [0, 0, 1, 0, 0], generic: 3, ..Owed::default() };
    let mut used = two_phase_payment(owed, &[swamp(10), swamp(11)], &[yard(20), yard(21), yard(22)]);
    used.sort_unstable();
    assert_eq!(used, [10, 11, 20, 21]);
}

/// A source whose mana ability costs `{n}, {T}` and makes one mana per entry of `yields`.
fn costed(source: u16, n: u32, yields: &[u8]) -> CostedSource {
    CostedSource { source, creature: false, cost: Owed { generic: n, ..Owed::default() }, yields: yields.to_vec(), taps: true, cap: 1 }
}

/// The taps of `costed_plan` for `owed` as `(ref, by the ability that costs mana)`.
fn costed_taps(owed: Owed, filters: &[CostedSource], plain: &[PaySource]) -> Option<Vec<(u16, bool)>> {
    costed_plan(filters, plain, &|s| plan_payment(&owed, s)).map(|v| v.iter().map(|t| (t.source, t.costed)).collect())
}

/// A filter (`{1}, {T}: Add one mana of any color`, CR 605.1a) pays a colour no land makes: the land that pays its
/// cost taps first, whatever the refs, so that its cost has floating mana to take.
#[test]
fn a_filter_is_tapped_after_the_land_that_pays_for_it() {
    let white = Owed { colored: [1, 0, 0, 0, 0], ..Owed::default() };
    let any = [0b1_1111];
    assert_eq!(costed_taps(white, &[costed(0x15, 1, &any)], &[src(0x10, &[U])]), Some(vec![(0x10, false), (0x15, true)]));
    assert_eq!(costed_taps(white, &[costed(0x10, 1, &any)], &[src(0x15, &[U])]), Some(vec![(0x15, false), (0x10, true)]));
    // Nothing pays its cost: no plan, and no offer.
    assert_eq!(costed_taps(white, &[costed(0x15, 1, &any)], &[]), None);
    assert!(!has_payable_plan(&white, &[], &[], &[costed(0x15, 1, &any)], 20));
}

/// Mana that only activates abilities pays a filter's cost (CR 106.6, 605.1a) and no part of the spell.
#[test]
fn mana_for_abilities_pays_a_filters_cost_only() {
    let owed = Owed { colored: [1, 0, 0, 0, 0], generic: 1, ..Owed::default() };
    let hawk = PaySource { creature: true, ..src(0x10, &[U, FOR_COSTS.trailing_zeros() as usize]) };
    let filter = [costed(0x15, 1, &[color_bit(W), color_bit(W)])];
    assert_eq!(costed_taps(owed, &filter, &[hawk]), Some(vec![(0x10, false), (0x15, true)]));
    assert!(has_payable_plan(&owed, &[], &[hawk], &filter, 20));
    // It is not there for the spell: neither alone nor beside the filter.
    assert!(!has_payable_plan(&Owed { generic: 1, ..Owed::default() }, &[], &[hawk], &[], 20));
    assert!(!has_payable_plan(&Owed { generic: 3, ..owed }, &[], &[hawk, src(0x11, &[U])], &filter, 20));
    // Beside a land that pays the cost too, the set without a creature ranks first.
    let both = [hawk, src(0x11, &[U])];
    assert_eq!(costed_taps(owed, &filter, &both), Some(vec![(0x11, false), (0x15, true)]));
    // Floating, it pays the filter's cost as well.
    assert!(has_payable_plan(&owed, &[], &[PaySource { source: POOL_REF, creature: false, ..hawk }], &filter, 20));
}

/// A land with `{T}: Add {C}` beside its filter ability taps once, in the offer as in the plan.
#[test]
fn a_land_with_a_plain_and_a_filter_ability_taps_once() {
    let cave = PaySource { source: 0x15, produces: COLORLESS, opt: true, creature: false };
    let filter = costed(0x15, 1, &[0b1_1111]);
    let white = |generic| Owed { colored: [1, 0, 0, 0, 0], generic, ..Owed::default() };
    let lands = [src(0x10, &[R]), src(0x11, &[R]), cave];
    assert!(has_payable_plan(&white(1), &[], &lands, std::slice::from_ref(&filter), 20));
    assert!(!has_payable_plan(&white(2), &[], &lands, std::slice::from_ref(&filter), 20));
    assert_eq!(costed_taps(white(1), std::slice::from_ref(&filter), &lands), Some(vec![(0x10, false), (0x15, true), (0x11, false)]));
    // Alone with itself it pays nothing: its plain ability cannot pay for its other one.
    assert_eq!(costed_taps(white(0), &[filter], &[cave]), None);
}

/// Two sources that turn `{1}` into two mana (`{1}, {T}: Add {U}{R}`) and three lands pay `{3}{U}{U}`.
#[test]
fn two_sources_that_make_two_for_one_pay_together() {
    let signet = |r| costed(r, 1, &[color_bit(U), color_bit(R)]);
    let owed = Owed { colored: [0, 2, 0, 0, 0], generic: 3, ..Owed::default() };
    let lands = [src(0x10, &[R]), src(0x11, &[U]), src(0x12, &[R])];
    let taps = costed_taps(owed, &[signet(0x20), signet(0x21)], &lands).expect("payable");
    assert_eq!(taps.iter().filter(|t| t.1).count(), 2);
    assert_eq!(taps.len(), 5);
    assert!(has_payable_plan(&owed, &[], &lands, &[signet(0x20), signet(0x21)], 20));
}

/// The floating mana a filter's own cost takes is the one the rest of the payment can spare.
#[test]
fn a_filters_cost_takes_the_mana_that_can_be_spared() {
    let owed = Owed { colored: [1, 0, 0, 1, 0], ..Owed::default() };
    let later = [PaySource { source: POOL_REF, produces: color_bit(R), opt: false, creature: false }];
    let plan = |s: &[PaySource]| plan_payment(&owed, s);
    assert_eq!(spend_on_costed(&[1, 1, 0, 0, 0, 0], &[0, 1], &later, &plan), Some(1));
    assert_eq!(spend_on_costed(&[1, 0, 0, 0, 0, 0], &[], &later, &plan), None);
}

/// A filter is tapped for the colour the payment lacks, whichever that is.
#[test]
fn a_filter_names_the_colour_it_is_tapped_for() {
    for c in 0..5 {
        let owed = Owed { colored: std::array::from_fn(|i| u8::from(i == c)), ..Owed::default() };
        let taps = costed_plan(&[costed(0x15, 1, &[0b1_1111])], &[PaySource { source: 0x10, produces: COLORLESS, opt: true, creature: false }], &|s| plan_payment(&owed, s)).expect("payable");
        assert_eq!(taps.last(), Some(&ManaTap { source: 0x15, sym: Some(c), costed: true }));
    }
}

/// A coloured source the cost needs does not pay for a filter while another can: `{1}{U}{U}` from a land that makes
/// `{U}` (lowest ref), a Forest and a source of `{G}{U}` for `{1}`; and two filters each take a land of their own.
#[test]
fn a_costed_source_is_paid_by_a_land_the_cost_can_spare() {
    let owed = Owed { colored: [0, 2, 0, 0, 0], generic: 1, ..Owed::default() };
    let basin = costed(0x12, 1, &[color_bit(G), color_bit(U)]);
    let taps = costed_taps(owed, &[basin], &[src(0x10, &[U]), src(0x11, &[G])]);
    assert_eq!(taps, Some(vec![(0x11, false), (0x12, true), (0x10, false)]));
    let two_white = Owed { colored: [2, 0, 0, 0, 0], generic: 1, ..Owed::default() };
    let filters = [costed(0x20, 1, &[0b1_1111]), costed(0x21, 1, &[0b1_1111])];
    let forests = [src(0x10, &[G]), src(0x11, &[G]), src(0x12, &[G])];
    assert_eq!(costed_taps(two_white, &filters, &forests).map(|t| t.len()), Some(5));
    assert_eq!(costed_taps(two_white, &filters, &forests[..2]), None);
}

/// The fewest creatures come first (grain rule 2a): a filter paid by a land, not the mana creature that would do.
#[test]
fn a_costed_plan_prefers_lands_to_creatures() {
    let owed = Owed { colored: [1, 0, 0, 0, 0], ..Owed::default() };
    let plain = [creature_src(0x05, &[G]), src(0x10, &[R])];
    assert_eq!(costed_taps(owed, &[costed(0x15, 1, &[0b1_1111])], &plain), Some(vec![(0x10, false), (0x15, true)]));
}

/// A permanent with two mana abilities makes one unit, not one of each: the filter is paid by the basic, so that both
/// duals are left to make the colour.
#[test]
fn a_dual_tapped_beside_a_filter_makes_one_mana() {
    let one = |source, produces| PaySource { source, produces, opt: true, creature: false };
    let dual = |r| [one(r, color_bit(2)), one(r, color_bit(R))];
    let mut plain: Vec<PaySource> = [0x10, 0x11].into_iter().flat_map(dual).collect();
    plain.extend([one(0x12, color_bit(2)), one(0x13, color_bit(2))]);
    let owed = Owed { colored: [0, 0, 0, 3, 0], generic: 1, ..Owed::default() };
    let taps = costed_taps(owed, &[costed(0x15, 1, &[0b1_1111])], &plain).unwrap();
    let filter = taps.iter().position(|t| t.1).unwrap();
    assert!(taps[..filter].iter().any(|t| matches!(t.0, 0x12 | 0x13)), "{taps:?}");
    assert_eq!(taps.len(), 5);
}

/// A spell whose required additional cost names an `X` ("pay X life", "sacrifice X creatures", "discard X cards",
/// "exile X cards", "pay {X}"; CR 601.2b, 107.3a) announces an X; words merely containing the letter 'x' ("exile"),
/// later sentences, and activated abilities do not.
#[test]
fn an_additional_cost_that_pays_x_life_is_known() {
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, pay X life.\nDraw X cards."));
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, sacrifice X creatures.\nEach opponent loses X life."));
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, discard X cards."));
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, exile X cards from your graveyard."));
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, tap X untapped artifacts you control."));
    assert!(additional_cost_pays_x("As an additional cost to cast this spell, pay {X}."));
    // Still says no: 'x' inside another word ("exile"), X only in a later sentence, fixed count, or activated ability.
    assert!(!additional_cost_pays_x("As an additional cost to cast this spell, exile a card from your graveyard."));
    assert!(!additional_cost_pays_x("As an additional cost to cast this spell, sacrifice a creature.\nDraw X cards."));
    assert!(!additional_cost_pays_x("As an additional cost to cast this spell, pay 3 life.\nDraw a card."));
    assert!(!additional_cost_pays_x("Pay X life: draw a card."));
}

/// A required additional cost that is mana or something else, in either printed order, and no other text.
#[test]
fn an_additional_cost_with_mana_as_one_way_is_known() {
    assert!(mana_or_another_cost("As an additional cost to cast this spell, pay {4} or sacrifice a creature.\nDestroy target creature."));
    assert!(mana_or_another_cost("As an additional cost to cast this spell, sacrifice an artifact or creature or pay {4}."));
    assert!(!mana_or_another_cost("As an additional cost to cast this spell, sacrifice an artifact or creature."));
    assert!(!mana_or_another_cost("Pay {4} or sacrifice a creature."));
}

/// "You may pay; if you do" is a `YES` / `NO`; a payment whose decline has a consequence is an unless ask.
#[test]
fn a_payment_for_an_effect_is_a_may() {
    for may in ["pay {cost} to draw a card?", "pay {R} to make a token?", "pay {2}{U} to untap it?"] {
        assert!(pays_for_an_effect(may), "{may}");
    }
    for unless in ["pay {cost}?", "pay {1}{W}?", "pay {cost}, or sacrifice it?", "pay {cost} to avoid 2 damage?", "tap a permanent, or sacrifice {subject}?"] {
        assert!(!pays_for_an_effect(unless), "{unless}");
    }
}

/// A card whose one optional non-mana act (forage, collect evidence, or tapping untapped permanents) is followed by
/// "When you do," or "If you do," — with no "unless", "if you don't", or "otherwise" — offers a `YES` / `NO`
/// (CR 608.2d, 603.12, 701.61a, 701.59a); "unless", "if you don't", "otherwise", and mana payments stay `UNLESS`
/// (CR 118.12).
#[test]
fn a_may_then_card_is_a_may() {
    assert!(may_then("When this creature enters, you may forage. When you do, return target permanent card from your graveyard to your hand."));
    assert!(!may_then("Haste\nWhen Itzquinth enters, you may pay {2}. When you do, target Dinosaur you control deals damage."));
    assert!(may_then("Whenever this creature attacks, you may collect evidence 3. When you do, put a +1/+1 counter on target creature."));
    assert!(!may_then("When this creature enters, you may pay {2}. If you don't, blight 2."));
    assert!(!may_then("Counter target spell unless its controller pays {3}."));
    assert!(!may_then("Whenever this creature attacks, you may pay {1}{W}. If you do, it endures 1."));
    assert!(!may_then("When this creature enters, you may sacrifice another creature or artifact. When you do, put a counter."));
    assert!(!may_then("You may pay {1}. If you do, draw a card. You may sacrifice it. If you do, gain 2 life."));
}

/// Optional non-mana acts with "If you do," (forage, including alongside keyword reminder text, collect evidence, and
/// tapping untapped permanents) pose `YES` / `NO` (CR 608.2d, 701.61a); mana payments, "unless", "otherwise", and
/// reminder-text-only keyword descriptions stay `UNLESS` (CR 118.12).
#[test]
fn a_may_if_you_do_non_mana_act_is_a_may() {
    assert!(may_then("Reach\nWhen this creature enters, you may forage. If you do, draw a card. (To forage, exile three cards from your graveyard or sacrifice a Food.)"));
    assert!(may_then("Offspring {2} (You may pay an additional {2} as you cast this spell. If you do, when this creature enters, create a 1/1 token copy of it.)\nWhen this creature enters, you may forage. If you do, put two +1/+1 counters on it. (To forage, exile three cards from your graveyard or sacrifice a Food.)"));
    assert!(may_then("Whenever this creature enters or attacks, you may collect evidence 4. If you do, create two 2/1 creature tokens."));
    assert!(may_then("Whenever this creature attacks, you may tap two untapped artifacts and/or creatures you control. If you do, discover 3."));
    assert!(may_then("Whenever this creature attacks, you may tap two other untapped creatures you control. If you do, this creature can't be blocked this turn."));
    assert!(may_then("At the beginning of combat on each player's turn, you may tap two untapped creatures you control. When you do, target creature gets +2/+2 until end of turn."));
    // Negative cases: mana payments, "unless", declining consequences, reminder-text-only keywords, multiple optional acts.
    assert!(!may_then("Whenever this creature attacks, you may pay {2}. If you do, draw a card."));
    assert!(!may_then("When this creature enters, tap it unless you pay {2}."));
    assert!(!may_then("At the beginning of your end step, you may tap two untapped creatures you control. If you do, draw a card. Otherwise, sacrifice this enchantment."));
    assert!(!may_then("When this creature enters, you may forage. If you don't, sacrifice it."));
    assert!(!may_then("Draw two cards.\nConspire (As you cast this spell, you may tap two untapped creatures you control that share a color with it. When you do, copy it.)"));
    assert!(!may_then("When this creature enters, you may tap two untapped creatures you control and pay {1}. If you do, draw a card."));
    assert!(!may_then("You may pay {1}. If you do, draw a card. You may forage. If you do, gain 2 life."));
}

/// Issue #6990 (CR 701.63a): endure's question is told from another "put counters?", and is posed as `YES` (the
/// counters) / `NO`, never as two modes. The golden row is the `D` line of a standing game's decision.
#[test]
fn endure_is_asked_as_yes_or_no() {
    let at = At { turn: 11, step: step::DECLARE_ATTACKERS, active: 1, stack_empty: true };
    let options = canon::options_hash(&[pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]);
    let mut yes = 0;
    for seed in 0..32u64 {
        let mut s = Session::new(PolicyName::Random, 0, seed, 2, false);
        let said = decide_endure(&mut s, 1, &at);
        assert!(s.lines.starts_with(&format!("D\t0\t0\t1\t{}\t{:016x}\t2\t{options:016x}\t", kind::CHOOSE, 0u64)), "{}", s.lines);
        assert_eq!(said, s.lines.lines().next().unwrap().split('\t').nth(8) == Some("0"), "YES is the counters");
        yes += u32::from(said);
    }
    assert!(0 < yes && yes < 32, "both answers are drawn: {yes}");
    assert!(is_endure("PutCounters", "put the +1/+1 counters on it instead of creating a Spirit token?"));
    assert!(!is_endure("PutCounters", "put a +1/+1 counter on each Plant creature you control?"));
}

/// "If [condition], you may [do that] instead" (CR 608.2d) is told from an unconditional "you may", from "instead" without
/// a "may", and from a replacement effect (CR 614.1a).
#[test]
fn another_outcome_under_a_condition_is_a_may() {
    assert!(may_instead("You may move target card to a zone. If that card is green, you may move it to another zone instead."));
    assert!(!may_instead("You may move target card to a zone. If that card is green, move it to another zone instead."));
    assert!(!may_instead("If you would draw a card, you may put a counter on this instead."));
    assert!(!may_instead("If that card is green, you may move it to another zone. Then draw a card."));
}

/// The X of "you may pay {X}" (CR 107.3, 118.12) is asked as gaussian asks it: the numbers from 0 to the greatest that
/// can be paid, up to the first that cannot; the answer is the X, no longer always 0.
#[test]
fn the_x_of_a_payment_is_a_number_up_to_what_can_be_paid() {
    let at = At { turn: 9, step: step::DECLARE_ATTACKERS, active: 1, stack_empty: true };
    let options = canon::options_hash(&[0, 1, 2, 3].map(|x| pack(act::NUMBER, 0, 0, x, 0)));
    let mut seen = [0; 4];
    for seed in 0..32u64 {
        let mut s = Session::new(PolicyName::Random, 0, seed, 2, false);
        let x = decide_payment_x(&mut s, 1, |&x| x != 4, 30, &at);
        assert!(s.lines.starts_with(&format!("D\t0\t0\t1\t{}\t{:016x}\t4\t{options:016x}\t{x}\t", kind::CHOOSE, 0u64)), "{}", s.lines);
        seen[x as usize] += 1;
    }
    assert!(seen.iter().all(|&n| n > 0), "every X is drawn: {seen:?}");
}

/// Issue #6634 (CR 608.2d, 701.21a): one permanent a player who does not control the resolving item may sacrifice is
/// `YES` / `NO`, then a pick list without `DONE`; a lone candidate is not asked for, and none asks nothing.
#[test]
fn another_players_sacrifice_is_yes_or_no_then_the_pick() {
    let at = At { turn: 8, step: step::DECLARE_ATTACKERS, active: 1, stack_empty: false };
    let lands: Vec<(u16, Option<u8>)> = (3..5).map(|i| (dealt_ref(0, i), Some(0))).collect();
    let row = |s: &str, k: usize| s.lines().nth(k).map(|l| l.split('\t').map(str::to_owned).collect::<Vec<_>>());
    let ask = format!("{:016x}", canon::options_hash(&[pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]));
    let which = format!("{:016x}", canon::options_hash(&lands.iter().map(|l| pack(act::PICK, l.0, 0, 0, owner_flag(l.1))).collect::<Vec<_>>()));
    let (mut yes, mut no) = (0, 0);
    for seed in 0..32u64 {
        let mut s = Session::new(PolicyName::Random, 0, seed, 2, false);
        let picked = decide_anothers_pick(&mut s, 0, &lands, &at);
        assert_eq!(row(&s.lines, 0).unwrap()[7], ask, "the first question is YES / NO");
        match picked {
            Some(i) => {
                assert!(i < 2 && s.k == 2);
                assert_eq!(row(&s.lines, 1).unwrap()[7], which, "then which one, with no DONE");
                yes += 1;
            }
            None => {
                assert_eq!(s.k, 1);
                no += 1;
            }
        }
        let mut lone = Session::new(PolicyName::Random, 0, seed, 2, false);
        assert_eq!(decide_anothers_pick(&mut lone, 0, &lands[..1], &at), picked.map(|_| 0));
        assert_eq!((lone.k, lone.elided), (1, u32::from(picked.is_some()) as _));
    }
    assert!(yes > 0 && no > 0, "both answers are drawn: {yes} {no}");
    let mut none = Session::new(PolicyName::Random, 0, 1, 2, false);
    assert_eq!((decide_anothers_pick(&mut none, 0, &[], &at), none.k), (None, 0));
}

/// Issue #6675 (CR 603.3d): which placed item each waiting trigger became. An ability whose triggers all lack a legal
/// target needs no item; one with only some placed cannot be told apart.
#[test]
fn placed_slots_skip_an_ability_with_no_legal_target() {
    use Placed::{At, Removed, Unclear};
    assert_eq!(placed_slots(&['a', 'b', 'a'], &['a', 'b', 'a']), Some(vec![At(0), At(1), At(2)]));
    assert_eq!(placed_slots(&['a', 'b', 'a'], &['b']), Some(vec![Removed, At(0), Removed]));
    assert_eq!(placed_slots(&['a', 'a'], &[]), Some(vec![Removed, Removed]));
    assert_eq!(placed_slots(&['a', 'a', 'b'], &['a', 'b']), Some(vec![Unclear, Unclear, At(1)]), "one of the two is missing");
    assert_eq!(placed_slots(&['a', 'b', 'a'], &['b', 'a']), Some(vec![Unclear, At(0), Unclear]));
    assert_eq!(placed_slots(&['a', 'b'], &['b', 'a']), None, "another order");
    assert_eq!(placed_slots(&['a', 'a'], &['a', 'a', 'c']), Some(vec![At(0), At(1)]), "another player's trigger follows");
    assert_eq!(placed_slots(&['a'], &['c', 'a']), None, "an item before ours");
}

/// With one mode left nothing is asked, and the events still tell the tries apart (CR 603.3c).
#[test]
fn events_are_told_apart_by_the_mode_question_or_by_themselves() {
    assert!(events_told_apart(&[('x', true), ('x', true)]));
    assert!(events_told_apart(&[('x', false), ('y', false)]));
    assert!(!events_told_apart(&[('x', false), ('x', false)]), "the second try may show the first trigger");
    assert!(!events_told_apart(&[('x', true), ('x', false)]));
}

/// Each trigger is once the first of the order, the one that still has a mode to choose (CR 603.3c).
#[test]
fn a_trigger_is_tried_as_the_first_of_the_order() {
    assert_eq!((0..3).map(|i| order_from(3, i)).collect::<Vec<_>>(), [[0, 1, 2], [1, 0, 2], [2, 0, 1]]);
    assert_eq!(order_from(1, 0), [0]);
}

/// What a mana ability's cost takes in a payment: the lowest refs that are no source still to be activated, then
/// the lowest of those (`canon.rs`, grain rule 2).
#[test]
fn a_payment_gives_up_the_lowest_ref_it_does_not_need() {
    assert_eq!(given_up(&[0x30, 0x10, 0x20], 1, &[]), Some(vec![1]));
    assert_eq!(given_up(&[0x30, 0x10, 0x20], 1, &[0x10]), Some(vec![2]));
    assert_eq!(given_up(&[0x30, 0x10, 0x20], 2, &[0x10, 0x20]), Some(vec![0, 1]));
    assert_eq!(given_up(&[0x10], 1, &[0x10]), Some(vec![0]), "nothing else fits");
    assert_eq!(given_up(&[0x10], 2, &[]), None);
}

/// Of the permanents a payment taps, each pays by the ability that costs the least life in all, then by the first
/// printed (`canon.rs`, grain rule 2): which permanents tap does not change.
#[test]
fn the_abilities_that_pay_cost_the_least_life() {
    let one = |source, produces| PaySource { source, produces, opt: true, creature: false };
    // 0x10: {C}, or {U} for 1 life. 0x11: {U}. {1}{U} taps both; the painless way gives {U} to 0x11.
    let srcs = [one(0x10, COLORLESS), one(0x10, color_bit(U)), one(0x11, color_bit(U))];
    let owed = Owed { colored: [0, 1, 0, 0, 0], generic: 1, ..Owed::default() };
    assert_eq!(next_pay_decision(&owed, &srcs, &[0, 1, 0], &[true; 3]), PayDecision::Act(0, None));
    // {U}{U} needs the painful one; {2} from a land that lists it first does not.
    let blue = Owed { colored: [0, 2, 0, 0, 0], ..Owed::default() };
    assert_eq!(next_pay_decision(&blue, &srcs, &[0, 1, 0], &[true; 3]), PayDecision::Act(1, Some(U)));
    let first = [one(0x10, color_bit(U)), one(0x10, COLORLESS), one(0x11, color_bit(U))];
    let two = Owed { generic: 2, ..Owed::default() };
    assert_eq!(next_pay_decision(&two, &first, &[1, 0, 0], &[true; 3]), PayDecision::Act(1, None));
    assert_eq!(next_pay_decision(&two, &first, &[], &[true; 3]), PayDecision::Act(0, None));
}

/// A spell whose target fixes `{X}` can be cast only for a value with a target; other uses of `X` fix nothing.
#[test]
fn x_is_fixed_by_a_target_only_where_the_text_ties_it() {
    assert!(x_is_a_targets("Return target nonland permanent with mana value X to its owner's hand. Draw a card."));
    assert!(x_is_a_targets("Counter target spell with mana value X."));
    assert!(!x_is_a_targets("Destroy each permanent with mana value X."));
    assert!(!x_is_a_targets("Return target creature card with mana value X or less from your graveyard to your hand."));
    assert!(!x_is_a_targets("Target player gains X life."));
    // The values come from the candidates where an option names them, and from a copy of the game where none does.
    assert_eq!(fixed_x_values("Counter target spell with mana value X.", &[3, 1, 3]), Some(vec![3, 1]));
    assert_eq!(fixed_x_values("Counter target spell with mana value X.", &[]), None);
}

/// The ways of an unless payment are listed as printed, whatever the verb's ending; mana and life come last.
#[test]
fn unless_ways_come_in_printed_order() {
    let at = |t: &str, v: &str| unless_way_at(t, Some(v));
    let theirs = "sacrifice this: that player loses 3 life unless they sacrifice a permanent or discard a card.";
    assert!(at(theirs, "sacrifice") < at(theirs, "discard"));
    let other = "loses 5 life unless that player discards two cards or sacrifices a creature.";
    assert!(at(other, "discard") < at(other, "sacrifice"));
    assert!(at(other, "sacrifice") < unless_way_at(other, None));
}

/// Cards put on the bottom are written with the order they ended in (CR 401.4); one card, or none, is no order.
#[test]
fn a_bottom_order_is_written_for_the_other_side_to_follow() {
    let line = |before: &[u16], after: &[u16]| observed_bottom(7, 3, 1, before, after);
    // The top three looked at, one taken, two put on the bottom.
    assert_eq!(line(&[16, 17, 18, 19, 20], &[19, 20, 18, 16]).unwrap(), "R\t7\t3\t1\t2\t1,0\t16,18\tb");
    // A card from elsewhere goes there too.
    assert_eq!(line(&[16, 17, 18], &[17, 18, 40, 16]).unwrap(), "R\t7\t3\t1\t2\t1,0\t16,40\tb");
    assert_eq!(line(&[16, 17, 18], &[17, 18, 16]), None, "one card");
    // Or all three, in an order that looks like it: the whole library is written as well.
    assert_eq!(observed_whole(7, 3, 1, &[17, 18, 16]).unwrap(), "R\t7\t3\t1\t3\t1,2,0\t16,17,18\tb");
    assert_eq!(observed_whole(7, 3, 1, &[17]), None);
    assert_eq!(observed_whole(7, 3, 1, &[1; 13]), None);
    assert_eq!(line(&[16, 17, 18], &[17, 18]), None, "a draw");
    assert_eq!(line(&[16, 17, 18], &[16, 17, 18]), None);
}

/// The set that pays, with permanents that have several ways, pay more than once or tap each other.
#[test]
fn the_paying_set_counts_each_permanent_once_and_one_way_of_it() {
    let way = |units: &[usize]| PayWay { units: units.to_vec(), taps: true, ..PayWay::default() };
    let perm = |source, creature, ways: Vec<PayWay>| PayPermanent { source, creature, used: false, ways };
    let need = |n: usize| move |u: &[usize]| u.len() >= n;
    // Its own one mana, or two by an ability another object grants: two mana take the second way, one the first.
    let land = |r| perm(r, false, vec![way(&[0]), way(&[1, 2])]);
    assert_eq!(best_units(&[land(16), perm(17, false, vec![way(&[3])])], &need(2)).unwrap(), [1, 2]);
    assert_eq!(best_units(&[land(16)], &need(1)).unwrap(), [0]);
    // The second printed way costs no life.
    let pain = PayWay { pain: 1, ..way(&[0]) };
    assert_eq!(best_units(&[perm(16, false, vec![pain, way(&[1])])], &need(1)).unwrap(), [1]);
    // A cost that taps two other creatures: three times with six creatures, and cheaper than a second land once
    // it has been activated.
    let tapper = |used| {
        let tapping = Some(((20..26).collect(), 2, 1));
        PayPermanent { used, ..perm(20, true, vec![PayWay { units: vec![4, 5, 6], tapping, ..PayWay::default() }]) }
    };
    let lands = || vec![perm(16, false, vec![way(&[0])]), perm(17, false, vec![way(&[1])])];
    let with = |t| [lands(), vec![t]].concat();
    assert_eq!(best_units(&with(tapper(false)), &need(1)).unwrap(), [0]);
    assert_eq!(best_units(&with(tapper(false)), &need(4)).unwrap(), [0, 4, 5, 6]);
    assert_eq!(best_units(&with(tapper(true)), &need(1)).unwrap(), [4, 5, 6]);
    // A creature that taps for mana is not there to be tapped: five mana need both, and only two pairs are left.
    let elf = |r, u| perm(r, true, vec![way(&[u])]);
    assert_eq!(best_units(&[tapper(false), elf(21, 7), elf(22, 8)], &need(4)).unwrap(), [4, 5, 7, 8]);
    assert_eq!(best_units(&[tapper(false), elf(21, 7), elf(22, 8)], &need(5)), None);
}

/// Of two ways of one permanent that cost the same life, the one without a sacrifice pays, then the first printed.
#[test]
fn the_ways_of_a_permanent_are_taken_without_a_sacrifice_first() {
    let way = |unit, sacrifice, index| PayWay { units: vec![unit], taps: true, order: (sacrifice, index), ..PayWay::default() };
    let paid = |ways: Vec<PayWay>| {
        let mut perms = [PayPermanent { source: 16, ways, ..PayPermanent::default() }];
        in_order(&mut perms);
        best_units(&perms, &|u: &[usize]| !u.is_empty()).unwrap()
    };
    assert_eq!(paid(vec![way(0, true, 0), way(1, false, 1)]), [1]);
    assert_eq!(paid(vec![way(0, false, 128), way(1, false, 1), way(2, true, 0)]), [1]);
    let pain = PayWay { pain: 1, ..way(0, false, 0) };
    assert_eq!(paid(vec![pain, way(1, true, 1)]), [1], "the least life comes first");
}

/// With more permanents than every set of can be tried, the smallest set that pays is found all the same.
#[test]
fn a_large_board_pays_by_the_same_rule() {
    let perm = |i: usize, creature, units: Vec<usize>| PayPermanent { source: 16 + i as u16, creature, ways: vec![PayWay { units, taps: true, ..PayWay::default() }], used: false };
    let mut board: Vec<PayPermanent> = (0..18).map(|i| perm(i, i % 2 == 0, vec![i])).collect();
    let pays = |n: usize| move |u: &[usize]| u.len() >= n;
    assert_eq!(best_units(&board, &pays(3)).unwrap(), [1, 3, 5]);
    // All are creatures, and the last makes two: it is the smaller set.
    for p in &mut board {
        p.creature = true;
    }
    board[17].ways[0].units = vec![17, 18];
    assert_eq!(best_units(&board, &pays(2)).unwrap(), [17, 18]);
    assert_eq!(best_units(&board, &pays(3)).unwrap(), [0, 17, 18]);
    // One already activated costs nothing more.
    board[5].used = true;
    assert_eq!(best_units(&board, &pays(1)).unwrap(), [5]);
}

/// The cards discarded are written in the order they went to the graveyard (CR 701.9a).
#[test]
fn discarded_cards_are_written_for_the_other_side_to_follow() {
    let line = |hand: &[u16], yard: &[u16]| observed_discard(7, 3, 1, hand, (yard, &[40]));
    assert_eq!(line(&[16, 17, 18], &[30, 18, 16]).unwrap(), "R\t7\t3\t1\t2\t0,1\t18,16\tc");
    assert_eq!(line(&[16, 17, 18], &[30, u16::MAX]), None);
    // A card with madness is discarded into exile (CR 702.35a); one that lay there before is not.
    let mad = observed_discard(7, 3, 1, &[16, 17, 18], (&[30], &[40, 17]));
    assert_eq!(mad.unwrap(), "R\t7\t3\t1\t1\t0\t17\tc");
}

/// One card shuffled away as the spell that did it arrives (CR 608.2n) leaves as many cards in the graveyard.
#[test]
fn a_card_that_left_a_zone_is_seen_when_another_took_its_place() {
    assert!(any_left(&[1, 2], &[1, 3]));
    assert!(any_left(&[1, 2], &[1]));
    assert!(!any_left(&[1, 2], &[1, 2, 3]));
    assert!(!any_left::<u16>(&[], &[3]));
}

/// Each coin flip is written as an `R … f` side record (CR 705.1, 705.2): `0` for heads / won, `1` for tails / lost.
#[test]
fn coin_flips_are_written_as_f_records() {
    let won = observed_flip(7, 21, 1, true);
    let lost = observed_flip(7, 21, 0, false);
    assert_eq!(won, "R\t7\t21\t1\t1\t0\tf");
    assert_eq!(lost, "R\t7\t21\t0\t1\t1\tf");
    let mut s = Session::new(PolicyName::Fixed, 7, 42, 2, false);
    s.side(&won);
    s.side(&lost);
    let (text, roll) = s.finish(0, 1);
    assert!(text.starts_with(&format!("{won}\n{lost}\n")));
    assert_eq!(roll, Session::new(PolicyName::Fixed, 7, 42, 2, false).finish(0, 1).1);
}

/// A play left out as unpayable is written with what a copy of the game found.
#[test]
fn a_play_left_out_is_written_with_what_the_copy_found() {
    let rec = OptRec { kind: act::CAST, source: 16, ability: 2, kicked: true, ..OptRec::default() };
    assert_eq!(left_out_line(7, 3, 9, 1, &rec, true), format!("N\t7\t3\t9\t1\t{}\t16\t2\t1\t1", act::CAST));
    let plain = OptRec { kicked: false, ..rec };
    assert!(left_out_line(7, 3, 9, 1, &plain, false).ends_with("\t16\t2\t0\t0"));
}

/// A crew cost asks nothing while every creature that helps is needed, and none that does not help is listed.
#[test]
fn a_crew_cost_is_a_choice_only_where_a_creature_can_stay_untapped() {
    assert_eq!(needed_power(&[0, 0, 4], 2), Some(vec![2]));
    assert_eq!(needed_power(&[1, 2, 0], 3), Some(vec![0, 1]));
    assert_eq!(needed_power(&[1, 4], 4), None, "the second alone is enough");
    assert_eq!(needed_power(&[1, 4], 0), None);
    assert_eq!(needed_power(&[0, 0], 1), None);
}

/// A creature of power 0 or less is not listed in a crew pick list, whatever the engine's own list says (CR 107.1b).
#[test]
fn a_crew_pick_list_leaves_out_a_creature_that_adds_nothing() {
    // Three creatures of power 2, 0 and -1 toward 3: only the first is listed, and nothing is picked yet.
    assert_eq!(power_picks(&[2, 0, -1], &[], 3), (vec![true, false, false], false));
    // Two of power 2 and -1 toward 2: the negative creature stays out although the total could spare it.
    assert_eq!(power_picks(&[2, 2, -1], &[0], 2), (vec![false, true, false], true));
}

/// A crew pick list ends without a decision when no creature is left to pick, and lists `DONE` once the powers reach the floor.
#[test]
fn a_crew_pick_list_ends_when_no_creature_is_left() {
    // Every creature picked and the floor reached: nothing to offer, the list is complete (no `DONE` is asked alone).
    assert_eq!(power_picks(&[3, 1], &[0, 1], 3), (vec![false, false], true));
    // The floor reached with one creature left: it is still offered, and `DONE` is listed with it.
    assert_eq!(power_picks(&[3, 1], &[0], 3), (vec![false, true], true));
    // Every creature picked and the floor missed: nothing offered and the list cannot close.
    assert_eq!(power_picks(&[1, 1], &[0, 1], 3), (vec![false, false], false));
}

/// A tap that adds two colours makes one mana of each, not two of either.
#[test]
fn a_yield_of_two_kinds_is_one_unit_of_each() {
    assert_eq!(stated_units(&[1, 0, 1, 0, 0, 0], 1), Some(vec![color_bit(0), color_bit(2)]));
    assert_eq!(stated_units(&[0, 1, 0, 0, 0, 1], 2).unwrap(), [color_bit(1), COLORLESS, color_bit(1), COLORLESS]);
    assert_eq!(stated_units(&[0, 0, 0, 0, 0, 2], 1), None);
    // {1}{B}{B}: a Plains and the land that adds {W}{B} do not pay it, a Swamp and that land do.
    let one = |source, produces| PaySource { source, produces, opt: true, creature: false };
    let both = stated_units(&[1, 0, 1, 0, 0, 0], 1).unwrap();
    let owed = Owed { colored: [0, 0, 2, 0, 0], generic: 1, ..Owed::default() };
    let with = |p| [one(16, color_bit(p)), one(17, both[0]), one(18, both[1])];
    assert!(plan_payment(&owed, &with(0)).is_none());
    assert!(plan_payment(&owed, &with(2)).is_some());
}

/// A mana ability paid with its source's counters, and no other ability that removes some.
#[test]
fn mana_for_counters_is_read_from_the_cost() {
    assert!(pays_with_counters("Remove three brick counters from this artifact: Add {U}{R}. You lose 4 life."));
    assert!(pays_with_counters("{T}: Add {G}.\n{3}, {T}, Remove five mire counters from this land: Add {B}{B}{B}{B}."));
    assert!(!pays_with_counters("{T}: Add {G}.\nRemove six mire counters from this land: Each player mills nine cards."));
}

/// "You may X. If you do, A. Otherwise, B" is an unless ask; without the second part it is a may.
#[test]
fn a_may_with_an_otherwise_is_an_unless() {
    assert!(declining_does_something("As the moon rises, you may tap seven Goats. If you do, gain 9 life. Otherwise, exile five Goats."));
    assert!(!declining_does_something("As the moon rises, you may tap seven Goats. If you do, gain 9 life."));
    assert!(!declining_does_something("You may tap seven Goats. If you do, gain 9 life.\nOtherwise, exile five Goats."));
}

/// A permanent that adds mana whenever another is tapped for some (CR 605.1b, 106.12a).
#[test]
fn more_mana_for_a_tap_is_read_from_the_text() {
    let own_only = "Goats get +5/-1.\nWhenever you tap a Goat for {R}, add {G}{G}{G}.";
    assert!(taps_add_more(own_only));
    assert!(taps_add_more_for(own_only, true));
    assert!(!taps_add_more_for(own_only, false), "controller-only trigger does not add mana for an opponent");
    assert!(taps_add_more("Whenever you tap seven Goats for mana, add {U}{R}."));
    assert!(!taps_add_more("Whenever you tap seven Goats, gain 9 life."));
    let aura_any = "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional one mana of any color.";
    let aura_g = "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.";
    let typed = "Whenever a Crag is tapped for mana, its controller adds an additional {R}.";
    let sym = "Whenever a player taps a land for mana, that player adds one mana of any type that land produced.";
    for text in [aura_any, aura_g, typed, sym] {
        assert!(taps_add_more(text));
        assert!(taps_add_more_for(text, false), "symmetrical or controller-of-land trigger applies for either player");
    }
    assert!(!taps_add_more("Whenever enchanted land is tapped for mana, its controller loses 1 life."));
}

/// Combining probed per-colour yields preserves fixed and any-colour Aura bonuses (CR 605.4a, 106.12a).
#[test]
fn extra_mana_on_tap_pays_priority_and_x() {
    let (w, u, g) = (color_bit(0), color_bit(1), color_bit(4));
    let any = 0b1_1111;
    // Dual {W}/{G} land enchanted with +{G}: makes {W|G} + {G}, never {W}{W}.
    assert_eq!(combine_color_yields(&[vec![w, g], vec![g, g]]), Some(vec![w | g, g]));
    // Dual {W}/{G} land enchanted with +{U} (colour index between W and G): order-independent.
    assert_eq!(combine_color_yields(&[vec![w, u], vec![u, g]]), Some(vec![w | g, u]));
    // Dual {W}/{U} land enchanted with +one mana of any color: makes {W|U} + any.
    assert_eq!(combine_color_yields(&[vec![w, any], vec![u, any]]), Some(vec![w | u, any]));
    // Mana doubler on {W}/{G}: both units vary.
    assert_eq!(combine_color_yields(&[vec![w, w], vec![g, g]]), Some(vec![w | g, w | g]));
    assert_eq!(combine_color_yields(&[vec![w], vec![w, g]]), None);
    // Three white lands, one enchanted with "+one mana of any color" -> 4 mana pays {3}{W} and X=0..=3 for {X}{W}.
    let src = |source, produces| PaySource { source, produces, opt: true, creature: false };
    let plain = [src(16, w), src(17, w), src(18, w)];
    let with_aura = [src(16, w), src(17, w), src(18, w), src(EXTRA_REF + 1, any)];
    let cost_3w = Owed { colored: [1, 0, 0, 0, 0], generic: 3, ..Owed::default() };
    assert!(!has_payable_plan(&cost_3w, &[], &plain, &[], 20));
    assert!(has_payable_plan(&cost_3w, &[], &with_aura, &[], 20));
    let max_x = |srcs: &[PaySource]| {
        (0u32..=6)
            .take_while(|&x| has_payable_plan(&Owed { colored: [1, 0, 0, 0, 0], generic: x, ..Owed::default() }, &[], srcs, &[], 20))
            .last()
            .unwrap()
    };
    assert_eq!(max_x(&plain), 2);
    assert_eq!(max_x(&with_aura), 3);
}

/// A mana ability whose cost taps N untapped creatures is counted at most once per disjoint set of N
/// creatures (grain rule 2: "a permanent is tapped once"; CR 118.3, 601.2g-h, 602.2b, 107.3).
#[test]
fn tap_n_creatures_ability_counts_once_per_set() {
    let (u, r, g) = (color_bit(1), color_bit(3), color_bit(4));
    let any = 0b1_1111;
    let land = |perm, produces| (PaySource { source: perm, produces, opt: true, creature: false }, TapCost { perm, taps_self: true, group: 0, others: None });
    let tapper = |perm, source, produces, group, refs: &[u16], count, each, taps_self| {
        (
            PaySource { source, produces, opt: true, creature: true },
            TapCost { perm, taps_self, group, others: Some((refs.to_vec(), count, each)) },
        )
    };
    let check = |pairs: &[(PaySource, TapCost)], owed: &Owed, filters: &[CostedSource]| {
        let (srcs, taps): (Vec<_>, Vec<_>) = pairs.iter().cloned().unzip();
        has_payable_plan_tapping(owed, &[], &srcs, &taps, filters, 20)
    };
    // 3 green lands + 2 creatures each with "Tap two untapped creatures: Add one mana of any color" -> 4 mana,
    // so {X}{G}{G} pays X = 0..=2 and never X = 3.
    let board = [
        land(16, g),
        land(17, g),
        land(18, g),
        tapper(19, 19, any, 1, &[19, 20], 2, 1, false),
        tapper(20, 20, any, 2, &[19, 20], 2, 1, false),
    ];
    let xgg = |x| Owed { colored: [0, 0, 0, 0, 2], generic: x, ..Owed::default() };
    for x in 0..=2 {
        assert!(check(&board, &xgg(x), &[]), "X={x} should be payable");
    }
    assert!(!check(&board, &xgg(3), &[]), "X=3 would tap the two creatures twice");
    // Even with a costed filter on the board, the two-creature ability is still counted once.
    let filter = CostedSource { source: 30, creature: false, cost: Owed { generic: 1, ..Owed::default() }, yields: vec![u], taps: true, cap: 1 };
    assert!(!check(&board, &Owed { colored: [0, 1, 0, 0, 2], generic: 2, ..Owed::default() }, &[filter]));

    // 4 creatures with two tap-two creatures (2 activations each): at most 2 mana, never 3.
    let four = [
        tapper(19, 19, any, 1, &[19, 20, 21, 22], 2, 1, false),
        tapper(19, EXTRA_REF + 1, any, 1, &[19, 20, 21, 22], 2, 1, false),
        tapper(20, 20, any, 2, &[19, 20, 21, 22], 2, 1, false),
        tapper(20, EXTRA_REF + 2, any, 2, &[19, 20, 21, 22], 2, 1, false),
    ];
    assert!(check(&four, &Owed { generic: 2, ..Owed::default() }, &[]));
    assert!(!check(&four, &Owed { generic: 3, ..Owed::default() }, &[]));

    // 1 tap-two creature + 1 {T}: Add {G} creature: pays {U} or {G}, never {1}{G}.
    let dork = (PaySource { source: 20, produces: g, opt: true, creature: true }, TapCost { perm: 20, taps_self: true, group: 2, others: None });
    let pair = [tapper(19, 19, any, 1, &[19, 20], 2, 1, false), dork];
    assert!(check(&pair, &Owed { colored: [0, 1, 0, 0, 0], ..Owed::default() }, &[]));
    assert!(check(&pair, &Owed { colored: [0, 0, 0, 0, 1], ..Owed::default() }, &[]));
    assert!(!check(&pair, &Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() }, &[]));

    // {T}, Tap an untapped permanent + 1 land: pays {U} or {G}, never {1}{G}.
    let self_and_other = [land(16, g), tapper(20, 20, any, 1, &[16], 1, 1, true)];
    assert!(check(&self_and_other, &Owed { colored: [0, 1, 0, 0, 0], ..Owed::default() }, &[]));
    assert!(check(&self_and_other, &Owed { colored: [0, 0, 0, 0, 1], ..Owed::default() }, &[]));
    assert!(!check(&self_and_other, &Owed { colored: [0, 0, 0, 0, 1], generic: 1, ..Owed::default() }, &[]));

    // Two different-colour tap-two abilities: 2 creatures pay {R} or {U} not {R}{U}; 4 creatures pay {R}{U}.
    let two_diff = [tapper(19, 19, r, 1, &[19, 20], 2, 1, false), tapper(20, 20, u, 2, &[19, 20], 2, 1, false)];
    assert!(check(&two_diff, &Owed { colored: [0, 0, 0, 1, 0], ..Owed::default() }, &[]));
    assert!(check(&two_diff, &Owed { colored: [0, 1, 0, 0, 0], ..Owed::default() }, &[]));
    assert!(!check(&two_diff, &Owed { colored: [0, 1, 0, 1, 0], ..Owed::default() }, &[]));
    let four_diff = [
        tapper(19, 19, r, 1, &[19, 20, 21, 22], 2, 1, false),
        tapper(19, EXTRA_REF + 1, r, 1, &[19, 20, 21, 22], 2, 1, false),
        tapper(20, 20, u, 2, &[19, 20, 21, 22], 2, 1, false),
        tapper(20, EXTRA_REF + 2, u, 2, &[19, 20, 21, 22], 2, 1, false),
    ];
    assert!(check(&four_diff, &Owed { colored: [0, 1, 0, 1, 0], ..Owed::default() }, &[]));
    assert!(!check(&four_diff, &Owed { colored: [0, 1, 0, 1, 0], generic: 1, ..Owed::default() }, &[]));

    // Multi-mana tap-two (2 units per activation) with 4 creatures: pays 4 mana, never 5.
    let multi = [
        tapper(19, 19, g, 1, &[19, 20, 21, 22], 2, 2, false),
        tapper(19, EXTRA_REF + 1, g, 1, &[19, 20, 21, 22], 2, 2, false),
        tapper(19, EXTRA_REF + 2, g, 1, &[19, 20, 21, 22], 2, 2, false),
        tapper(19, EXTRA_REF + 3, g, 1, &[19, 20, 21, 22], 2, 2, false),
        tapper(20, 20, g, 2, &[19, 20, 21, 22], 2, 2, false),
        tapper(20, EXTRA_REF + 4, g, 2, &[19, 20, 21, 22], 2, 2, false),
    ];
    assert!(check(&multi, &Owed { colored: [0, 0, 0, 0, 4], ..Owed::default() }, &[]));
    assert!(!check(&multi, &Owed { colored: [0, 0, 0, 0, 4], generic: 1, ..Owed::default() }, &[]));
}

/// A permanent that adds mana whenever its controller sacrifices one of a kind (CR 605.1b), read from the text.
#[test]
fn more_mana_for_a_sacrifice_is_read_from_the_text() {
    assert_eq!(sacrifice_adds("Whenever you sacrifice an artifact, add {C}."), [("artifact", false, vec![COLORLESS])]);
    assert_eq!(sacrifice_adds("Goats get +5/-1.\nWhenever you sacrifice another creature, add {R}{G}."), [("creature", true, vec![color_bit(3), color_bit(4)])]);
    // The mana after another effect of the same sentence counts; a choice or a condition does not.
    assert_eq!(sacrifice_adds("Whenever you sacrifice an artifact, goats get +5/-1 until dawn and add {R}."), [("artifact", false, vec![color_bit(3)])]);
    assert!(sacrifice_adds("Whenever you sacrifice an artifact, you may tap a Goat and add {R}.").is_empty());
    assert!(sacrifice_adds("Whenever you sacrifice an artifact, draw a card.").is_empty());
    assert!(sacrifice_adds("Whenever you sacrifice an artifact, add {C}. Goats gain 9 life.").is_empty());
    assert!(sacrifice_adds("Whenever an opponent sacrifices a land, add {C}.").is_empty());
}

/// A source that sacrifices itself for one mana, with one listener that adds one more, pays a cost of two alone; the
/// units the source counts are its own and its listener's (canon_mana_objects_tests, the same board).
#[test]
fn a_sacrifice_that_a_listener_adds_to_pays_alone() {
    let way = |units: &[usize]| PayWay { units: units.to_vec(), taps: true, ..PayWay::default() };
    let perm = |source, units: &[usize]| PayPermanent { source, creature: false, used: false, ways: vec![way(units)] };
    let need = |n: usize| move |u: &[usize]| u.len() >= n;
    let own = 1;
    let listened: usize = sacrifice_adds("Whenever you sacrifice an artifact, add {C}.").iter().map(|l| l.2.len()).sum();
    assert_eq!(best_units(&[perm(16, &[0])], &need(2)), None, "its own mana alone does not pay");
    let units: Vec<usize> = (0..own + listened).collect();
    assert_eq!(best_units(&[perm(16, &units)], &need(2)).unwrap(), [0, 1]);
}

/// Modes that cost pawprints and may repeat: the budget and each mode's weight, in printed order (CR 700.2d, 700.2i).
#[test]
fn pawprint_modes_are_read_from_the_text() {
    let text = "Choose up to five {P} worth of modes. You may choose the same mode more than once.\n{P} \u{2014} Make a Goat.\n{P}{P} \u{2014} Exile target Goat.\n{P}{P}{P} \u{2014} Return a Goat.";
    assert_eq!(pawprint_modes(text), Some((5, vec![1, 2, 3])));
    assert_eq!(pawprint_modes("Choose up to five {P} worth of modes.\n{P} \u{2014} Make a Goat."), None, "a mode chosen once only");
    assert_eq!(pawprint_modes("Choose one \u{2014}\n\u{2022} Make a Goat."), None);
}

/// The `C` and `F` records (#5174) are gaussian's own bytes and hash (`gx-oracle` `trace/chars.rs`, the golden line
/// its tests and `test_chars.py` share): entries sorted by ref, no power or toughness off a creature (CR 208.3),
/// colours only W U B R G; side data, and nothing at all with the flag off.
#[test]
fn chars_record_matches_gaussians_golden() {
    let mut rows = [
        perm_chars(0x0102, canon::view_types::LAND, 0, Some(5), Some(5)),
        perm_chars(3, canon::view_types::CREATURE, 0x04 | 0x20, Some(2), Some(-1)),
    ];
    let mut s = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    s.k = 12;
    s.chars(&mut rows);
    assert!(s.lines.is_empty(), "off by default");
    s.trace_chars = true;
    s.chars(&mut rows);
    assert_eq!(s.lines, "C\t3\t12\t5b75765a5c1204e2\nF\t3\t12\t020003000200ffff02040201000000000100\n");
    let roll = s.finish(0, 1).1;
    let mut bare = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    bare.k = 12;
    assert_eq!(roll, bare.finish(0, 1).1, "not in the rolling digest");
    assert_eq!(perm_chars(1, canon::view_types::CREATURE, 0, Some(70_000), None).power, i16::MAX);
}

/// #6039: the verbose `P` record of a sync point is `canon.rs`'s projection bytes (one seat's commander damage
/// row of two zeros, the battlefield entry in its 14 bytes), side data, never in the rolling digest, no `S`; nothing
/// without the verbose flag.
#[test]
fn projection_record_is_side_data_in_canons_layout() {
    use canon::{BattlefieldEntry, Projection, SeatProjection};
    let seat = |life| SeatProjection { life, lost: 0, poison: 0, hand_count: 7, library_count: 33, commander_tax: 0, commander_damage: &[0, 0] };
    let seats = [seat(20), seat(18)];
    let bf = [BattlefieldEntry { obj_ref: 0x0102, controller: 1, tapped: 1, damage: 2, plus_one: 3, minus_one: 0, loyalty: 0, attached_to: canon::REF_NONE }];
    let p = Projection { turn: 3, step: 0, active: 0, priority: 1, seats: &seats, graveyard: &[4, 9], exile: &[], command: &[], battlefield: &bf, stack: &[7] };
    let mut quiet = Session::new(PolicyName::Fixed, 3, 42, 2, false);
    quiet.k = 12;
    quiet.projection(&p);
    assert!(quiet.lines.is_empty(), "off without the verbose flag");
    let mut s = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    s.k = 12;
    s.projection(&p);
    let mut want = vec![0u8; p.byte_len()];
    let n = p.bytes(&mut want);
    let hex: String = want[..n].iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(s.lines, format!("P\t3\t12\t{hex}\n"));
    assert!(!s.lines.contains("S\t"), "no S record");
    let mut bare = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    bare.k = 12;
    assert_eq!(s.finish(0, 1).1, bare.finish(0, 1).1, "not in the rolling digest");
}

/// #6039: the verbose `Y` record is gaussian's `PoolRec` line (one pool field per seat), side data outside the rolling
/// digest; nothing without the verbose flag.
#[test]
fn pool_record_is_side_data_in_gaussians_encoding() {
    let mut quiet = Session::new(PolicyName::Fixed, 3, 42, 2, false);
    quiet.pools("000000\t010000");
    assert!(quiet.lines.is_empty(), "off without the verbose flag");
    let mut s = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    s.k = 12;
    s.pools("000000\t010000");
    assert_eq!(s.lines, "Y\t3\t12\t000000\t010000\n");
    let mut bare = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    bare.k = 12;
    assert_eq!(s.finish(0, 1).1, bare.finish(0, 1).1, "not in the rolling digest");
}

/// #6122: the verbose `L` record is gaussian's `ZonesRec` line (a `hand;library` field per seat), side data outside the
/// rolling digest; nothing without the verbose flag.
#[test]
fn zones_record_is_side_data_in_gaussians_encoding() {
    let mut quiet = Session::new(PolicyName::Fixed, 3, 42, 2, false);
    quiet.zones("1,2;a,b\t;");
    assert!(quiet.lines.is_empty(), "off without the verbose flag");
    let mut s = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    s.k = 12;
    s.zones("1,2;a,b\t;");
    assert_eq!(s.lines, "L\t3\t12\t1,2;a,b\t;\n");
    let mut bare = Session::new(PolicyName::Fixed, 3, 42, 2, true);
    bare.k = 12;
    assert_eq!(s.finish(0, 1).1, bare.finish(0, 1).1, "not in the rolling digest");
}

/// CR 702.22j, 510.1c: an attacker blocked by creatures including one with banding has the defending
/// player divide its combat damage as `DIVISION`, one `ASSIGN` per point, options ascending ref with
/// owner flags and no lethal floor; a trampler offers the defender only once every blocker holds lethal.
#[test]
fn banding_attacker_division_poses_assign_to_defending_player() {
    let at = At { turn: 5, step: step::COMBAT_DAMAGE, active: 0, stack_empty: true };
    // Two blockers of seat 1 listed out of ref order (`0xa1`, `0x9e`); 3 damage, lethal 1 each.
    let div = CombatDivision {
        source: dealt_ref(0, 8),
        damage: 3,
        creatures: vec![(dealt_ref(1, 0x11), Some(1), 1), (dealt_ref(1, 0x0e), Some(1), 1)],
        defender: None,
    };
    let mut s = Session::new(PolicyName::Fixed, 0, 1209675113, 2, true);
    let shares = divide_combat_damage(&mut s, 1, &[div], &at);
    // No lethal floor: fixed policy takes the lowest-ref blocker (`0x9e`, input index 1) for all 3 points.
    assert_eq!(shares, vec![(0, vec![0, 3], 0)]);
    assert_eq!(s.k, 3);
    let d_lines: Vec<&str> = s.lines.lines().filter(|l| l.starts_with("D\t")).collect();
    let o_lines: Vec<&str> = s.lines.lines().filter(|l| l.starts_with("O\t")).collect();
    assert_eq!(d_lines.len(), 3);
    for (k, (d, o)) in d_lines.iter().zip(&o_lines).enumerate() {
        assert_eq!(*d, format!("D\t0\t{k}\t1\t{}\t0000000000000000\t2\t16628b219ac3d438\t0\tc40000009e000002", kind::DIVISION));
        assert_eq!(*o, format!("O\t0\t{k}\tc40000009e000002,c4000000a1000002"));
    }
    // Trample + banding (CR 702.19b, 702.22j): the attacked seat is offered only after every blocker holds lethal.
    let trample = CombatDivision {
        source: dealt_ref(0, 8),
        damage: 4,
        creatures: vec![(dealt_ref(1, 0), Some(1), 2)],
        defender: Some(OptRec { kind: act::ASSIGN, target: seat_ref(1), owner: None, ..OptRec::default() }),
    };
    let mut st = Session::new(PolicyName::Fixed, 0, 42, 2, true);
    let tshares = divide_combat_damage(&mut st, 1, &[trample], &at);
    // Points 1-2 forced on the blocker (elided); points 3-4 offer seat 1 (sorts first) and the blocker.
    assert_eq!(tshares, vec![(0, vec![2], 2)]);
    assert_eq!((st.k, st.elided), (2, 2));
}

/// CR 702.22k, 510.1d: a blocker blocking creatures including one with banding has the attacking
/// player divide its combat damage as `DIVISION`, one `ASSIGN` per point, options ascending ref with
/// owner flags and no lethal floor; multiple divisions pose source by source in ascending ref.
#[test]
fn banding_blocker_division_poses_assign_to_attacking_player() {
    let at = At { turn: 5, step: step::COMBAT_DAMAGE, active: 0, stack_empty: true };
    // Blocker `0x90` blocking attackers `0x11` and `0x10` (listed out of ref order), 3 damage, lethal 2 each.
    let div = CombatDivision {
        source: dealt_ref(1, 0),
        damage: 3,
        creatures: vec![(dealt_ref(0, 1), Some(0), 2), (dealt_ref(0, 0), Some(0), 2)],
        defender: None,
    };
    let mut s = Session::new(PolicyName::Fixed, 0, 7, 2, true);
    let shares = divide_combat_damage(&mut s, 0, &[div], &at);
    // No lethal floor: all 3 points go to `0x10` (input index 1).
    assert_eq!(shares, vec![(0, vec![0, 3], 0)]);
    assert_eq!(s.k, 3);
    let d_lines: Vec<&str> = s.lines.lines().filter(|l| l.starts_with("D\t")).collect();
    let o_lines: Vec<&str> = s.lines.lines().filter(|l| l.starts_with("O\t")).collect();
    assert_eq!(d_lines.len(), 3);
    for (k, (d, o)) in d_lines.iter().zip(&o_lines).enumerate() {
        assert_eq!(*d, format!("D\t0\t{k}\t0\t{}\t0000000000000000\t2\t3808b076b0822b42\t0\tc400000010000001", kind::DIVISION));
        assert_eq!(*o, format!("O\t0\t{k}\tc400000010000001,c400000011000001"));
    }
    // Two divisions for the same seat pose in ascending source ref order (matching gaussian's `plan_step_divisions`).
    let hi = CombatDivision {
        source: dealt_ref(1, 2),
        damage: 1,
        creatures: vec![(dealt_ref(0, 2), Some(0), 2), (dealt_ref(0, 3), Some(0), 2)],
        defender: None,
    };
    let lo = CombatDivision {
        source: dealt_ref(0, 5),
        damage: 1,
        creatures: vec![(dealt_ref(1, 4), Some(1), 2), (dealt_ref(1, 5), Some(1), 2)],
        defender: None,
    };
    let mut sm = Session::new(PolicyName::Fixed, 0, 7, 2, true);
    let mshares = divide_combat_damage(&mut sm, 0, &[hi, lo], &at);
    assert_eq!(mshares, vec![(1, vec![1, 0], 0), (0, vec![1, 0], 0)]);
    let os: Vec<&str> = sm.lines.lines().filter(|l| l.starts_with("O\t")).collect();
    assert_eq!(os[0], "O\t0\t0\tc400000094000002,c400000095000002", "lower-ref source posed first");
    assert_eq!(os[1], "O\t0\t1\tc400000012000001,c400000013000001", "higher-ref source posed second");
    // Random picks still map back through sorted canonical options to the caller's creature indices.
    let rand_div = CombatDivision {
        source: dealt_ref(1, 0),
        damage: 5,
        creatures: vec![(dealt_ref(0, 1), Some(0), 2), (dealt_ref(0, 0), Some(0), 2)],
        defender: None,
    };
    let mut sr = Session::new(PolicyName::Random, 0, 1209675113, 2, false);
    let rshares = divide_combat_damage(&mut sr, 0, &[rand_div], &at);
    assert_eq!(sr.k, 5);
    assert_eq!(rshares[0].1.iter().sum::<u32>(), 5);
    assert_eq!(rshares[0].2, 0);
}

#[test]
fn alike_forms_follow_gaussian_stateless() {
    let exile = "If a creature would die, instead exile it. When you do, create a 1/1 token.";
    let plain = ReplShape { hint: "prevents all of the damage", ..ReplShape::default() };
    assert!(repl_stateless(&plain), "a plain effect is not asked");
    // Form ADD: "those tokens plus an additional token" (CR 614.1a, 616.1).
    assert!(repl_stateless(&ReplShape { hint: "adds a token", plus: true, ..plain }), "an additional-token rider is not asked");
    // Form EXILE_RIDER: exile, and a token made on it (CR 614.6).
    let rider = ReplShape { hint: exile, zone_change: true, then: true, ..plain };
    assert!(repl_stateless(&rider), "a token rider made on exile is not asked");
    // Still asked: "you may", damage, one that is not a token rider, a rider with an after, plus with a rider.
    assert!(!repl_stateless(&ReplShape { optional: true, ..rider }));
    assert!(!repl_stateless(&ReplShape { hint: "adds damage", damage: true, ..plain }));
    assert!(!repl_stateless(&ReplShape { hint: "exile it instead, then sacrifice a land", zone_change: true, then: true, ..plain }));
    assert!(!repl_stateless(&ReplShape { hint: "creates a token instead of the draw", then: true, ..plain }), "not an exile");
    assert!(!repl_stateless(&ReplShape { afterward: true, ..rider }));
    assert!(!repl_stateless(&ReplShape { plus: true, ..rider }));
}

/// An exile whose hint leaves the token out is read from the card's text: only a token, and nothing else, follows (CR 616.1).
#[test]
fn a_token_rider_is_read_from_the_text() {
    let text = "Haste\nIf a creature you own would die, exile it instead. When you do, create a 1/1 red Goblin creature token.";
    let rider = ReplShape { hint: "exiles it and makes a Goblin", text, zone_change: true, then: true, ..ReplShape::default() };
    assert!(repl_stateless(&rider));
    for other in [
        "If a creature you own would die, exile it instead. When you do, create a 1/1 red Goblin creature token and you lose 1 life.",
        "If a creature you own would die, exile it instead. When you do, create a Food token. Sacrifice this creature.",
        "If a creature you own would die, exile it instead. When you do, draw a card.",
        "If a creature you own would die, exile it instead. When you do, create a Food token.\nIf you would draw a card, skip that draw instead.",
        "",
    ] {
        assert!(!repl_stateless(&ReplShape { text: other, ..rider }), "{other}");
    }
    assert!(!repl_stateless(&ReplShape { optional: true, ..rider }));
}

/// Of the shields one source made, only those that may apply to the damaged player are compared (CR 615.7, 616.1).
#[test]
fn a_shield_of_another_is_no_difference() {
    let on = |to: &str| format!("Prevention {{ card: CardId(7), index: 0, to: {to}, shield: Next(1) }}");
    assert!(guards_another(&on("Object(ObjectId(23))"), 0));
    assert!(guards_another(&on("Player(PlayerId(1))"), 0));
    assert!(!guards_another(&on("Player(PlayerId(0))"), 0));
    assert!(guards_another(&on("Player(PlayerId(10))"), 1), "player 10 is not player 1");
    assert!(!guards_another(&on("None"), 0), "one that guards anything may apply too");
}

/// The texts whose own entering effect can be told to change nothing (CR 614.1c, 614.1d, 616.1); any other is asked.
#[test]
fn own_entry_reads_only_a_lone_clause() {
    use OwnEntry::*;
    for (text, want) in [
        ("Trample\nThis creature enters with X +1/+1 counters on it.", Some(XCounters)),
        ("This creature enters with X +1/+1 counters on it, where X is your life total.", None),
        ("This creature enters with X +1/+1 counters on it. If X is 5 or more, draw a card.", None),
        ("This creature enters with two +1/+1 counters on it.", None),
        ("This land enters tapped unless you control a Forest.\n{T}: Add {G}.", Some(TappedUnless)),
        ("This land enters tapped unless you pay 2 life.", None),
        ("This land enters tapped.", None),
        ("As this land enters, choose a color.\nThis land enters tapped unless you control a Forest.", None),
        ("This creature enters with X +1/+1 counters on it.\nThis creature enters tapped.", None),
        ("Draw a card.", None),
    ] {
        assert_eq!(own_entry(text), want, "{text}");
    }
}

/// CR 508.1e, 702.22c, 702.22d: the attacking band choice poses `PICK` (ref, owner flag) per possible
/// bandmate plus `DONE`, purpose `0`, sorted ascending ref, matching `band-pick` in `decisions.tsv`.
#[test]
fn band_pick_matches_golden_row() {
    let at = At { turn: 4, step: step::DECLARE_ATTACKERS, active: 0, stack_empty: true };
    let recs = [
        OptRec { kind: act::PICK, source: dealt_ref(0, 2), owner: Some(0), ..OptRec::default() },
        OptRec { kind: act::PICK, source: dealt_ref(0, 1), owner: Some(0), ..OptRec::default() },
        OptRec::new(act::DONE),
    ];
    let mut s = Session::new(PolicyName::Fixed, 0, 42, 2, true);
    // Fixed picks the lowest canonical option (`0x11`, input index 1).
    let chosen = s.decide(0, kind::CHOOSE, 0, &recs, &at);
    assert_eq!(chosen, Some(1));
    let d = s.lines.lines().find(|l| l.starts_with("D\t")).expect("D row");
    let o = s.lines.lines().find(|l| l.starts_with("O\t")).expect("O row");
    assert_eq!(
        d,
        format!("D\t0\t0\t0\t{}\t0000000000000000\t3\t22ad82d83da24be8\t0\tb000110000000001", kind::CHOOSE)
    );
    assert_eq!(o, "O\t0\t0\tb000110000000001,b000120000000001,f000000000000000");
    // A single-option closing `DONE` (when no more bandmates fit) is elided (grain rule 3).
    let elided_before = s.elided;
    assert_eq!(s.decide(0, kind::CHOOSE, 0, &[OptRec::new(act::DONE)], &at), Some(0));
    assert_eq!(s.elided, elided_before + 1);
    assert_eq!(s.k, 1);
}

/// CR 614.1, 616.1, 702.52a, 121.6: lone optional replacement poses `[REPLACE, DONE]`,
/// multiple optional replacements pose `[REPLACE..., DONE]` ascending, and mixed omits `DONE`.
#[test]
fn optional_replacement_poses_replace_and_done() {
    let at = At { turn: 3, step: step::DRAW, active: 0, stack_empty: true };
    let mut s = Session::new(PolicyName::Fixed, 0, 1209674322, 2, true);
    assert_eq!(decide_replace(&mut s, 0, &[(dealt_ref(0, 0), Some(0))], seat_ref(0), true, &at), Some(0));
    assert_eq!(s.lines.lines().find(|l| l.starts_with("D\t")).unwrap(), format!("D\t0\t0\t0\t{}\t0000000000000000\t2\t8be23b7af2af63b1\t0\tc700100000000001", kind::REPLACE));
    assert_eq!(s.lines.lines().find(|l| l.starts_with("O\t")).unwrap(), "O\t0\t0\tc700100000000001,f000000000000000");

    let cands = [(dealt_ref(0, 1), Some(0)), (dealt_ref(0, 0), Some(0))];
    let mut sm = Session::new(PolicyName::Fixed, 0, 1209675285, 2, true);
    assert_eq!(decide_replace(&mut sm, 0, &cands, seat_ref(0), true, &at), Some(1));
    assert_eq!(sm.lines.lines().find(|l| l.starts_with("D\t")).unwrap(), format!("D\t0\t0\t0\t{}\t0000000000000000\t3\t2c7620eddc79152a\t0\tc700100000000001", kind::REPLACE));
    assert_eq!(sm.lines.lines().find(|l| l.starts_with("O\t")).unwrap(), "O\t0\t0\tc700100000000001,c700110000000001,f000000000000000");

    let mut sr = Session::new(PolicyName::Random, 0, 1209675859, 2, true);
    assert!((0..16).any(|_| decide_replace(&mut sr, 1, &[(dealt_ref(1, 1), Some(1))], seat_ref(1), true, &at).is_none()));

    let mut sx = Session::new(PolicyName::Fixed, 0, 7, 2, true);
    assert_eq!(decide_replace(&mut sx, 0, &cands, seat_ref(0), false, &at), Some(1));
    assert_eq!(sx.lines.lines().find(|l| l.starts_with("O\t")).unwrap(), "O\t0\t0\tc700100000000001,c700110000000001");
}

/// CR 614.1, 616.1, 702.52a: `PendingReplace` consumes follow-up `May` / `ChooseReplacement` prompts.
#[test]
fn pending_replace_consumes_apply_and_decline_followups() {
    let mut slot = Some(PendingReplace::Apply { seat: 0, source: 11u32 });
    assert_eq!(PendingReplace::take_may(&mut slot, 0, 11), Some(true));
    assert_eq!((slot, PendingReplace::take_may(&mut None, 0, 11)), (None, None));

    let mut slot = Some(PendingReplace::Decline { seat: 0, remaining: vec![10u32, 11, 12] });
    assert_eq!(PendingReplace::take_may(&mut slot, 0, 10), Some(false));
    assert_eq!(PendingReplace::take_choose(&mut slot, 0, &[11, 12]), Some(0));
    assert_eq!(PendingReplace::take_may(&mut slot, 0, 11), Some(false));
    assert_eq!(PendingReplace::take_may(&mut slot, 0, 12), Some(false));
    assert_eq!(slot, None);

    let mut stale = Some(PendingReplace::Apply { seat: 0, source: 11u32 });
    assert_eq!(PendingReplace::take_may(&mut stale, 1, 11), None);
    assert_eq!(stale, None);
}

/// CR 702.52a, 121.6: optional draw-replacement text matcher recognizes dredge keywords and
/// single-sentence optional draw replacements while excluding grants, mandatory replacements and draws.
#[test]
fn optional_draw_replacement_matcher_is_narrow() {
    assert!(is_optional_draw_replacement("Dredge 3 (If you would draw a card, you may mill three cards instead.)"));
    assert!(is_optional_draw_replacement("This land enters tapped.\n{T}: Add {B}.\nDredge 2"));
    assert!(is_optional_draw_replacement("Flying, dredge 5"));
    assert!(is_optional_draw_replacement("If you would draw a card, you may skip that draw instead."));
    assert!(is_optional_draw_replacement("If you would draw a card, you may put a study counter on this enchantment instead."));
    assert!(is_optional_draw_replacement("If you would draw a card during your draw step, instead you may skip that draw."));
    assert!(!is_optional_draw_replacement("Land cards in your graveyard have dredge 2."));
    assert!(!is_optional_draw_replacement("If you would draw a card, exile the top two cards instead. You may play those cards this turn."));
    assert!(!is_optional_draw_replacement("You may draw a card."));
    assert!(!is_optional_draw_replacement("Whenever you draw a card, you may gain 1 life."));
}

/// A source whose mana ability sacrifices itself is counted at most once, and never when the cost being paid
/// sacrifices that same permanent (CR 601.2g-h, 602.2b); a non-sacrificing mana ability of that permanent
/// still counts (grain rule 2).
#[test]
fn self_sacrificing_source_not_counted_twice_or_with_own_sacrifice() {
    let any = 0b1_1111;
    let tok = |source| PaySource { source, produces: any, opt: true, creature: false };
    let two = Owed { generic: 2, ..Owed::default() };
    let one = Owed { generic: 1, ..Owed::default() };
    let check = |owed: &Owed, srcs: &[PaySource], self_sac: &[bool], sacrificed: Option<u16>| {
        let keep = sources_without_double_sacrifice(srcs, self_sac, sacrificed);
        let kept: Vec<PaySource> = srcs.iter().zip(keep).filter(|(_, k)| *k).map(|(&s, _)| s).collect();
        has_payable_plan(owed, &[], &kept, &[], 20)
    };
    // Two self-sacrificing tokens paying `{2}, Sacrifice this artifact` on token 0x4000: only 0x4001 pays mana.
    let pair = [tok(0x4000), tok(0x4001)];
    assert!(!check(&two, &pair, &[true, true], Some(0x4000)));
    assert!(check(&two, &pair, &[true, true], None));
    // One self-sacrificing token listed twice counts at most once (cannot pay `{2}`).
    let dup = [tok(0x4000), tok(0x4000)];
    assert!(!check(&two, &dup, &[true, true], None));
    // A single 2-mana self-sacrificing activation (`EXTRA_REF`) pays `{2}` for another cost, never its own sacrifice.
    let double_sac = [tok(0x4000), PaySource { source: EXTRA_REF + 1, ..tok(0x4000) }];
    assert!(check(&two, &double_sac, &[true, true], None));
    assert!(!check(&two, &double_sac, &[true, true], Some(0x4000)));
    // Grain rule 2: a permanent that taps without sacrificing itself still pays before its own sacrifice cost.
    let rock = PaySource { source: 0x10, produces: COLORLESS, opt: true, creature: false };
    assert!(check(&two, &[rock, tok(0x4001)], &[false, true], Some(0x10)));
    // On one permanent with both `{T}: Add {C}` and `{T}, Sacrifice this: Add {R}{R}`, its own sacrifice keeps only `{T}`.
    let mixed = [rock, PaySource { source: 0x10, produces: color_bit(3), opt: true, creature: false }, PaySource { source: EXTRA_REF + 1, produces: color_bit(3), opt: true, creature: false }];
    assert!(!check(&two, &mixed, &[false, true, true], Some(0x10)));
    assert!(check(&one, &mixed, &[false, true, true], Some(0x10)));
}

#[test]
fn a_static_free_hand_permission_is_the_first_alternative_cost() {
    // #6022: CR 118.9, 601.2b. The glue encodes such a cast as `CAST` with `x = 1`, as gaussian's `FREE_HAND` does.
    assert!(grants_free_hand_cast("You may cast spells from your hand without paying their mana costs."));
    assert!(grants_free_hand_cast("Flash. You may cast spells from your hand without paying their mana costs."));
    assert!(!grants_free_hand_cast("When this enters, you may cast a spell from your hand without paying its mana cost."));
    assert!(!grants_free_hand_cast("You may cast spells from your graveyard by paying life."));
}

/// CR 601.2b-c, 602.2b, 107.3, 700.2c: an `X` announcement filters mana-payable values against the
/// pending announcement's bounds and whether each `X` stands with the chosen mode's required targets;
/// a lone standing value (`[0]` with zero legal targets) elides in `Session::decide`.
#[test]
fn standing_x_values_caps_and_elides_at_announcement() {
    let mana_8: Vec<u32> = (0..=8).collect();
    // Mode 0 ("destroy X target ..."): 3 legal targets, so X > 3 rolls back / lacks candidates.
    let kept = standing_x_values(&mana_8, 0, u32::MAX, |x| x <= 3);
    assert_eq!(kept, Some(vec![0, 1, 2, 3]));
    // Zero legal targets: only X = 0 stands, so the announcement elides (no D line).
    let zero = standing_x_values(&[0, 1], 0, u32::MAX, |x| x == 0).unwrap();
    assert_eq!(zero, [0]);
    let recs: Vec<OptRec> = zero.iter().map(|&x| OptRec { kind: act::NUMBER, mode: x as u16, ..OptRec::default() }).collect();
    let at = At { turn: 2, step: step::PRECOMBAT_MAIN, active: 0, stack_empty: true };
    let mut s = Session::new(PolicyName::Fixed, 0, 1, 2, false);
    assert_eq!(s.decide(0, kind::CHOOSE, purpose_of(act::CAST, dealt_ref(0, 3), Some(0)), &recs, &at), Some(0));
    assert_eq!((s.k, s.elided), (0, 1));
    // Mode 1 (fixed single target, e.g. gain twice X life) or "up to X target" (CR 115.6): every payable X stands.
    assert_eq!(standing_x_values(&mana_8, 0, u32::MAX, |_| true), Some(mana_8.clone()));
    // Announcement bounds `least..=most` drop out-of-range values before probing `stands`.
    let mut probed = Vec::new();
    let bounded = standing_x_values(&mana_8, 1, 4, |x| {
        probed.push(x);
        x != 3
    });
    assert_eq!(probed, [1, 2, 3, 4]);
    assert_eq!(bounded, Some(vec![1, 2, 4]));
    // None stand (e.g. X >= 1 required with zero targets, or X-MV discard with no matching card in hand): `None`.
    assert_eq!(standing_x_values(&[0, 1, 2], 1, u32::MAX, |_| false), None);
    // Still says no: spell of MV 1 on stack, hand holds only MVs [0, 2, 5] -> no X stands (option dropped).
    let hand_mvs = [0u32, 2, 5];
    let stack_mv = 1u32;
    assert_eq!(standing_x_values(&[0, 1, 2, 5], 0, 5, |x| x == stack_mv && hand_mvs.contains(&x)), None);
    // With an MV 1 card in hand, X = 1 stands and is the sole value.
    let hand_with_1 = [0u32, 1, 5];
    assert_eq!(standing_x_values(&[0, 1, 2, 5], 0, 5, |x| x == stack_mv && hand_with_1.contains(&x)), Some(vec![1]));
}

/// CR 115.3, 601.2c: `target_excludes_earlier` identifies later "other target" / "another target" / "third target"
/// instances while ignoring independent "target" instances, reminder text, quoted abilities and non-slot references.
#[test]
fn target_excludes_earlier_matches_other_and_another_instances() {
    let main_phase = "Exile target artifact or enchantment. If you cast this spell during your main phase, you may exile up to one other target artifact or enchantment.";
    assert!(!target_excludes_earlier(main_phase, 0));
    assert!(target_excludes_earlier(main_phase, 1));
    assert!(!target_excludes_earlier(main_phase, 2));

    let fight = "Target creature you control fights another target creature.";
    assert!(!target_excludes_earlier(fight, 0));
    assert!(target_excludes_earlier(fight, 1));

    let three = "Deal 1 damage to any target, 2 damage to another target, and 3 damage to a third target.";
    assert!(!target_excludes_earlier(three, 0));
    assert!(target_excludes_earlier(three, 1));
    assert!(target_excludes_earlier(three, 2));

    let two_others = "Until end of turn, target creature gets +3/+3, up to one other target creature gets +2/+2, and up to one other target creature gets +1/+1.";
    assert!(!target_excludes_earlier(two_others, 0));
    assert!(target_excludes_earlier(two_others, 1));
    assert!(target_excludes_earlier(two_others, 2));

    let mixed = "Target creature you control and up to one other target creature you control each deal damage equal to their power to target creature you don't control.";
    assert!(!target_excludes_earlier(mixed, 0));
    assert!(target_excludes_earlier(mixed, 1));
    assert!(!target_excludes_earlier(mixed, 2));

    // Independent "target" instances may choose the same object twice (CR 115.3).
    let indep = "Target creature gets +2/+0 until end of turn. Target creature gains first strike until end of turn.";
    assert!(!target_excludes_earlier(indep, 0));
    assert!(!target_excludes_earlier(indep, 1));

    // Reminder text, quoted granted abilities, non-slot "each target", line boundaries and slot 0 never trigger.
    let escape = "Exile target card from a graveyard. Escape—{3}{B}, Exile five other cards from your graveyard. (You may cast this card from your graveyard; other target text in parens is ignored.)";
    assert!(!target_excludes_earlier(escape, 0));
    assert!(!target_excludes_earlier(escape, 1));

    let strive = "Strive — This spell costs {G} more to cast for each target beyond the first.\nUntil end of turn, any number of target creatures each get +1/+1 and gain \"{T}: This creature fights another target creature.\"";
    assert!(!target_excludes_earlier(strive, 0));
    assert!(!target_excludes_earlier(strive, 1));

    assert!(!target_excludes_earlier("Split second\nTarget creature gets +5/+5.", 0));
    assert!(!target_excludes_earlier("When this creature enters, another target creature gets +1/+1.", 0));
    assert!(!target_excludes_earlier("Choose target card in a graveyard other than a basic land card.", 0));
}

/// CR 115.5, 115.3, 601.2c: `filter_cast_targets` drops the spell itself and, when an instance says
/// "other"/"another", drops targets already chosen for earlier instances (leaving an optional second
/// target unasked when no candidate remains).
#[test]
fn filter_cast_targets_drops_self_and_earlier_other_targets() {
    let spell = dealt_ref(0, 0x0d);
    let a = dealt_ref(0, 0x02);
    let b = dealt_ref(1, 0x0b);

    // CR 115.5: the spell itself is dropped from its own target list.
    assert_eq!(filter_cast_targets(&[Some(a), Some(spell), Some(b)], Some(spell), &[], false), vec![true, false, true]);
    // Unencodable `None` candidates stay for F4; `None` / `REF_NONE` self_ref drops nothing.
    assert_eq!(filter_cast_targets(&[Some(a), None], Some(spell), &[], false), vec![true, true]);
    assert_eq!(filter_cast_targets(&[Some(a), Some(spell)], Some(canon::REF_NONE), &[], false), vec![true, true]);

    // CR 115.3, 601.2c: "other target" drops earlier chosen object and player targets; independent target keeps them.
    let p1 = seat_ref(1);
    assert_eq!(filter_cast_targets(&[Some(a), Some(b)], Some(spell), &[a], true), vec![false, true]);
    assert_eq!(filter_cast_targets(&[Some(a), Some(b)], Some(spell), &[a], false), vec![true, true]);
    assert_eq!(filter_cast_targets(&[Some(p1), Some(b)], Some(spell), &[p1], true), vec![false, true]);

    // When the sole candidate was already chosen for slot 0, slot 1 ("up to one other target") has none left -> elided.
    let keep = filter_cast_targets(&[Some(b)], Some(spell), &[b], true);
    assert_eq!(keep, vec![false]);
    let left: Vec<u16> = [b].into_iter().zip(keep).filter_map(|(r, k)| k.then_some(r)).collect();
    assert!(left.is_empty());
}

#[test]
fn station_threshold_names_the_striation_an_ability_is_printed_under() {
    // CR 702.184a, 721.2a: the station line first, then striations; every line after a "N+ |" line belongs to it.
    let text = "{T}: Add {B}.\nStation (Tap another Goat you control: Put charge counters on this.)\n8+ | Flying\n{1}{R}: This gets +2/+0 until end of turn.\n12+ | {B}, Pay 2 life: Draw a card.";
    assert_eq!(station_threshold(text, 0), None, "the station line is under no striation");
    assert_eq!(station_threshold(text, 1), Some(8), "an ability under 8+");
    assert_eq!(station_threshold(text, 2), Some(12), "the next striation's own line");
    assert_eq!(station_threshold(text, 3), None, "past the end");
    let plain = "{1}, {T}: Draw a card.";
    assert_eq!(station_threshold(plain, 0), None, "one above any striation");
}

/// `canon.rs`, grain rule 2: a land with "{T}: add" and "sacrifice this: add" can be tapped and then sacrificed (CR
/// 601.2g, 605.1a, #6602). It is asked for both only after no set that uses each one way pays.
#[test]
fn a_land_tapped_and_then_sacrificed_is_one_source_with_two_units() {
    let way = |unit: usize, sacrifice: bool| PayWay { units: vec![unit], taps: !sacrifice, order: (sacrifice, u32::from(sacrifice)), ..PayWay::default() };
    let land = |source: u16, tap: usize| PayPermanent { source, ways: vec![way(tap, false), way(tap + 1, true)], ..PayPermanent::default() };
    let need = |n: usize| move |u: &[usize]| u.len() >= n;
    let lands = [land(16, 0), land(17, 2)];
    assert_eq!(best_units(&lands, &need(2)).unwrap(), [0, 2]);
    assert_eq!(best_units(&lands, &need(3)), None);
    let best = |lands: &[PayPermanent], tapped: &[u16], n: usize| best_units_once(lands.to_vec(), tapped, &mut false, &need(n));
    assert_eq!(best(&lands, &[], 2).unwrap(), [0, 2]);
    assert_eq!(best(&lands, &[], 3).unwrap(), [0, 2, 3]);
    assert_eq!(best(&lands, &[], 4).unwrap(), [0, 1, 2, 3]);
    assert_eq!(best(&lands, &[], 5), None);
    // After the first tap: land 16 can only be sacrificed now, and is not while another land pays.
    let sacrifice = PayPermanent { source: 16, used: true, ways: vec![way(0, true)], ..PayPermanent::default() };
    let left = [sacrifice, land(17, 1)];
    assert_eq!(best(&left, &[16], 1).unwrap(), [1]);
    // Three from two such lands is 16 tapped and 17 both ways: that stays the plan after the first tap.
    let left = [left[0].clone(), land(17, 1)];
    assert_eq!(best(&left, &[16], 2).unwrap(), [1, 2]);
    // Two lands used both ways are a smaller set than three, and stay the plan after the first of them is tapped.
    let gone = PayPermanent { source: 16, ways: vec![way(4, true)], ..PayPermanent::default() };
    let lands = [land(14, 0), gone.clone(), land(17, 2)];
    assert_eq!(best(&lands, &[], 4).unwrap(), [0, 1, 2, 3]);
    let sacrifice = PayPermanent { source: 14, used: true, ways: vec![way(1, true)], ..PayPermanent::default() };
    assert_eq!(best(&[sacrifice, gone.clone(), land(17, 2)], &[14], 3).unwrap(), [1, 2, 3]);
    // And after it is sacrificed too: the land left is still used both ways, though two lands could now pay one way each.
    let mut both = false;
    assert_eq!(best_units_once(lands.to_vec(), &[], &mut both, &need(4)).unwrap(), [0, 1, 2, 3]);
    assert!(both, "no set of one way each paid");
    let left = [gone, land(17, 2)];
    assert_eq!(best_units_once(left.to_vec(), &[], &mut both, &need(2)).unwrap(), [2, 3]);
    assert_eq!(best(&left, &[], 2).unwrap(), [4, 2], "a payment that begins here uses each one way");
    // A set that pays one way each leaves the mark alone.
    let mut both = false;
    assert_eq!(best_units_once(left.to_vec(), &[], &mut both, &need(1)).unwrap(), [4]);
    assert!(!both);
    let mut plain = vec![PayPermanent { source: 16, ways: vec![way(0, false)], ..PayPermanent::default() }];
    assert!(!tapped_then_sacrificed(&mut plain));
}

/// The ability a planned tap activates: a land with "add {C}" and "add {C}{C}, only for colourless spells" (CR 106.6)
/// taps for the first where the second pays nothing here, though the second adds more (#6122).
#[test]
fn a_planned_tap_uses_an_ability_whose_mana_pays() {
    let way = |adds| TapWay { sacrifices: false, pays: true, makes: true, adds };
    assert_eq!(way_to_tap(&[way(1), TapWay { pays: false, ..way(2) }]), Some(0));
    assert_eq!(way_to_tap(&[way(1), way(2)]), Some(1), "the plan counts on all its units");
    assert_eq!(way_to_tap(&[way(1), way(1)]), Some(0), "the first");
    assert_eq!(way_to_tap(&[TapWay { makes: false, ..way(2) }, way(1)]), Some(1));
    assert_eq!(way_to_tap(&[TapWay { sacrifices: true, ..way(3) }, TapWay { makes: false, ..way(1) }]), Some(1));
    assert_eq!(way_to_tap(&[TapWay { pays: false, ..way(2) }]), Some(0), "the only one there is");
    assert_eq!(way_to_tap(&[]), None);
}

/// Floating mana a payment has no use for pays only a costed source's own cost (CR 601.2g, 605.3a, #3906).
#[test]
fn idle_floating_mana_pays_only_a_filter() {
    let listed = [PaySource { source: POOL_REF, produces: color_bit(0), opt: true, creature: false }];
    let idle = idle_floats(&[2, 0, 0, 1, 0, 0], &listed);
    assert_eq!(idle.iter().map(|s| (s.source, s.produces, s.opt)).collect::<Vec<_>>(), [(POOL_REF, color_bit(0) | FOR_COSTS, false), (POOL_REF, color_bit(3) | FOR_COSTS, false)]);
    assert!(idle_floats(&[1, 0, 0, 0, 0, 0], &listed).is_empty());
}

/// #6129: the legend rule is answered in silence only where every card asked about is the land of that issue; a pair with
/// another card, or of another card, is posed. Each use is a `J` record. (`parity/test_game_labels.py` checks the
/// table against gaussian's card data.)
#[test]
fn only_the_known_land_is_taken_out_of_the_legend_rule() {
    let land = KNOWN_FAULTS.iter().find(|f| f.issue == 6129).unwrap().card;
    let other = card_name_key("Some Legend");
    assert!(legend_rule_misread([land, land].into_iter()));
    for cards in [&[land, other][..], &[other, land], &[other, other], &[]] {
        assert!(!legend_rule_misread(cards.iter().copied()), "{cards:?}");
    }
    assert!(!known_fault(6130, land), "one fault of a card is no other");
    assert_eq!(worked_round_line(3, 7, 6129, 1, 160), "J\t3\t7\t6129\t1\t160");
}

/// #6130: one generic mana is added for the card of that issue, and only while partner B's cost is exactly one short: a cost
/// it has put right, or got wrong in another way, is taken as it is, and so is every other card's.
#[test]
fn only_the_known_creature_costs_one_generic_more() {
    let creature = KNOWN_FAULTS.iter().find(|f| f.issue == 6130).unwrap().card;
    let black = [0, 0, 2, 0, 0, 0];
    assert_eq!(generic_short(creature, 3, &black), 1);
    for (card, generic, symbols) in [
        (creature, 4, black),
        (creature, 2, black),
        (creature, 3, [0, 0, 1, 0, 0, 0]),
        (creature, 3, [0, 0, 2, 0, 0, 1]),
        (card_name_key("Some Creature"), 3, black),
        (KNOWN_FAULTS[0].card, 3, black),
    ] {
        assert_eq!(generic_short(card, generic, &symbols), 0, "{generic} {symbols:?}");
    }
}

/// #6122: a play taken back is one `T` line that says who took it back and what was asked in between; a play that was
/// made writes nothing.
#[test]
fn a_play_taken_back_is_one_line_with_the_questions_in_between() {
    let mut play = Play { k: 7, seat: 1, act: act::CAST, source: 150, ..Play::default() };
    play.step("ChooseModes", "Modes([1])");
    play.step("PayCosts[0, 1, 0, 0, 0]+0+2+0", "ActivateAbility:\t160");
    assert_eq!(play.taken_back(3, false), None);
    let steps = "ChooseModes=Modes([1]) PayCosts[0,1,0,0,0]+0+2+0=ActivateAbility:160";
    assert_eq!(play.taken_back(3, true), Some(format!("T\t3\t7\t1\t{}\t150\tengine\t{steps}", act::CAST)));
    play.no_plan = true;
    assert_eq!(play.taken_back(3, false), Some(format!("T\t3\t7\t1\t{}\t150\tglue\t{steps}", act::CAST)));
    (0..2 * Play::STEPS).for_each(|_| play.step("PayCosts", "Pass"));
    assert_eq!(play.steps.len(), Play::STEPS);
}

/// #6122: a payment is one `M` record in gaussian's layout: each source with what it added (read off the pool at the next
/// question), each permanent tapped or card exiled for the cost, what was asked and what floats afterwards.
#[test]
fn a_payment_is_one_m_record_with_the_steps_it_took() {
    let owed = Owed { colored: [0, 1, 0, 0, 0], colorless: 0, generic: 3 };
    let mut pay = PaymentNote::new(12, 1, 0x3000_0000_0014_0001, Some((&owed, 0)));
    pay.step(PaymentStepNote::Mana(0x14), &[0; 6]);
    pay.settle(&[0, 1, 0, 0, 0, 0]);
    pay.step(PaymentStepNote::Tap(0x200), &[0, 1, 0, 0, 0, 0]);
    pay.step(PaymentStepNote::Mana(0x115), &[0, 1, 0, 0, 0, 0]);
    assert!(!pay.confirmed);
    pay.settle(&[0, 1, 0, 0, 0, 2]);
    pay.settle(&[0, 1, 0, 0, 0, 9]);
    pay.step(PaymentStepNote::Confirm, &[0, 1, 0, 0, 0, 2]);
    assert!(pay.confirmed);
    let line = pay.line(3, 0, &[0, 0, 0, 0, 0, 1]);
    assert_eq!(line, "M\t3\t12\t1\t3000000000140001\t0\t0014/010000,~tap:0200,0115/000002\t03/010000\t000001");
    assert_eq!(trace::parse_pay(&line).unwrap().steps, "0014/010000,~tap:0200,0115/000002");
    // A payment asked about again after a confirmation (the tap phase of a convoke cast) goes on.
    pay.step(PaymentStepNote::Exile(0x31), &[0; 6]);
    assert!(!pay.confirmed && pay.line(3, 1, &[0; 6]).contains(",~exile:0031\t"));
    // Nothing done but the confirmation, a cost the field cannot hold, a pool past one digit.
    assert!(PaymentNote::new(0, 0, 0, Some((&owed, 0))).line(0, 0, &[0; 6]).contains("\t-\t03/010000\t"));
    for cost in [None, Some((&owed, 1))] {
        let line = PaymentNote::new(0, 0, 0, cost).line(0, 0, &[17, 0, 0, 0, 0, 0]);
        assert_eq!(trace::parse_pay(&line).map(|m| (m.steps, m.pool)), Ok(("~unknown", "f00000")));
    }
}

/// Two shields of one source with the same left are one option of a replacement order (CR 615.7); others stay.
#[test]
fn a_twin_of_an_earlier_replacement_is_left_out() {
    let kinds = ["shield 1", "other", "shield 1", "shield 2"];
    assert_eq!(without_twins(4, &|i, j| kinds[i] == kinds[j]), [0, 1, 3]);
}

/// "Untap a creature you control" offers tapped creatures only; with none tapped nobody is asked (CR 701.26b, 608.2d).
#[test]
fn an_untap_that_must_take_one_asks_only_among_tapped_ones() {
    let all = [true, true, true];
    assert_eq!(untap_picks(&all, &[false, true, true], false), Ok(vec![false, true, true]));
    assert_eq!(untap_picks(&all, &[false; 3], false), Err(0));
    assert_eq!(untap_picks(&[false, true, true], &[false; 3], false), Err(1));
    assert_eq!(untap_picks(&all, &[false; 3], true), Ok(vec![false; 3]), "up to N: it may stop");
    assert_eq!(untap_picks(&[false; 3], &[true; 3], false), Ok(vec![false; 3]), "nothing can be added");
}

/// {R} from a land that makes it for some creatures only is not in partner B's pool row: with {R} in the row too, the second
/// payment option tells (CR 106.6).
#[test]
fn restricted_mana_of_a_colour_the_pool_shows_counts() {
    assert_eq!(pool_units(1, 2, || 2), 2);
    assert_eq!(pool_units(2, 1, || unreachable!()), 2);
    assert_eq!(pool_units(0, 1, || unreachable!()), 0, "counted from its option, not here");
    assert_eq!(pool_units(2, 2, || 1), 2, "the cost needs one only");
}

/// CR 701.61a, 605.1a: a mana ability whose cost is to forage, told from an ability that forages for something else; and
/// what pays it.
#[test]
fn a_forage_for_mana_takes_a_food_or_three_cards() {
    assert!(canon_map::forages_for_mana("{T}, Forage: Add two mana in any combination of colors."));
    assert!(!canon_map::forages_for_mana("{T}, Forage: Draw a card."));
    assert!(!canon_map::forages_for_mana("{T}: Add {G}."), "the same source's other ability");
    assert!(!canon_map::forages_for_mana("When this creature enters, you may forage."));
    assert!(canon_map::can_forage(1, 0) && canon_map::can_forage(0, 3));
    assert!(!canon_map::can_forage(0, 2));
}

/// CR 613.7m: the tokens of one event are numbered kind by kind, whatever order they were made in; an id between two
/// tokens parts their events.
#[test]
fn tokens_of_one_event_are_numbered_by_kind() {
    let made = |ids: &[u32], kinds: &str| ids.iter().zip(kinds.chars()).map(|(&i, k)| (i, k.to_string())).collect::<Vec<_>>();
    assert_eq!(canon_map::creation_order(&made(&[1, 2, 3, 4, 5, 6], "CCFTFT")), [0, 1, 2, 4, 3, 5]);
    assert_eq!(canon_map::creation_order(&made(&[1, 2, 4, 5], "CFCF")), [0, 1, 2, 3]);
    assert_eq!(canon_map::creation_order(&[]), [0usize; 0]);
}

/// CR 615.7: one source shields a permanent of each player. The split asked about is that of the permanent which the
/// first of the asked cards damages, not of the one whose damage is prevented first.
#[test]
fn a_shield_is_split_for_the_permanent_that_the_asked_cards_damage() {
    let hits = |rows: &[(u32, u32, u32, bool)]| {
        rows.iter().map(|&(source, target, amount, shielded)| ShieldHit { source, target, amount, shielded }).collect::<Vec<_>>()
    };
    // 31 damages 41 of the other player; 76 (one prevented, one dealt) and 33 (two dealt) damage 38.
    let mut rows = vec![(31, 41, 1, true), (76, 38, 1, true), (76, 38, 1, false), (41, 31, 2, false), (33, 38, 2, false)];
    assert_eq!(shield_split(&hits(&rows), &[76, 33]), Some(vec![2, 2]));
    // An asked card whose own damage is prevented by the same source too.
    let back = [(69, 65, 1, true), (69, 45, 1, true), (65, 69, 1, true), (65, 69, 7, false), (45, 69, 2, false)];
    assert_eq!(shield_split(&hits(&back), &[65, 45]), Some(vec![8, 2]));
    // Not known: a card whose damage is missing, no prevented damage, and two permanents that fit.
    assert_eq!(shield_split(&hits(&rows), &[76, 33, 50]), None);
    assert_eq!(shield_split(&hits(&[(76, 38, 2, false), (33, 38, 2, false)]), &[76, 33]), None);
    rows.extend([(76, 39, 1, true), (33, 39, 3, false)]);
    assert_eq!(shield_split(&hits(&rows), &[76, 33]), None);
}

/// CR 615.7: every split that taking whole sources one after the other reaches, once, the whole ones first.
#[test]
fn a_shield_is_split_over_whole_sources() {
    let mut ways = shield_ways(&[(1, 4), (0, 2)], 2);
    ways.sort();
    assert_eq!(ways, [(vec![0, 1], vec![2, 0]), (vec![1, 0], vec![0, 2])], "never one of each");
    let mut splits: Vec<Vec<u32>> = shield_ways(&[(0, 2), (1, 1), (2, 1)], 2).into_iter().map(|w| w.1).collect();
    splits.sort();
    assert_eq!(splits, [[0, 1, 1], [1, 0, 1], [1, 1, 0], [2, 0, 0]]);
    let whole_first = shield_ways(&[(0, 3), (1, 1)], 2);
    assert!(whole_first.contains(&(vec![1, 0], vec![1, 1])));
    assert_eq!(shield_ways(&[(0, 1), (1, 1)], 3), [(vec![0, 1], vec![1, 1])], "a shield that covers all");
}

/// CR 616.1: equal effects of one ability are one option, named by the copy with the lowest ref; where the option may
/// stand for something else as well, nothing is guessed.
#[test]
fn equal_effects_are_named_by_the_lowest_copy() {
    assert_eq!(identical_effects("enters tapped (3 identical effects)"), Some(("enters tapped", 3)));
    assert_eq!(identical_effects("enters tapped (if able)"), Some(("enters tapped (if able)", 1)));
    assert_eq!(identical_effects("enters tapped (some identical effects)"), None);
    assert_eq!(identical_effects("identical effects: enters tapped"), None);
    assert_eq!(first_copy(&[0xa7, 0x9f], 2, false), Some(1));
    assert_eq!(first_copy(&[0xa7, 0x9f], 1, true), Some(1), "one is left, its name stays");
    assert_eq!(first_copy(&[0xa7, 0x9f], 2, true), None, "another player's could be one of the two");
    assert_eq!(first_copy(&[0xa7], 2, false), None, "more effects than copies");
    assert_eq!(first_copy(&[], 1, false), None);
}

/// CR 701.59a, grain rule 3: a pick is forced to take every candidate only when every single candidate is needed
/// (omitting any one leaves the pick incomplete). A weighted goal where a later candidate suffices alone is never
/// forced; a count-based pick of N from N is forced, while N from N+1 or N from N-1 is not.
#[test]
fn forced_pick_all_requires_every_candidate_to_be_necessary() {
    // Weighted goal (e.g. total mana value >= 3) with [MV 1, MV 3]: omitting MV 1 still leaves MV 3 >= 3 -> not forced.
    let mv_goal = |worths: &[(u16, u32)], least: u32| {
        let all: Vec<u16> = worths.iter().map(|&(id, _)| id).collect();
        forced_pick_all(&all, |sub| {
            let sum: u32 = sub.iter().filter_map(|id| worths.iter().find(|w| w.0 == *id).map(|w| w.1)).sum();
            Some(sum >= least)
        })
    };
    assert_eq!(mv_goal(&[(1, 1), (2, 3)], 3), None);
    assert_eq!(mv_goal(&[(1, 2), (2, 7)], 3), None);
    // Count-based pick: "sacrifice 2" with 2 candidates is forced; with 3 or 1 (still says no) is not.
    let exact2 = |sub: &[u16]| Some(sub.len() == 2);
    assert_eq!(forced_pick_all(&[10, 11], exact2), Some(vec![10, 11]));
    assert_eq!(forced_pick_all(&[10, 11, 12], exact2), None);
    assert_eq!(forced_pick_all(&[10], exact2), None);
    // Up-to pick (empty is already complete) is never forced.
    assert_eq!(forced_pick_all(&[10, 11], |sub| Some(sub.len() <= 2)), None);
}

/// CR 602.2b, 601.2g-h: an activation whose cost includes `{T}` of its own permanent cannot use a `{T}` mana ability
/// of that same permanent, but CAN use a mana ability of that permanent that does not tap it (e.g. removing counters).
#[test]
fn own_tap_keeps_tapless_mana_abilities_and_drops_tapping_ones() {
    let one = Owed { generic: 1, ..Owed::default() };
    let two = Owed { generic: 2, ..Owed::default() };
    let check = |owed: &Owed, srcs: &[PaySource], taps_self: &[bool], tapped: Option<u16>| {
        let keep = sources_without_own_tap(srcs, taps_self, tapped);
        let kept: Vec<PaySource> = srcs.iter().zip(keep).filter(|(_, k)| *k).map(|(&s, _)| s).collect();
        has_payable_plan(owed, &[], &kept, &[], 20)
    };
    // Permanent 0x12 has a non-`{T}` mana ability adding `{C}{C}` (2 units) and `{1}, {T}`: self-funds `{1}` and `{2}`.
    let counter_mana = [
        PaySource { source: 0x12, produces: COLORLESS, opt: true, creature: true },
        PaySource { source: EXTRA_REF + 1, produces: COLORLESS, opt: true, creature: true },
    ];
    assert!(check(&one, &counter_mana, &[false, false], Some(0x12)));
    assert!(check(&two, &counter_mana, &[false, false], Some(0x12)));
    // Still says no: permanent 0x12 has `{T}: Add {G}` (or `{T}: Add {G}{G}`) and `{1}, {T}`: cannot self-fund.
    let tap_mana = [PaySource { source: 0x12, produces: color_bit(4), opt: true, creature: true }];
    assert!(!check(&one, &tap_mana, &[true], Some(0x12)));
    let tap_double = [
        PaySource { source: 0x12, produces: color_bit(4), opt: true, creature: true },
        PaySource { source: EXTRA_REF + 1, produces: color_bit(4), opt: true, creature: true },
    ];
    assert!(!check(&one, &tap_double, &[true, true], Some(0x12)));
    // Mixed permanent: `{T}: Add {G}` (dropped) + tapless `{C}` (kept) -> pays `{1}`, cannot pay `{2}`.
    let mixed = [
        PaySource { source: 0x12, produces: color_bit(4), opt: true, creature: true },
        PaySource { source: 0x12, produces: COLORLESS, opt: true, creature: true },
    ];
    assert!(check(&one, &mixed, &[true, false], Some(0x12)));
    assert!(!check(&two, &mixed, &[true, false], Some(0x12)));
}

/// CR 601.2g-h, 602.2b, 701.21a: each permanent can be sacrificed at most once across all mana sources (tapped or
/// tapless) and the cost being paid itself (`SacReserve`).
#[test]
fn shared_sacrifices_count_once_across_sources_and_cost() {
    let any = 0b1_1111;
    let b = color_bit(2);
    let r = color_bit(3);
    let plain = |perm, produces| (PaySource { source: perm, produces, opt: true, creature: false }, TapCost::default());
    let self_sac = |perm, produces| {
        (
            PaySource { source: perm, produces, opt: true, creature: false },
            TapCost { perm, taps_self: true, group: 0, others: None },
        )
    };
    let altar = |perm, source, group, refs: &[u16]| {
        (
            PaySource { source, produces: any, opt: true, creature: false },
            TapCost { perm, taps_self: false, group, others: Some((refs.to_vec(), 1, 1)) },
        )
    };
    let check = |pairs: &[(PaySource, TapCost)], owed: &Owed, reserve: &SacReserve| {
        let (srcs, sacs): (Vec<_>, Vec<_>) = pairs.iter().cloned().unzip();
        let taps = vec![TapCost::default(); srcs.len()];
        has_payable_plan_with_resources(owed, &[], &srcs, &taps, &sacs, reserve, &[], 20)
    };
    let cost2 = Owed { generic: 2, ..Owed::default() };
    let cost3bb = Owed { colored: [0, 0, 2, 0, 0], generic: 3, ..Owed::default() };
    let cost4bb = Owed { colored: [0, 0, 2, 0, 0], generic: 4, ..Owed::default() };

    // Still says no: `{2}, {T}, Sacrifice another artifact` with 2 self-sacrificing artifacts and 0 lands -> only 1 mana left.
    let two_treasures = [self_sac(0x4000, any), self_sac(0x4001, any)];
    let need_one_art = SacReserve { self_ref: None, others: vec![(vec![0x4000, 0x4001], 1)] };
    assert!(!check(&two_treasures, &cost2, &need_one_art));
    // With 1 land added (even with a higher ref than both treasures), pays `{2}` while keeping 1 treasure to sacrifice.
    let with_land = [self_sac(0x10, any), self_sac(0x11, any), plain(0x20, r)];
    let need_one_low = SacReserve { self_ref: None, others: vec![(vec![0x10, 0x11], 1)] };
    assert!(check(&with_land, &cost2, &need_one_low));

    // Still says no: two tapless sacrifice-a-creature altars sharing 1 creature + 3 lands -> 4 mana, cannot pay `{3}{B}{B}`.
    let one_creature_board = [
        plain(0x10, b),
        plain(0x11, b),
        plain(0x12, b),
        altar(0x20, 0x20, 1, &[0x30]),
        altar(0x21, 0x21, 2, &[0x30]),
    ];
    assert!(!check(&one_creature_board, &cost3bb, &SacReserve::default()));
    assert!(check(&one_creature_board, &Owed { colored: [0, 0, 2, 0, 0], generic: 2, ..Owed::default() }, &SacReserve::default()));

    // With 2 creatures across two altars + 3 lands -> 5 mana pays `{3}{B}{B}`, still says no to `{4}{B}{B}`.
    let two_creature_board = [
        plain(0x10, b),
        plain(0x11, b),
        plain(0x12, b),
        altar(0x20, 0x20, 1, &[0x30, 0x31]),
        altar(0x20, EXTRA_REF + 1, 1, &[0x30, 0x31]),
        altar(0x21, 0x21, 2, &[0x30, 0x31]),
        altar(0x21, EXTRA_REF + 2, 2, &[0x30, 0x31]),
    ];
    assert!(check(&two_creature_board, &cost3bb, &SacReserve::default()));
    assert!(!check(&two_creature_board, &cost4bb, &SacReserve::default()));

    // Overlapping pools `[0x30, 0x31]` and `[0x30]` (e.g. creature vs artifact creature): exact bipartite match pays `{2}`.
    let overlap = [altar(0x20, 0x20, 1, &[0x30, 0x31]), altar(0x21, 0x21, 2, &[0x30])];
    assert!(check(&overlap, &cost2, &SacReserve::default()));
    // Still says no: cost itself sacrifices own permanent `0x30`, which is the altar's only creature.
    let self_only = [plain(0x10, b), altar(0x20, 0x20, 1, &[0x30])];
    assert!(!check(&self_only, &cost2, &SacReserve { self_ref: Some(0x30), others: Vec::new() }));
    // Still says no: cost itself sacrifices a creature (`0x30`), leaving none for the altar.
    assert!(!check(&self_only, &cost2, &SacReserve { self_ref: None, others: vec![(vec![0x30], 1)] }));
}

/// CR 601.2b, 601.2f, 118.8: an additional-cost choice ("sacrifice a legendary creature or pay {2}") takes the
/// cheapest payable alternative; when the non-mana alternative cannot be paid, the mana alternative's cost applies.
#[test]
fn cheapest_payable_choice_skips_unpayable_non_mana_alternatives() {
    let u = color_bit(1);
    let two_lands = [
        PaySource { source: 0x10, produces: u, opt: true, creature: false },
        PaySource { source: 0x11, produces: u, opt: true, creature: false },
    ];
    let three_lands = [
        two_lands[0],
        two_lands[1],
        PaySource { source: 0x12, produces: u, opt: true, creature: false },
    ];
    // Choice 0: sacrifice a legendary creature ({0} extra mana), Choice 1: pay {2}.
    // Without a legendary creature -> choice 1 ({2}) selected -> total {2}{U}: still says no with 2 lands, yes with 3.
    let extra = [(false, 0u32), (true, 2u32)];
    let picked = cheapest_payable_choice(&extra);
    assert_eq!(picked, Some(1));
    let owed_2u = Owed { colored: [0, 1, 0, 0, 0], generic: extra[picked.unwrap()].1, ..Owed::default() };
    assert!(!has_payable_plan(&owed_2u, &[], &two_lands, &[], 20));
    assert!(has_payable_plan(&owed_2u, &[], &three_lands, &[], 20));
    // With a legendary creature -> choice 0 ({0}) selected -> total {U}: pays with 2 lands.
    assert_eq!(cheapest_payable_choice(&[(true, 0), (true, 2)]), Some(0));
    // Still says no: when no alternative can be paid -> None.
    assert_eq!(cheapest_payable_choice(&[(false, 0), (false, 2)]), None);
}

/// CR 702.51a, 702.66a, 702.126a, 613.1f: static battlefield abilities granting convoke, improvise, or delve apply
/// only to spells matching their qualifier; non-matching spell types, unrecognized qualifiers, conditional clauses,
/// and activated abilities never grant the keyword.
#[test]
fn granted_pay_with_matches_qualifiers_and_rejects_non_matches() {
    use canon::view_types as v;
    let noncreature_improvise = "Noncreature spells you cast have improvise. (Your artifacts can help cast those spells.)";
    assert_eq!(granted_pay_with(noncreature_improvise, v::INSTANT, color_bit(1)), (false, true, false));
    assert_eq!(granted_pay_with(noncreature_improvise, v::ARTIFACT, 0), (false, true, false));
    // Still says no: creature and artifact-creature spells are not noncreature spells.
    assert_eq!(granted_pay_with(noncreature_improvise, v::CREATURE, color_bit(1)), (false, false, false));
    assert_eq!(granted_pay_with(noncreature_improvise, v::ARTIFACT | v::CREATURE, 0), (false, false, false));

    let all_convoke = "Spells you cast have convoke.";
    assert_eq!(granted_pay_with(all_convoke, v::CREATURE, color_bit(4)), (true, false, false));
    assert_eq!(granted_pay_with(all_convoke, v::SORCERY, color_bit(0)), (true, false, false));

    let inst_sorc_delve = "Instant and sorcery spells you cast have delve.";
    assert_eq!(granted_pay_with(inst_sorc_delve, v::INSTANT, color_bit(1)), (false, false, true));
    assert_eq!(granted_pay_with(inst_sorc_delve, v::SORCERY, color_bit(2)), (false, false, true));
    assert_eq!(granted_pay_with(inst_sorc_delve, v::CREATURE, color_bit(2)), (false, false, false));

    let red_convoke = "Red spells you cast have convoke.";
    assert_eq!(granted_pay_with(red_convoke, v::INSTANT, color_bit(3)), (true, false, false));
    assert_eq!(granted_pay_with(red_convoke, v::INSTANT, color_bit(1)), (false, false, false));

    // Still says no: unrecognized subtype, conditional clause, zone restriction, or activated ability.
    assert_eq!(granted_pay_with("Goblin spells you cast have convoke.", v::CREATURE, color_bit(3)), (false, false, false));
    assert_eq!(granted_pay_with("As long as you control an artifact, noncreature spells you cast have improvise.", v::INSTANT, color_bit(1)), (false, false, false));
    assert_eq!(granted_pay_with("Spells you cast from exile have convoke.", v::INSTANT, color_bit(1)), (false, false, false));
    assert_eq!(granted_pay_with("{T}: Noncreature spells you cast this turn have improvise.", v::INSTANT, color_bit(1)), (false, false, false));

    // Granted improvise makes {2}{U} payable with 2 lands + 1 artifact, and still says no with 1 land + 1 artifact.
    let island = |r| PaySource { source: r, produces: color_bit(1), opt: true, creature: false };
    let art = |r| PaySource { source: r, produces: GENERIC_ONLY, opt: false, creature: true };
    let owed_2u = Owed { colored: [0, 1, 0, 0, 0], generic: 2, ..Owed::default() };
    assert!(has_payable_plan(&owed_2u, &[], &[island(0x10), island(0x11), art(0x12)], &[], 20));
    assert!(!has_payable_plan(&owed_2u, &[], &[island(0x10), art(0x12)], &[], 20));
}

/// CR 605.1a, 601.2g: when a plain any-color source (e.g. a Treasure) pays a colored activation cost (`{G}`) of a
/// costed mana source, `costed_plan` records `sym: Some(4)` on that plain tap so it makes `{G}` instead of `{W}`;
/// a source that cannot make `{G}` still returns `None`.
#[test]
fn costed_plan_records_color_symbol_on_source_paying_costed_ability() {
    let any = 0b1_1111;
    let g = color_bit(4);
    let w = color_bit(0);
    let owed3 = Owed { generic: 3, ..Owed::default() };
    let green_costed = CostedSource {
        source: 0x1a,
        creature: false,
        cost: Owed { colored: [0, 0, 0, 0, 1], ..Owed::default() },
        yields: vec![g, g, g],
        taps: true,
        cap: 1,
    };
    let plan = |s: &[PaySource]| plan_payment(&owed3, s);
    let treasure = [PaySource { source: 0x4001, produces: any, opt: true, creature: false }];
    let taps = costed_plan(&[green_costed.clone()], &treasure, &plan).expect("treasure + green costed pays {3}");
    assert_eq!(taps, vec![ManaTap { source: 0x4001, sym: Some(4), costed: false }, ManaTap { source: 0x1a, sym: None, costed: true }]);
    // Still says no: a Plains ({W}) cannot pay the `{G}` activation cost of the costed source.
    let plains = [PaySource { source: 0x10, produces: w, opt: true, creature: false }];
    assert_eq!(costed_plan(&[green_costed], &plains, &plan), None);
}

/// Verbose `V` side record for `AssignCombatDamage` logs each division's source, damage, defender-excess flag, and
/// per-blocker lethal thresholds without affecting the rolling digest.
#[test]
fn combat_division_line_formats_divisions_as_side_data() {
    let def = OptRec { kind: act::ASSIGN, target: seat_ref(1), ..OptRec::default() };
    let divs = [
        CombatDivision { source: 0x12, damage: 3, creatures: vec![(0x95, Some(1), 2)], defender: None },
        CombatDivision { source: 0x15, damage: 2, creatures: vec![(0x95, Some(1), 2)], defender: Some(def) },
    ];
    let line = combat_division_line(7, 42, 0, &divs);
    assert_eq!(line, "V\t7\t42\t0\t18:3:0:149/2 21:2:1:149/2");
    let mut s = Session::new(PolicyName::Fixed, 7, 1, 2, true);
    s.side(&line);
    let bare = Session::new(PolicyName::Fixed, 7, 1, 2, true);
    assert_eq!(s.finish(0, 1).1, bare.finish(0, 1).1, "side data does not move the digest");
}

/// Conditional top-card look/reveal moves (`looks_top_to_take`, CR 608.2c-d, 701.20e): identifies the
/// conditional "if it's ..., you may ... into your hand / onto the battlefield" form and whether a second
/// "you may" follows; unconditional look-and-move or reveal-only stays `None` (must still be asked).
#[test]
fn looks_top_to_take_classifies_conditional_top_moves() {
    for (text, want) in [
        ("{3}, {T}: Look at the top card of your library. If it's a Mount card, you may reveal it and put it into your hand. If you don't put it into your hand, you may put it on the bottom of your library.", Some(true)),
        ("Whenever this creature becomes tapped, look at the top card of your library. If it's a land card, you may reveal it and put it into your hand. If you don't put the card into your hand, you may put it into your graveyard.", Some(true)),
        ("Whenever this creature or another Elemental you control enters, look at the top card of your library. If it's a land card, you may put it onto the battlefield tapped. If you don't put the card onto the battlefield, put it into your hand.", Some(false)),
        ("Whenever this Vehicle attacks, look at the top card of your library. If it's a land card, you may put it onto the battlefield tapped.", Some(false)),
        ("When this enters, reveal the top card of your library. If it's a Goblin card, you may put it into your hand.", Some(false)),
        ("Look at the top card of your library. You may put it on the bottom of your library.", None),
        ("Look at the top card of your library. You may put that card into your graveyard.", None),
        ("Look at the top card of your library. If it's a land card, you may reveal it.", None),
        ("Whenever this attacks, you may draw a card.", None),
    ] {
        assert_eq!(looks_top_to_take(text), want, "{text}");
    }
}

/// Conditional own-entry counters (`OwnEntry::CountersIf`) and `"enters tapped unless"` conditions
/// evaluated beside another tapper (`tapped_unless_met`, CR 614.1c, 616.1): unmet or unknown conditions stay askable.
#[test]
fn own_entry_conditional_counters_and_tapped_unless_met() {
    use OwnEntry::*;
    for (text, want) in [
        ("Flying\nThis creature enters with a +1/+1 counter on it if a creature died this turn.\nPlot {1}{B}", Some(CountersIf(0))),
        ("This creature enters with two -1/-1 counters on it if you cast it from your hand.", Some(CountersIf(1))),
        ("This enters with a loyalty counter on it if an opponent lost life this turn.", Some(CountersIf(2))),
        ("This artifact enters with a charge counter on it if you control an artifact.", Some(CountersIf(3))),
        ("This creature enters with a +1/+1 counter on it.", None),
        ("This creature enters with a +1/+1 counter on it if you pay {2}.", None),
        ("This creature enters with a shield counter on it if a creature died this turn.", None),
    ] {
        assert_eq!(own_entry(text), want, "{text}");
    }
    let mtn = "This land enters tapped unless you control a Mountain.\n{T}: Add {R}.";
    assert!(tapped_unless_met(mtn, 1, |s| s == "Mountain"));
    assert!(!tapped_unless_met(mtn, 1, |s| s == "Plains" || s == "Mount"));
    let check = "This land enters tapped unless you control a Plains or an Island.";
    assert!(tapped_unless_met(check, 1, |s| s == "Island"));
    assert!(!tapped_unless_met(check, 1, |s| s == "Swamp"));
    let fast = "This land enters tapped unless you control two or fewer other lands.";
    assert!(tapped_unless_met(fast, 2, |_| false));
    assert!(!tapped_unless_met(fast, 3, |_| false));
    let slow = "This land enters tapped unless you control two or more other lands.";
    assert!(tapped_unless_met(slow, 2, |_| false));
    assert!(!tapped_unless_met(slow, 1, |_| false));
    assert!(!tapped_unless_met("This land enters tapped unless an opponent has 13 or less life.", 0, |_| true));
}
