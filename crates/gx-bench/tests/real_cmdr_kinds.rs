//! The deck check of a game with real cards reads every kind of a card
//! (CR 903.3, 702.124k, 702.124m): a legendary Vehicle or Spacecraft with a
//! printed power/toughness box may be the commander, one without the box
//! may not, a planeswalker may not (the Commander row), and the pairing
//! kinds (a Background, a Time Lord Doctor) reach the check. Each case
//! links real cards (`real_cmdr::link`) and checks one list against the
//! Commander row; a list with no cards beyond its commanders fails on its
//! size when the commanders pass (`Size`), so `Size` reads "accepted".
//! Then the table: every card of the release the rules allow alone is
//! accepted, and the refused are printed by reason. Prints Oracle ids and
//! counts only; skips, saying so, when the release is absent.

gx_alloc::install!();

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::filter::{CardType, Supertype};
use gx_front::ir::keyword::Keyword;
use gx_front::lower::Lowered;
use gx_prog::format::{DeckError, FORMATS, FormatId};

fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<Pool>> = OnceLock::new();
    POOL.get_or_init(|| match Pool::load() {
        Ok(p) => Some(p),
        Err(Missing::Absent) => {
            println!("real_cmdr_kinds: SKIP: {}", gx_front::ogram::ABSENT);
            None
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    })
    .as_ref()
}

fn has(c: &Card, t: &str) -> bool {
    c.subtypes.iter().any(|s| s == t)
}

fn legendary(c: &Card) -> bool {
    c.supertypes.contains(&Supertype::Legendary)
}

fn keyword(c: &Card, k: Keyword) -> bool {
    c.abilities
        .iter()
        .any(|a| matches!(a, Ability::Keyword(x) if *x == k))
}

/// The commander stage of the Commander row's deck check over `ids` as the
/// one list's commanders: `Ok` when the commanders pass, else the error.
fn commanders(pool: &Pool, ids: &[&str]) -> Result<(), DeckError> {
    let list = List {
        main: Vec::new(),
        commanders: ids.iter().map(|s| (*s).to_owned()).collect(),
    };
    let linked = link::link(pool, &[list]).unwrap_or_else(|e| panic!("{ids:?}: {e:?}"));
    match linked.check(0, &FORMATS[FormatId::Commander as usize]) {
        Err(DeckError::Size(_)) => Ok(()),
        other => other,
    }
}

/// The cards (Oracle-id order) of the release that `pred` accepts.
fn some(pool: &Pool, pred: impl Fn(&Card) -> bool) -> Vec<&Lowered> {
    pool.all().filter(|l| pred(&l.card)).collect()
}

/// The first of `cands` whose commanders `ids` link, as a one-card or
/// two-card list; panics when none is in the release.
fn first_linked<'p>(pool: &Pool, cands: &[&'p Lowered], what: &str) -> &'p Lowered {
    let ok = |l: &&&Lowered| {
        link::link(
            pool,
            &[List {
                main: Vec::new(),
                commanders: vec![l.oracle_id.clone()],
            }],
        )
        .is_ok()
    };
    cands
        .iter()
        .find(ok)
        .copied()
        .unwrap_or_else(|| panic!("real_cmdr_kinds: no {what} in the release links"))
}

fn alone(pool: &Pool, what: &str, pred: impl Fn(&Card) -> bool, want: Result<(), ()>) {
    let cands = some(pool, pred);
    let l = first_linked(pool, &cands, what);
    println!("real_cmdr_kinds: {what} {}", l.oracle_id);
    let got = commanders(pool, &[&l.oracle_id]);
    match want {
        Ok(()) => assert_eq!(got, Ok(()), "{what}"),
        Err(()) => assert!(matches!(got, Err(DeckError::NotCommander(_))), "{what}: {got:?}"),
    }
}

/// CR 903.3: a legendary Spacecraft with a power/toughness box.
#[test]
fn a_legendary_spacecraft_with_the_box_is_a_commander() {
    let Some(p) = pool() else { return };
    let f = |c: &Card| legendary(c) && has(c, "Spacecraft") && c.pt.is_some();
    alone(p, "spacecraft with box", f, Ok(()));
}

/// CR 903.3: the box is the printed one; a Spacecraft without it is no commander.
#[test]
fn a_legendary_spacecraft_without_the_box_is_refused() {
    let Some(p) = pool() else { return };
    let f = |c: &Card| {
        legendary(c)
            && has(c, "Spacecraft")
            && c.pt.is_none()
            && !c.abilities.iter().any(|a| matches!(a, Ability::CanBeCommander))
    };
    alone(p, "spacecraft without box", f, Err(()));
}

/// CR 903.3: a legendary Vehicle.
#[test]
fn a_legendary_vehicle_is_a_commander() {
    let Some(p) = pool() else { return };
    let f = |c: &Card| legendary(c) && has(c, "Vehicle") && c.pt.is_some();
    alone(p, "vehicle", f, Ok(()));
}

/// CR 903.3, 903.12c: a planeswalker is no Commander-row commander unless it says so.
#[test]
fn a_planeswalker_is_refused_unless_it_says_so() {
    let Some(p) = pool() else { return };
    let f = |c: &Card| {
        legendary(c)
            && c.is(CardType::Planeswalker)
            && !c.is(CardType::Creature)
            && !c.abilities.iter().any(|a| matches!(a, Ability::CanBeCommander))
    };
    alone(p, "planeswalker", f, Err(()));
    let g = |c: &Card| c.is(CardType::Planeswalker) && c.abilities.iter().any(|a| matches!(a, Ability::CanBeCommander));
    alone(p, "planeswalker that says so", g, Ok(()));
}

