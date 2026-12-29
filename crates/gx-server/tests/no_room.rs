// card-data: none (every card is invented in the IR)
//! An answer that makes more happen at once than the engine has room for is taken back whole: the same
//! question stands, another answer to it goes on, and the game is played to its end. A bot whose answer is
//! refused so takes another option. When it has none left the game ends, and every seat is told so.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::DecisionKind;
use gx_front::ir::ability::{Ability, Limits, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost, PowerTap};
use gx_front::ir::effect::{Body, Counter, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::deal::Deal;
use gx_server::host::Host;
use gx_server::session::{Answer, N, Refusal, Session, Setup, State};
use gx_server::wire::{self, Ask};

/// A creature nobody can pay for.
const PLAIN: u16 = 1;
/// A free sorcery: create 100 creature tokens.
const BEASTS: u16 = 2;
/// The same.
const ALSO: u16 = 3;
/// A free artifact with "tap any number of creatures you control with total power 200 or more: gain 1 life".
const VEHICLE: u16 = 4;
/// A free enchantment: whenever a creature becomes tapped, gain 1 life.
const HEARS: u16 = 5;
/// A free sorcery: put a counter of each of six kinds on each creature you control.
const COUNTERS: u16 = 6;
/// A free sorcery: you may create 400 creature tokens.
const CROWD: u16 = 7;
/// A free artifact with "{0}: you may create 400 creature tokens".
const ENGINE: u16 = 8;

fn card(types: CardType, generic: u8, abilities: Vec<Ability>) -> Lowered {
    Lowered {
        oracle_id: format!("invented-{types:?}-{generic}-{}", abilities.len()),
        card: Card {
            types: vec![types],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: (types == CardType::Creature).then_some((1, 1)),
            abilities,
            ..Card::default()
        },
        ..Default::default()
    }
}

fn spell(effects: Vec<Effect>) -> Ability {
    Ability::Spell(Body {
        effects,
        ..Default::default()
    })
}

fn tokens(n: i32) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(n),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            ..Default::default()
        },
    }))
}

