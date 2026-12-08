//! A declaration is a set (CR 508.1, 509.1): the ids of one `answer` to an
//! attack declaration are accepted in any order and applied in option-list
//! order (issue 720); an id the decision does not list is refused with a
//! reason that names it. Four seats play invented cards.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Refusal, Session, Setup};
use gx_server::wire::{self, Ask};

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add one), 2 a vanilla 1/1 for `{1}`.
fn book() -> RealBook {
    let land = invented(
        "invented-land",
        Card {
            types: vec![CardType::Land],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    let bear = invented(
        "invented-creature",
        Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost {
                generic: 1,
                ..ManaCost::default()
            }),
            pt: Some((1, 1)),
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bear]).unwrap_or_else(|e| panic!("{e}"))
}

fn session(seed: u64) -> Session<RealBook> {
    let deck: Vec<u16> = (0..40u16)
        .map(|i| [1, 2, 1, 2, 2][usize::from(i) % 5])
        .collect();
    let setup = Setup {
        decks: vec![deck; N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    };
    Session::new(book(), vec![String::new(); 3], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// One attack option per attacker of a declaration, in option-list order
/// (an attacker has an option per defender; two of them cannot both be
/// declared).
fn attackers(a: &Ask) -> Vec<u32> {
    let mut slots = Vec::new();
    let mut ids = Vec::new();
    for o in a.options.iter().filter(|o| o.act == "attack") {
        let (slot, _) = gx_core::control::combat::split(gx_core::legal::arg_of(o.id));
        if !slots.contains(&slot) {
            slots.push(slot);
            ids.push(o.id);
        }
    }
    ids
}

/// Plays bots until an attack declaration lists at least two attackers.
fn to_declaration(seed: u64) -> Option<(Session<RealBook>, u8, Ask)> {
    let mut s = session(seed);
    let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
    while s.decisions() < 4000 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let (seat, a) = ask?;
        if a.kind == "declare_attackers" && attackers(&a).len() >= 2 {
            return Some((s, seat, a));
        }
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer).ok()?;
    }
    None
}

fn found() -> (Session<RealBook>, u8, Ask, u64) {
    (1..=40)
        .find_map(|seed| to_declaration(seed).map(|(s, seat, a)| (s, seat, a, seed)))
        .unwrap_or_else(|| panic!("no seed posed an attack with two attackers"))
}

/// CR 508.1: both ids in descending order are accepted, and the game is
/// the one the ascending answer gives (the same ids applied in the same
/// order).
#[test]
fn a_declaration_in_descending_order_is_accepted() {
    let (mut s, seat, a, seed) = found();
    let ids = attackers(&a);
    let (first, second) = (ids[0], ids[1]);
    let tag = a.tag;
    s.answer(
        seat,
        &Answer {
            tag,
            ids: vec![second, first],
        },
    )
    .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    let (mut t, tseat, ta) = to_declaration(seed).unwrap_or_else(|| panic!("no replay"));
    assert_eq!((tseat, ta.tag), (seat, tag));
    t.answer(
        seat,
        &Answer {
            tag,
            ids: vec![first, second],
        },
    )
    .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    assert_eq!(s.answers(), t.answers());
    let n = s.answers().len();
    assert_eq!(&s.answers()[n - 2..], &[first, second]);
}

/// An id the decision does not list is refused naming it, and the session
/// is unchanged.
#[test]
fn an_unlisted_id_is_refused_naming_it() {
    let (mut s, seat, a, _) = found();
    let ids = attackers(&a);
    let bad = a.options.iter().map(|o| o.id).max().unwrap_or(0) + 100;
    let before = s.answers().len();
    let r = s.answer(
        seat,
        &Answer {
            tag: a.tag,
            ids: vec![ids[1], bad, ids[0]],
        },
    );
    assert_eq!(r, Err(Refusal::NotListed { id: bad }));
    assert!(r.unwrap_err().reason().contains(&bad.to_string()));
    assert_eq!(s.answers().len(), before);
}