/// CR 702.124a: two legendary creatures with the plain partner ability.
#[test]
fn a_plain_partner_pair_is_accepted() {
    let Some(p) = pool() else { return };
    let c = some(p, |c| legendary(c) && c.is(CardType::Creature) && keyword(c, Keyword::Partner));
    let a = first_linked(p, &c, "partner");
    let rest: Vec<&Lowered> = c.iter().copied().filter(|l| l.oracle_id != a.oracle_id).collect();
    let b = first_linked(p, &rest, "second partner");
    println!("real_cmdr_kinds: partner {} {}", a.oracle_id, b.oracle_id);
    assert_eq!(commanders(p, &[&a.oracle_id, &b.oracle_id]), Ok(()));
}

/// CR 702.124k: a commander that chooses a Background beside a legendary Background.
#[test]
fn a_pair_with_a_background_is_accepted() {
    let Some(p) = pool() else { return };
    let c = some(p, |c| legendary(c) && c.is(CardType::Creature) && keyword(c, Keyword::ChooseBackground));
    let bg = some(p, |c| legendary(c) && c.is(CardType::Enchantment) && has(c, "Background"));
    let (a, b) = (first_linked(p, &c, "chooser"), first_linked(p, &bg, "background"));
    println!("real_cmdr_kinds: background {} {}", a.oracle_id, b.oracle_id);
    assert_eq!(commanders(p, &[&a.oracle_id, &b.oracle_id]), Ok(()));
}

/// CR 702.124m: a Doctor's companion beside a legendary Time Lord Doctor.
#[test]
fn a_pair_with_a_doctors_companion_is_accepted() {
    let Some(p) = pool() else { return };
    let c = some(p, |c| legendary(c) && c.is(CardType::Creature) && keyword(c, Keyword::DoctorsCompanion));
    let d = some(p, |c| {
        legendary(c) && c.is(CardType::Creature) && has(c, "Time Lord") && has(c, "Doctor") && c.subtypes.len() == 2
    });
    // The release holds no Time Lord Doctor of its own yet (the kinds test in
    // `gx-compile` covers the kind); the companion alone is not a pair.
    if d.is_empty() {
        println!("real_cmdr_kinds: no Time Lord Doctor in the release");
        return;
    }
    let (a, b) = (first_linked(p, &c, "companion"), first_linked(p, &d, "doctor"));
    println!("real_cmdr_kinds: doctor {} {}", a.oracle_id, b.oracle_id);
    assert_eq!(commanders(p, &[&a.oracle_id, &b.oracle_id]), Ok(()));
}

/// Whether the rules allow `c` as the one commander of the Commander row
/// (CR 903.3, 903.3a), read from the card itself, not from its kinds.
fn allowed_alone(c: &Card) -> bool {
    c.abilities.iter().any(|a| matches!(a, Ability::CanBeCommander))
        || (legendary(c)
            && (c.is(CardType::Creature)
                || (c.pt.is_some() && (has(c, "Vehicle") || has(c, "Spacecraft")))))
}

/// Links `cards` as one list each, in chunks inside the id space; a chunk
/// the program refuses is halved down to its cards, which are counted as
/// `unlinked`; the rest are counted by the reason of their check.
fn sweep(pool: &Pool, cards: &[&Lowered], out: &mut BTreeMap<String, usize>) {
    if cards.is_empty() {
        return;
    }
    let lists: Vec<List> = cards
        .iter()
        .map(|l| List {
            main: Vec::new(),
            commanders: vec![l.oracle_id.clone()],
        })
        .collect();
    match link::link(pool, &lists) {
        Ok(linked) => {
            for (k, l) in cards.iter().enumerate() {
                let reason = match linked.check(k, &FORMATS[FormatId::Commander as usize]) {
                    Err(DeckError::Size(_)) => "accepted".to_owned(),
                    Err(e) => {
                        println!("real_cmdr_kinds: refused {} {e:?}", l.oracle_id);
                        format!("{e:?}").split('(').next().unwrap_or("").to_owned()
                    }
                    Ok(()) => "accepted".to_owned(),
                };
                *out.entry(reason).or_default() += 1;
            }
        }
        Err(_) if cards.len() == 1 => *out.entry("unlinked".to_owned()).or_default() += 1,
        Err(_) => {
            let (a, b) = cards.split_at(cards.len() / 2);
            sweep(pool, a, out);
            sweep(pool, b, out);
        }
    }
}

/// Every card of the release the rules allow alone is accepted by the deck
/// check of a real program; the count refused is printed by reason.
#[test]
fn every_commander_the_rules_allow_alone_is_accepted() {
    let Some(p) = pool() else { return };
    let cands = some(p, allowed_alone);
    let mut by_reason = BTreeMap::new();
    for chunk in cands.chunks(500) {
        sweep(p, chunk, &mut by_reason);
    }
    println!("real_cmdr_kinds: candidates={} by reason {by_reason:?}", cands.len());
    let refused: usize = by_reason
        .iter()
        .filter(|(k, _)| k.as_str() != "accepted" && k.as_str() != "unlinked")
        .map(|(_, n)| n)
        .sum();
    assert_eq!(refused, 0, "{by_reason:?}");
}
