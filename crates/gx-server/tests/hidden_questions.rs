// card-data: none (every card is invented in the IR)
//! What a seat is sent is the same to the byte whether or not another seat was asked something only
//! that seat may know of (CR 400.2, 103.6, 702.94a, 701.20e): two games that differ in a hidden choice alone
//! are played to the end, and every line of the seats that weren't asked is compared, the `over`
//! message among them (17-wire-protocol.md). Every card is invented in the IR; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{Body, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, PlayerRef};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::library::{Dest, Library, Rest, Take};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::deal::Deal;
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::wire::{self, Ask};

/// A creature nobody can pay for.
const PLAIN: u16 = 1;
/// The same, which may begin the game on the battlefield.
const OPENER: u16 = 2;
/// The same with miracle.
const MIRACLE: u16 = 3;
/// A free sorcery: look at the top three cards, you may put an instant from among them into your
/// hand, the rest go to the bottom in an order you choose.
const LOOK: u16 = 4;
/// An instant nobody can pay for.
const QUICK_SPELL: u16 = 5;

fn card(types: CardType, generic: u8, abilities: Vec<Ability>) -> Lowered {
    Lowered {
        oracle_id: format!("invented-{types:?}-{generic}-{}", abilities.len()),
        card: Card {
            types: vec![types],
            cost: Some(cost(generic)),
            pt: (types == CardType::Creature).then_some((1, 1)),
            abilities,
            ..Card::default()
        },
        ..Default::default()
    }
}

fn cost(generic: u8) -> ManaCost {
    ManaCost {
        generic,
        ..ManaCost::default()
    }
}

fn book() -> RealBook {
    let opener = Ability::Triggered {
        event: TriggerEvent::OpeningHand { reveal: false },
        body: Body::default(),
    };
    let look = Effect::Library(Box::new(Library::LookArrange {
        player: PlayerRef::You,
        n: Num::Fixed(3),
        pick: Filter::Type(CardType::Instant),
        take: Take::UpTo(1),
        reveal: false,
        to: Dest::Zone(Destination::Hand),
        tapped: false,
        rest: Rest::BottomChosen,
    }));
    let look = Ability::Spell(Body {
        effects: vec![look],
        ..Default::default()
    });
    let creature = CardType::Creature;
    RealBook::of(&[
        &card(creature, 9, vec![]),
        &card(creature, 9, vec![opener]),
        &card(creature, 9, vec![Ability::Keyword(Keyword::Miracle(cost(9)))]),
        &card(CardType::Sorcery, 0, vec![look]),
        &card(CardType::Instant, 9, vec![]),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Seat 0's answer: it keeps, casts what it can, and declines what it may; else the first option.
fn answer(a: &Ask) -> Answer {
    let first = ["keep", "cast", "done", "pass"]
        .iter()
        .find_map(|w| a.options.iter().find(|o| o.act == *w))
        .or(a.options.first());
    Answer {
        tag: a.tag,
        ids: vec![first.map_or(0, |o| o.id)],
    }
}

/// Plays a game in which seat 0's library is all [`PLAIN`] but for `cards` (place, card).
/// Once seats 1 to 3 have been asked `until` times they concede. Returns every line each seat was sent,
/// and how often seat 0 was asked.
fn play(cards: &[(usize, u16)], until: u64) -> ([Vec<String>; N], usize) {
    let mut libraries = vec![vec![PLAIN; 40]; N];
    for &(at, c) in cards {
        libraries[0][at] = c;
    }
    let setup = Setup {
        decks: libraries.clone(),
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 2,
        seed: 1,
        deal: Some(Deal {
            seed: 1,
            toss: 0,
            libraries,
        }),
        ..Default::default()
    };
    let mut s =
        Session::new(book(), vec![String::new(); 5], setup).unwrap_or_else(|e| panic!("{e}"));
    let mut told: [Vec<String>; N] = Default::default();
    let mut asked = 0;
    let mut passes = 0;
    loop {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
                told[usize::from(seat)].push(line);
            }
        }
        if s.posed().is_none() {
            break;
        }
        let Some((seat, a)) = ask else {
            panic!("a posed decision was sent")
        };
        asked += usize::from(seat == 0);
        // Counted over the seats that are asked the same in both games.
        passes += u64::from(seat != 0);
        if passes > until {
            for q in 1..N as u8 {
                s.concede(q)
                    .unwrap_or_else(|e| panic!("seat {q}: {}", e.reason()));
            }
            continue;
        }
        s.answer(seat, &answer(&a))
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    (told, asked)
}

/// Plays both games and compares what seats 1 to 3 were sent; `more`: how many more questions
/// seat 0 was asked in the first.
fn same(what: &str, one: &[(usize, u16)], other: &[(usize, u16)], more: usize) {
    let ((a, m), (b, n)) = (play(one, 40), play(other, 40));
    assert_eq!(m, n + more, "{what}: how often seat 0 was asked");
    for seat in 1..N {
        assert!(a[seat].len() > 20, "{what}: seat {seat} was sent little");
        for (x, y) in a[seat].iter().zip(&b[seat]) {
            assert_eq!(x, y, "{what}: seat {seat} can tell the two games apart");
        }
        assert_eq!(a[seat].len(), b[seat].len(), "{what}: seat {seat}");
        let over = a[seat].last().map(String::as_str).unwrap_or_default();
        assert!(over.starts_with("{\"t\":\"over\""), "{what}: {over}");
    }
}

#[test]
fn a_question_about_an_opening_hand_leaves_no_trace() {
    same("opening hand", &[(3, OPENER)], &[], 1);
}

/// The starting player doesn't draw in a game of two, and does in a game of four (CR 103.8a, 103.8c).
#[test]
fn a_question_about_a_drawn_card_leaves_no_trace() {
    same("miracle", &[(7, MIRACLE)], &[], 1);
}

/// Nothing among the cards looked at may be taken, so nothing is asked; or something may, and is not.
#[test]
fn a_question_about_cards_looked_at_leaves_no_trace() {
    let look = (0, LOOK);
    same("look", &[look, (9, QUICK_SPELL)], &[look], 1);
}