fn book() -> RealBook {
    let you = || PlayerSet::One(PlayerRef::You);
    let mine = || ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(you()),
        filter: Filter::Type(CardType::Creature),
    };
    let life = || Body {
        effects: vec![Effect::GainLife(you(), Num::Fixed(1))],
        ..Default::default()
    };
    let crew = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::TapPower {
                power: 200,
                set: mine(),
                of: PowerTap::Crew,
            }],
        },
        limits: Limits::default(),
        body: life(),
    };
    let engine = Ability::Activated {
        cost: Cost { parts: vec![] },
        limits: Limits::default(),
        body: Body {
            effects: vec![Effect::May(vec![tokens(400)])],
            ..Default::default()
        },
    };
    let hears = Ability::Triggered {
        event: TriggerEvent::BecomesTapped(Filter::Type(CardType::Creature)),
        body: life(),
    };
    let put = |counter| Effect::AddCounters {
        on: mine(),
        counter,
        count: Num::Fixed(1),
    };
    let kinds = [
        Counter::PlusOne,
        Counter::Page,
        Counter::Charge,
        Counter::Gold,
        Counter::Soul,
        Counter::Incubation,
    ];
    let sorcery = |x| card(CardType::Sorcery, 0, vec![x]);
    RealBook::of(&[
        &card(CardType::Creature, 9, vec![]),
        &sorcery(spell(vec![tokens(100)])),
        &sorcery(spell(vec![tokens(100)])),
        &card(CardType::Artifact, 0, vec![crew]),
        &card(CardType::Enchantment, 0, vec![hears]),
        &sorcery(spell(kinds.into_iter().map(put).collect())),
        &sorcery(spell(vec![Effect::May(vec![tokens(400)])])),
        &card(CardType::Artifact, 0, vec![engine]),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// A game in which seat 0's hand holds `cards`, and every other card is [`PLAIN`].
fn table(cards: &[u16]) -> Session<RealBook> {
    let mut libraries = vec![vec![PLAIN; 40]; N];
    for (to, &c) in libraries[0].iter_mut().zip(cards) {
        *to = c;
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
    Session::new(book(), vec![String::new(); 8], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// The question a seat was sent last.
fn asked(s: &mut Session<RealBook>) -> Option<(u8, Ask)> {
    let mut last = None;
    for seat in 0..N as u8 {
        for line in s.take_out(seat) {
            let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
            if wire::kind(&v) == "decision" {
                last = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
            }
        }
    }
    last
}

/// The option of `a` that does `act`, with card `card` if one is named.
fn option(a: &Ask, act: &str, card: Option<u16>) -> Option<u32> {
    let is = |o: &&wire::Opt| o.act == act && card.is_none_or(|c| o.card == Some(i64::from(c)));
    a.options.iter().find(is).map(|o| o.id)
}

fn one(a: &Ask, id: u32) -> Answer {
    Answer {
        tag: a.tag,
        ids: vec![id],
    }
}

/// Seat 0 casts `cards` in order and then activates what it can, everything else is passed by, until `stop` holds for
/// a question.
fn until(s: &mut Session<RealBook>, cards: &[u16], stop: fn(&Ask) -> bool) -> (u8, Ask) {
    let mut left = cards;
    let mut used = false;
    for _ in 0..3000 {
        let (seat, a) = asked(s).expect("a question");
        if left.is_empty() && stop(&a) {
            return (seat, a);
        }
        let mut id = None;
        if seat == 0 && a.kind == "priority" && a.stack == 0 {
            if let [c, rest @ ..] = left {
                id = option(&a, "cast", Some(*c));
                left = if id.is_some() { rest } else { left };
            } else if !used {
                id = option(&a, "activate", None);
                used = id.is_some();
            }
        }
        let id = (id.or_else(|| option(&a, "keep", None)))
            .or_else(|| option(&a, "done", None))
            .or_else(|| option(&a, "pass", None))
            .unwrap_or(a.options[0].id);
        s.answer(seat, &one(&a, id))
            .unwrap_or_else(|e| panic!("seat {seat} at {}: {}", a.kind, e.reason()));
    }
    panic!("the question never came")
}

fn may(a: &Ask) -> bool {
    a.kind == "choose"
}

/// The lines each seat was sent since it was last read.
fn sent(s: &mut Session<RealBook>) -> [Vec<String>; N] {
    core::array::from_fn(|seat| s.take_out(seat as u8))
}

/// The yes of a "you may" is refused as often as it's given, no seat is told anything, and the no goes on.
#[test]
fn a_choice_there_is_no_room_for_is_taken_back_and_another_goes_on() {
    let mut s = table(&[CROWD]);
    let (seat, a) = until(&mut s, &[CROWD], may);
    let [no, yes] = [0, 1].map(|i| a.options[i].id);
    let (chain, tag) = (s.chain(), s.tag());
    for _ in 0..3 {
        let e = s.answer(seat, &one(&a, yes)).expect_err("no room");
        assert!(matches!(e, Refusal::Full(_)), "{e:?}");
        assert!(e.reason().contains("choose something else"));
        assert_eq!((s.chain(), s.tag()), (chain, tag));
        assert_eq!(sent(&mut s), [const { Vec::<String>::new() }; N]);
    }
    s.answer(seat, &one(&a, no)).expect("the other option");
    assert!(s.posed().is_some());
    for q in 1..N as u8 {
        s.concede(q).expect("a concession");
    }
    assert!(matches!(s.state(), State::Over));
}

/// Two hundred creatures are tapped to crew one Vehicle, and two abilities hear each of them: the last creature of the
/// cost is refused. Its player has no other option, and may concede; the others play on.
#[test]
fn a_cost_whose_triggers_there_is_no_room_for_is_not_paid() {
    let cards = [BEASTS, ALSO, HEARS, HEARS, VEHICLE];
    let mut s = table(&cards);
    let (_, mut a) = until(&mut s, &cards, may);
    for k in 0..200 {
        assert_eq!(a.options.len(), 200 - k);
        let done = s.answer(0, &one(&a, a.options[0].id));
        if k < 199 {
            done.unwrap_or_else(|e| panic!("{k}: {}", e.reason()));
            a = asked(&mut s).expect("a question").1;
        } else {
            assert!(matches!(done, Err(Refusal::Full(_))), "{done:?}");
        }
    }
    assert!(s.posed().is_some_and(|p| p.decision.answerer == 0));
    s.concede(0).expect("a concession");
    assert!(s.posed().is_some_and(|p| p.decision.answerer != 0));
}

/// The board in which the last player to pass has no other option, and what then resolves has no room.
fn last_pass() -> (Session<RealBook>, Answer) {
    let cards = [BEASTS, ALSO, COUNTERS];
    let mut s = table(&cards);
    let (seat, a) = until(&mut s, &cards, |a| a.stack == 1 && a.seat == 3);
    assert_eq!((seat, a.options.len()), (3, 1));
    (s, one(&a, a.options[0].id))
}

/// A person is refused, the question stands, and the game goes on once the player whose spell it is concedes.
#[test]
fn a_person_with_no_other_option_does_not_end_the_game() {
    let (mut s, pass) = last_pass();
    for _ in 0..2 {
        let e = s.answer(3, &pass).expect_err("no room");
        assert!(matches!(e, Refusal::Full(_)), "{e:?}");
    }
    s.concede(0).expect("a concession");
    assert!(s.posed().is_some());
}

/// A bot there ends the game, and each seat is told so.
#[test]
fn a_bot_with_no_option_left_ends_the_game_and_says_so() {
    let (mut s, pass) = last_pass();
    let e = s.answer_bot(3, &pass, true).expect_err("no room");
    assert!(matches!(e, Refusal::Full(_)), "{e:?}");
    assert!(matches!(s.state(), State::Halt(_)));
    for lines in sent(&mut s) {
        let over = lines.last().expect("a line");
        assert!(
            over.starts_with("{\"t\":\"over\"") && over.contains("\"halt\""),
            "{over}"
        );
    }
}

/// A bot's seat at a hosted table says yes: it's given the no instead, and the game goes on.
#[test]
fn a_bot_takes_another_option() {
    let mut s = table(&[CROWD]);
    let (seat, a) = until(&mut s, &[CROWD], may);
    let mut host: Host<RealBook> = Host::default();
    let k = host.add("full", s, core::array::from_fn(|i| format!("t{i}")));
    host.games.get_mut(&k).expect("the game").kinds[0] = "random".into();
    let yes = one(&a, a.options[1].id);
    host.handle(k, seat, &wire::answer(&yes));
    let told = host.take(k, seat);
    assert!(told.iter().all(|l| !l.contains("refused")), "{told:?}");
    let g = host.games.get_mut(&k).expect("the game");
    let s = g.session.as_mut().expect("the session");
    assert!(
        s.posed()
            .is_some_and(|p| p.decision.kind == DecisionKind::Priority)
    );
}

/// A bot that comes back to such a question again and again doesn't do so for ever.
#[test]
fn a_bot_that_asks_for_too_much_for_ever_ends_the_game() {
    let mut s = table(&[ENGINE]);
    let (mut seat, mut a) = until(&mut s, &[ENGINE], |a| {
        a.seat == 0 && a.kind == "priority" && a.stack == 0
    });
    let mut yes = 0;
    while !matches!(s.state(), State::Halt(_)) {
        let id = if a.kind == "choose" {
            yes += 1;
            a.options[1].id
        } else {
            option(&a, "activate", None)
                .filter(|_| a.stack == 0)
                .unwrap_or(a.options[0].id)
        };
        let done = s.answer_bot(seat, &one(&a, id), true);
        if let Some(next) = asked(&mut s) {
            done.unwrap_or_else(|e| panic!("{}", e.reason()));
            (seat, a) = next;
        }
        assert!(yes < 100, "it goes on for ever");
    }
    assert_eq!(yes, 65);
}
