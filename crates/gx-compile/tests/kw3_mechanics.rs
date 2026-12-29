//! Real For Mirrodin!, job select, fabricate, mentor and training cards lower and
//! compile (CR 702.163a, 702.182a, 702.123a, 702.134a, 702.149a):
//! the cards the scenarios name, and every lowered card naming one of these
//! mechanics. Prints `kw3: <mechanic> compiled <n> refused <m>` and the
//! refusals, kind names only; a refusal fails the test. Bushido (CR
//! 702.45a) has its own test: a bushido card may refuse for another of its
//! abilities, but its two bushido triggers alone always compile.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;
use std::collections::BTreeMap;

/// The scenario cards by Oracle id: For Mirrodin!, job select, fabricate,
/// mentor, training (two).
const SCENARIO_CARDS: [&str; 6] = [
    "4c35f41a-55e4-49ca-b211-f57d7b1b90f6",
    "1b524149-340e-4f94-9520-6a5258fabb00",
    "31f54f88-85a6-43f4-a6de-fb6ef5f0c38d",
    "77cff683-013c-4568-8ae0-f86ef0590fe1",
    "40d6e1ff-995b-42fc-8146-8d5e5f1adcd9",
    "e1ca5c24-bbd8-4eed-bb2b-17163f90e72b",
];

/// The mechanics `gx_front::lower::mech::kw3` lowers whose every card
/// compiles; bushido is tested by [`real_bushido_triggers_compile`].
const MECHANICS: [&str; 5] = ["ForMirrodin", "JobSelect", "Fabricate", "Mentor", "Training"];
/// Refusals of a card's other ability, not of its keyword (a training card
/// whose second ability counts counters put on a batch of creatures, a
/// job select equipment whose other static grants a static ability, and a giver of
/// training whose end step ability asks for creatures with counters, and a cost of
/// counters taken from among several creatures).
const OTHER_ABILITY: [&str; 4] = [
    "engine:batch counters trigger",
    "engine:granted ability kind",
    "engine:counter filter site",
    "engine:counters among",
];
const MECHANICS_N: usize = MECHANICS.len();

#[test]
fn real_keyword_trigger_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut tally: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in cards.iter() {
        let Some(m) = MECHANICS
            .iter()
            .find(|m| l.kinds.contains(&format!("Mechanic::{m}")))
        else {
            continue;
        };
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let e = tally.entry(m).or_default();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => e.0 += 1,
            Err(k) => {
                e.1 += 1;
                *refusals.entry(k).or_default() += 1;
            }
        }
    }
    for (m, (ok, no)) in &tally {
        println!("kw3: {m} compiled {ok} refused {no}");
    }
    for (k, n) in &refusals {
        println!("kw3: refusal {k}\t{n}");
    }
    refusals.retain(|k, _| !OTHER_ABILITY.contains(&k.as_str()));
    assert!(
        refusals.is_empty(),
        "every lowered card compiles: {refusals:?}"
    );
    assert_eq!(
        tally.len(),
        MECHANICS_N,
        "each mechanic names a lowered card"
    );
    for id in SCENARIO_CARDS {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{id} compiles: {e}"));
    }
}

/// The bushido scenario card by Oracle id (a 1/1 with bushido 1).
const BUSHIDO_CARD: &str = "54970935-b3d3-4f65-a262-c4975f2787e5";

/// CR 702.45a: every lowered card naming bushido carries its two triggers, a
/// card made of those triggers alone compiles, and the scenario card compiles
/// whole. Prints `kw3: Bushido compiled <n> refused <m>` and the whole-card
/// refusals (another ability's).
#[test]
fn real_bushido_triggers_compile() {
    use gx_ir::ability::{Ability, TriggerEvent};
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut ok, mut no, mut seen) = (0, 0, 0);
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in cards
        .iter()
        .filter(|l| l.kinds.contains("Mechanic::Bushido"))
    {
        seen += 1;
        let mut only = l.card.clone();
        // CR 710.1c: a flip card may have it on its lower half.
        for f in &l.faces {
            only.abilities.extend(f.abilities.iter().cloned());
        }
        only.abilities.retain(|a| {
            matches!(
                a,
                Ability::Triggered {
                    event: TriggerEvent::Blocks(_) | TriggerEvent::BecomesBlocked(_),
                    ..
                }
            )
        });
        assert!(
            only.abilities.len() >= 2,
            "{} has both triggers",
            l.oracle_id
        );
        compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} bushido triggers compile: {e}", l.oracle_id));
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => ok += 1,
            Err(k) => {
                no += 1;
                *refusals.entry(k).or_default() += 1;
            }
        }
    }
    println!("kw3: Bushido compiled {ok} refused {no}");
    for (k, n) in &refusals {
        println!("kw3: Bushido refusal {k}\t{n}");
    }
    assert!(seen > 0, "a lowered card names bushido");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == BUSHIDO_CARD)
        .unwrap_or_else(|| panic!("{BUSHIDO_CARD} lowers"));
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{BUSHIDO_CARD} compiles: {e}"));
}

