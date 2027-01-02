// card-data: none (hand-built cards)
//! A session of 2 to [`N`] seats, any number of them people: every seat count
//! is played to its end, and at each decision the seat asked can be advised
//! ([`Session::advise`]) without the game, the record or any seat's lines
//! changing. The session knows no first or only person: what holds for one
//! seat holds for each. The card and the decks are built in the IR.

gx_alloc::install!();

use gx_core::control::DecisionKind;
use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_policy::registry::{self, Baseline};
use gx_server::session::{Answer, N, Session, Setup, State};

const LIMIT: u32 = 600_000;

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add {B}), 2 a vanilla 2/2 for `{2}`.
fn book() -> RealBook {
    let mana = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
            ..Default::default()
        },
    };
    let land = Card {
        types: vec![CardType::Land],
        abilities: vec![mana],
        ..Card::default()
    };
    let bear = Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            generic: 2,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        ..Card::default()
    };
    let cards = [
        invented("invented-land", land),
        invented("invented-creature", bear),
    ];
    RealBook::of(&[&cards[0], &cards[1]]).unwrap_or_else(|e| panic!("{e}"))
}

fn table(seats: usize, seed: u64) -> Result<Session<RealBook>, String> {
    let setup = Setup {
        decks: vec![(0..40).map(|i| 1 + i % 2).collect(); seats],
        commanders: vec![Vec::new(); seats],
        life: 20,
        seed,
        autopay: true,
        ..Default::default()
    };
    Session::new(book(), vec![String::new(); 2], setup)
}

fn policy(seat: u8) -> Baseline {
    let mut b = registry::baseline("fixed").expect("registered");
    gx_policy::Policy::reset(&mut b, 1, seat);
    b
}

/// The chain, decisions, answers, record, waiting lines and tag of a game.
type Seen = (u64, u64, Vec<u32>, usize, [usize; N], Option<u32>);

/// Everything of the game that an onlooker or a seat could tell apart.
fn seen(s: &Session<RealBook>) -> Seen {
    let waiting = core::array::from_fn(|q| s.waiting(q as u8));
    (
        s.chain(),
        s.decisions(),
        s.answers().to_vec(),
        s.recorded(),
        waiting,
        s.tag(),
    )
}

#[test]
fn a_session_seats_two_to_n() {
    for seats in [0, 1, N + 1] {
        assert!(table(seats, 1).is_err(), "{seats} seats are refused");
    }
    for seats in 2..=N {
        assert!(table(seats, 1).is_ok(), "{seats} seats are taken");
    }
}

/// Every seat is a person who takes the advice: the game ends, each seat was
/// asked and advised, and a declaration's advice came as one answer. Each seat
/// takes one mulligan first: a seat that knew cards which are hidden now is told
/// drawn numbers for what it draws, so its ids are not the engine's codes.
#[test]
fn every_seat_can_be_advised_at_every_seat_count() {
    for seats in 2..=N {
        let mut s = table(seats, 3).unwrap_or_else(|e| panic!("{e}"));
        let mut coach: [Baseline; N] = core::array::from_fn(|q| policy(q as u8));
        let (mut advised, mut again, mut several, mut renamed) = (0u8, 0u8, 0u32, 0usize);
        for n in 0.. {
            assert!(n < LIMIT, "{seats} seats: no end");
            let Some(p) = s.posed().cloned() else {
                break;
            };
            let seat = p.decision.answerer;
            let tag = s.tag().unwrap_or(0);
            let before = seen(&s);
            for q in (0..N as u8).filter(|&q| q != seat) {
                let none = s.advise(q, &mut coach[usize::from(q)], None);
                assert_eq!(none, None, "seat {q} is advised on seat {seat}'s decision");
            }
            let mut ids = s
                .advise(seat, &mut coach[usize::from(seat)], None)
                .unwrap_or_else(|| panic!("{seats} seats: seat {seat} gets no advice"));
            assert_eq!(seen(&s), before, "{seats} seats: advice changed the game");
            advised |= 1 << seat;
            several += u32::from(ids.len() > 1);
            let drawn = ids.iter().filter(|&&id| p.index_of(id).is_none()).count();
            if p.decision.kind == DecisionKind::DeclareAttackers {
                renamed = renamed.max(drawn);
            }
            if p.decision.kind == DecisionKind::Mulligan && again & 1 << seat == 0 {
                again |= 1 << seat;
                let other = p.codes.iter().copied().find(|c| !ids.contains(c));
                ids = other.into_iter().collect();
            }
            if let Err(e) = s.answer(seat, &Answer { tag, ids }) {
                panic!("{seats} seats: the advice is refused: {}", e.reason());
            }
        }
        assert!(matches!(s.state(), State::Over), "{seats} seats: halted");
        assert_eq!(usize::from(advised), (1 << seats) - 1, "each seat was asked");
        assert!(several > 0, "{seats} seats: no declaration of several ids");
        assert!(renamed > 1, "{seats} seats: no attack by several renamed");
        assert_ne!(s.winners(), 0, "{seats} seats: no winner");
        assert_eq!(s.winners() >> seats, 0, "an empty seat won");
    }
}

/// A bot that answers from a copy of each position plays a game to its end.
/// The copy is given only to the seat that is asked, never while attackers are
/// held back, and neither taking nor changing it changes the game.
#[test]
fn a_copied_position_is_enough_to_play_from() {
    let mut s = table(2, 3).unwrap_or_else(|e| panic!("{e}"));
    let mut bots: [Baseline; 2] = core::array::from_fn(|q| policy(q as u8));
    let (mut copies, mut held, mut again) = (0u32, 0u32, 0u8);
    for n in 0.. {
        assert!(n < LIMIT, "no end");
        let Some(p) = s.posed().cloned() else {
            break;
        };
        let seat = p.decision.answerer;
        let before = seen(&s);
        assert!(s.position(1 - seat).is_none(), "the other seat gets a copy");
        let taken = s.position(seat);
        assert_eq!(seen(&s), before, "a copy changed the game");
        let bot = &mut bots[usize::from(seat)];
        let a = match taken {
            Some(mut c) => {
                copies += 1;
                assert_eq!((c.decision, &c.codes), (p.decision, &p.codes));
                let cx = gx_policy::Ctx {
                    seed: 1,
                    seat,
                    ordinal: 0,
                    turn: 0,
                };
                let i = gx_policy::answer(bot, &mut *c.g, None, &c.decision, &c.codes, &cx);
                let mut id = c.codes[usize::from(i)];
                // One mulligan each: cards seen and shuffled back are told
                // apart by drawn numbers, and such attackers are held back.
                if c.decision.kind == DecisionKind::Mulligan && again & 1 << seat == 0 {
                    again |= 1 << seat;
                    id = c.codes.iter().copied().find(|&x| x != id).unwrap_or(id);
                }
                Answer {
                    tag: c.tag,
                    ids: vec![id],
                }
            }
            None => {
                held += 1;
                assert_eq!(p.decision.kind, DecisionKind::DeclareAttackers);
                s.native_choose(seat, bot).expect("a native answer")
            }
        };
        if let Err(e) = s.answer_bot(seat, &a, false) {
            panic!("decision {n}: refused: {}", e.reason());
        }
    }
    assert!(matches!(s.state(), State::Over), "halted");
    assert!(copies > 50, "{copies} copies");
    assert!(held > 0, "no declaration was held back");
}