/// The riot scenario card by Oracle id (a 2/2 with riot).
const RIOT_CARD: &str = "1003304f-af01-4235-af82-6ef901bd00bf";

/// CR 702.136a: every lowered card naming riot carries its own entry with the
/// riot choice, a card made of that entry alone compiles to an entry whose
/// `riot` is set, and the scenario card compiles whole. Prints `kw3: Riot
/// compiled <n> refused <m>` and the whole-card refusals (another ability's).
#[test]
fn real_riot_entries_compile() {
    use gx_ir::ability::Ability;
    use gx_ir::enter::Choose;
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut ok, mut no, mut seen) = (0, 0, 0);
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in cards.iter().filter(|l| l.kinds.contains("Mechanic::Riot")) {
        let mut only = l.card.clone();
        only.abilities
            .retain(|a| matches!(a, Ability::Enter(e) if e.choose == Some(Choose::Riot)));
        if only.abilities.is_empty() {
            // Riot granted to other permanents, not printed: not this entry.
            continue;
        }
        seen += 1;
        let rows = compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} riot entry compiles: {e}", l.oracle_id));
        assert!(
            rows.first().is_some_and(|r| r.enter.entry().riot),
            "{} compiles to a riot entry",
            l.oracle_id
        );
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => ok += 1,
            Err(k) => {
                no += 1;
                *refusals.entry(k).or_default() += 1;
            }
        }
    }
    println!("kw3: Riot compiled {ok} refused {no}");
    for (k, n) in &refusals {
        println!("kw3: Riot refusal {k}\t{n}");
    }
    assert!(seen > 0, "a lowered card prints riot");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == RIOT_CARD)
        .unwrap_or_else(|| panic!("{RIOT_CARD} lowers"));
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{RIOT_CARD} compiles: {e}"));
}

/// CR 702.54a: every lowered card naming bloodthirst N carries its own entry
/// with a conditional +1/+1 amount, which compiles to counter pair 1 under the
/// "an opponent was dealt damage this turn" test (`cond::TURN_HISTORY` with the
/// any-opponent flag on the damage tally); bloodthirst X (702.54b) compiles to
/// a counted entry that reads the damage dealt to the opponents.
#[test]
fn real_bloodthirst_entries_compile() {
    use gx_ir::ability::Ability;
    use gx_prog::spell::{cond, tally};
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut seen, mut seen_x) = (0, 0);
    for l in cards
        .iter()
        .filter(|l| {
            l.kinds.contains("Mechanic::Bloodthirst") || l.kinds.contains("Mechanic::BloodthirstX")
        })
    {
        let mut only = l.card.clone();
        only.abilities
            .retain(|a| matches!(a, Ability::Enter(e) if !e.counters.is_empty()));
        if only.abilities.is_empty() {
            continue;
        }
        seen += 1;
        let rows = compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} bloodthirst entry compiles: {e}", l.oracle_id));
        if let Some(c) = rows.first().expect("one face").enter.counted {
            use gx_prog::spell::tally::{ANY_OPPONENT, DAMAGE_TAKEN};
            let want = (gx_prog::enter::counted::TALLY, ANY_OPPONENT | DAMAGE_TAKEN);
            assert_eq!((c.cmp, c.value as u16), want, "{}", l.oracle_id);
            seen_x += 1;
            continue;
        }
        let e = rows.first().expect("one face").enter.entry();
        assert_eq!(e.pair1_if.kind, cond::TURN_HISTORY, "{}", l.oracle_id);
        assert_eq!(
            e.pair1_if.tally_id(),
            Some(tally::DAMAGE_TAKEN | tally::ANY_OPPONENT),
            "{}",
            l.oracle_id
        );
        assert!(e.counters[1].1 > 0, "{} has its N", l.oracle_id);
    }
    assert!(seen > seen_x, "a lowered card prints bloodthirst N");
    assert!(seen_x > 0, "a lowered card prints bloodthirst X");
}

/// The scavenge scenario card by Oracle id (a 2/1 with swampwalk and scavenge
/// `{2}{B}`).
const SCAVENGE_CARD: &str = "5d111adc-a91a-437d-8aac-3b246e980bd8";

/// CR 702.97a, 608.2h: every lowered card printing scavenge carries a
/// graveyard-scoped sorcery ability whose cost exiles the source and whose
/// routine reads the source's power (LKI after self-exile) to add +1/+1
/// counters to target creature, and the scenario card compiles whole.
#[test]
fn real_scavenge_cards_compile() {
    use gx_ir::ability::Ability;
    use gx_ir::scoped::ScopeZone;
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut seen = 0;
    for l in cards
        .iter()
        .filter(|l| l.kinds.contains("Mechanic::Scavenge"))
    {
        let mut only = l.card.clone();
        only.abilities.retain(|a| {
            matches!(
                a,
                Ability::Scoped(s)
                    if s.zone == ScopeZone::Graveyard
                        && matches!(s.ability, Ability::Activated { .. })
            )
        });
        if only.abilities.is_empty() {
            continue;
        }
        seen += 1;
        let rows = compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} scavenge ability compiles: {e}", l.oracle_id));
        let ab = rows
            .first()
            .and_then(|r| r.abilities.first())
            .expect("one scavenge ability row");
        assert_eq!(ab.zone, gx_compile::cycling::GRAVEYARD, "{}", l.oracle_id);
        assert!(ab.sorcery, "{}", l.oracle_id);
        assert!(
            ab.legs
                .iter()
                .any(|leg| leg.kind == gx_prog::spell_legs::MOVE_SELF_EXILE),
            "{} has self-exile cost leg",
            l.oracle_id
        );
        assert_eq!(ab.targets.len(), 1, "{}", l.oracle_id);
    }
    assert!(seen > 0, "a lowered card prints scavenge");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == SCAVENGE_CARD)
        .unwrap_or_else(|| panic!("{SCAVENGE_CARD} lowers"));
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{SCAVENGE_CARD} compiles: {e}"));
}

/// CR 702.128a, 702.129a, 707.9b: every lowered card printing embalm or
/// eternalize carries a graveyard-scoped sorcery ability whose cost exiles the
/// source and whose routine makes one token copy with the mechanic's
/// exceptions (embalm white, eternalize black 4/4; a Zombie; no mana cost).
/// Prints how many compiled, to show the census line is gone.
#[test]
fn real_embalm_and_eternalize_cards_compile() {
    use gx_ir::ability::Ability;
    use gx_ir::scoped::ScopeZone;
    use gx_prog::copy::flag;
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut seen = [0usize; 2];
    for (i, (name, white)) in [("Embalm", true), ("Eternalize", false)].into_iter().enumerate() {
        let kind = format!("Mechanic::{name}");
        for l in cards.iter().filter(|l| l.kinds.contains(&kind)) {
            let mut only = l.card.clone();
            only.abilities.retain(|a| {
                matches!(
                    a,
                    Ability::Scoped(s)
                        if s.zone == ScopeZone::Graveyard
                            && matches!(s.ability, Ability::Activated { .. })
                )
            });
            if only.abilities.is_empty() {
                continue;
            }
            seen[i] += 1;
            let rows = compile_card(&[&only], l.layout, &st)
                .unwrap_or_else(|e| panic!("{} {name} compiles: {e}", l.oracle_id));
            let ab = rows
                .first()
                .and_then(|r| r.abilities.first())
                .expect("one ability row");
            assert_eq!(ab.zone, gx_compile::cycling::GRAVEYARD, "{}", l.oracle_id);
            assert!(ab.sorcery, "{}", l.oracle_id);
            assert!(
                ab.legs
                    .iter()
                    .any(|leg| leg.kind == gx_prog::spell_legs::MOVE_SELF_EXILE),
                "{} has self-exile cost leg",
                l.oracle_id
            );
            let [ex] = ab.copy_excepts.as_slice() else {
                panic!("{} has one copy template", l.oracle_id);
            };
            let want = flag::SET_COLOURS | flag::NO_COST | if white { 0 } else { flag::SET_PT };
            assert_eq!(ex.flags, want, "{} {name}", l.oracle_id);
            assert_eq!(ex.colours, if white { 1 } else { 1 << 2 }, "{}", l.oracle_id);
            if !white {
                assert_eq!((ex.power, ex.toughness), (4, 4), "{}", l.oracle_id);
            }
            assert_ne!(ex.add_subtypes[0], 0, "{} adds Zombie", l.oracle_id);
        }
    }
    println!("embalm compiled {} eternalize compiled {}", seen[0], seen[1]);
    assert!(seen[0] > 0 && seen[1] > 0, "lowered cards print both");
}
