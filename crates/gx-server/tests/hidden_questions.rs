// card-data: none (every card is invented in the IR)
//! What a seat is sent is the same to the byte whether or not another seat was asked something only
//! that seat may know of (CR 400.2, 103.6, 702.94a, 701.20e): two games that differ in a hidden choice alone
//! are played to the end, and every line of the seats that weren't asked is compared, the `over`
//! message among them (17-wire-protocol.md). Every card is invented in the IR; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::casting::Casting;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::discard::Discard;
use gx_front::ir::enter::{Entry, Price, Priced};
use gx_front::ir::effect::{Body, ChooseCards, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::library::{Chosen, Dest, Library, Rest, Take};
use gx_front::ir::players::{ForEach, Seats};
use gx_front::ir::secret::Secret;
use gx_front::ir::change::Change;
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::deal::Deal;
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::view;
use gx_server::wire::{self, Ask};
use gx_state::zone::Cause;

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
/// A free sorcery: draw a card, then you may put an artifact card from your hand onto the battlefield.
const PUT: u16 = 6;
/// An artifact nobody can pay for.
const RELIC: u16 = 7;
/// A free creature: when it enters, you may put an artifact card from your hand onto the battlefield.
const COMES: u16 = 8;
/// A free sorcery: each player may put an artifact card from their hand onto the battlefield.
const EACH: u16 = 9;
/// A free sorcery: reveal the top three cards, you may put an instant from among them into your hand,
/// the rest go to the bottom in a random order.
const SHOW: u16 = 10;
/// A free sorcery with "as an additional cost, discard a card": draw a card.
const TOSS: u16 = 11;
/// A free sorcery: draw a card, then look at the top three as [`LOOK`] does, the rest to the bottom in a
/// random order.
const DEEP: u16 = 12;
/// The same as a free instant.
const QUICK_DEEP: u16 = 13;
/// A free sorcery: reveal your hand.
const OPEN_HAND: u16 = 14;
/// A free sorcery with "you may exile an artifact card from your hand rather than pay this spell's mana
/// cost": draw a card.
const PITCH: u16 = 15;
/// A free sorcery: draw a card, then you may put a land card from your hand onto the battlefield.
const PUT_LAND: u16 = 16;
/// A land: as it enters, you may reveal an artifact card from your hand.
const HIDEOUT: u16 = 17;
/// A free sorcery: each player in turn discards a card of their choice.
const EACH_TOSS: u16 = 18;
/// A free sorcery: each player secretly chooses a number from 0 to 9, then those numbers are revealed.
const SECRETS: u16 = 19;

/// A free sorcery: search your library for an artifact card, you may put it onto the battlefield, then shuffle.
const SEEK: u16 = 20;
/// A free creature: the artifact cards in your hand have miracle.
const GIVER: u16 = 21;
/// A free sorcery: each player secretly votes for one of three words, then those votes are revealed.
const WORDS: u16 = 22;
/// A free sorcery: each player secretly votes for a player, then those votes are revealed.
const BALLOT: u16 = 23;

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
    let you = PlayerSet::One(PlayerRef::You);
    let relic = Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Artifact)]);
    let put = Effect::May(vec![Effect::PutFromHand {
        filter: relic.clone(),
        upto: 1,
        tapped: false,
    }]);
    let comes = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            effects: vec![put.clone()],
            ..Default::default()
        },
    };
    let put = Ability::Spell(Body {
        effects: vec![Effect::Draw(you, Num::Fixed(1)), put],
        ..Default::default()
    });
    let theirs = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::Bound(0))),
        filter: relic,
    };
    let each = Ability::Spell(Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::ChooseCards(Box::new(ChooseCards {
                player: PlayerRef::Bound(0),
                set: theirs,
                n: 1,
                upto: true,
                to: None,
                tapped: false,
            }))],
        }))],
        ..Default::default()
    });
    let me = || PlayerSet::One(PlayerRef::You);
    let show = Ability::Spell(Body {
        effects: vec![Effect::Library(Box::new(Library::RevealArrange {
            player: PlayerRef::You,
            n: Num::Fixed(3),
            pick: Filter::Type(CardType::Instant),
            take: Take::UpTo(1),
            to: Dest::Zone(Destination::Hand),
            tapped: false,
            rest: Rest::Bottom,
        }))],
        ..Default::default()
    });
    let toss = Ability::Casting(Box::new(Casting::AdditionalCost(Box::new(Cost {
        parts: vec![CostPart::Discard {
            count: 1,
            filter: Filter::Card,
            random: false,
        }],
    }))));
    let drawn = Ability::Spell(Body {
        effects: vec![Effect::Draw(me(), Num::Fixed(1))],
        ..Default::default()
    });
    let deep = Ability::Spell(Body {
        effects: vec![
            Effect::Draw(me(), Num::Fixed(1)),
            Effect::Library(Box::new(Library::LookArrange {
                player: PlayerRef::You,
                n: Num::Fixed(3),
                pick: Filter::Type(CardType::Instant),
                take: Take::UpTo(1),
                reveal: false,
                to: Dest::Zone(Destination::Hand),
                tapped: false,
                rest: Rest::Bottom,
            })),
        ],
        ..Default::default()
    });
    let artifacts = |zone| ObjSet::Zone {
        zone,
        players: Some(me()),
        filter: Filter::Type(CardType::Artifact),
    };
    let open_hand = Ability::Spell(Body {
        effects: vec![Effect::Reveal(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(me()),
            filter: Filter::Card,
        })],
        ..Default::default()
    });
    let pitch = Ability::Casting(Box::new(Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::Move {
            set: artifacts(Zone::Hand),
            count: 1,
            to: Destination::Exile,
        }],
    }))));
    let put_land = Ability::Spell(Body {
        effects: vec![
            Effect::Draw(me(), Num::Fixed(1)),
            Effect::PutFromHand {
                filter: Filter::Type(CardType::Land),
                upto: 1,
                tapped: false,
            },
        ],
        ..Default::default()
    });
    let mut hideout = card(
        CardType::Land,
        0,
        vec![Ability::Enter(Box::new(Entry {
            price: Some(Price {
                part: CostPart::RevealCards {
                    count: Some(1),
                    filter: Filter::Type(CardType::Artifact),
                },
                then: Priced::Tapped,
                or_control: false,
                must: false,
            }),
            ..Default::default()
        }))],
    );
    hideout.card.cost = None;
    let each_toss = Ability::Spell(Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::Discard(Box::new(Discard::Cards {
                players: PlayerSet::One(PlayerRef::Bound(0)),
                count: Num::Fixed(1),
                random: false,
            }))],
        }))],
        ..Default::default()
    });
    let secret = |one: Secret| {
        Ability::Spell(Body {
            effects: vec![
                Effect::ForEachPlayer(Box::new(ForEach {
                    binding: 0,
                    seats: Seats::All,
                    body: vec![Effect::Secret(one)],
                })),
                Effect::Secret(Secret::Reveal),
            ],
            ..Default::default()
        })
    };
    let me_of = PlayerRef::Bound(0);
    let secrets = secret(Secret::Number(me_of, 0, 9));
    let words = secret(Secret::Word {
        by: me_of,
        of: me_of,
        words: 3,
        open: false,
    });
    let ballot = secret(Secret::Player(me_of, PlayerSet::All));
    let seek = Ability::Spell(Body {
        effects: vec![
            Effect::Library(Box::new(Library::Search {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: Filter::Type(CardType::Artifact),
                max: 1,
                exact: false,
                into: 0,
            })),
            Effect::May(vec![Effect::Library(Box::new(Library::Put {
                from: Chosen::Selected(0),
                to: Dest::Battlefield,
                tapped: false,
                controller: PlayerRef::You,
            }))]),
            Effect::Library(Box::new(Library::Shuffle(me()))),
        ],
        ..Default::default()
    });
    let creature = CardType::Creature;
    let gives = Ability::Static(StaticAbility {
        scope: Scope::Objects(artifacts(Zone::Hand)),
        changes: vec![Change::GrantAbility(Box::new(Ability::Keyword(
            Keyword::Miracle(cost(9)),
        )))],
        cond: None,
    });
    RealBook::of(&[
        &card(creature, 9, vec![]),
        &card(creature, 9, vec![opener]),
        &card(creature, 9, vec![Ability::Keyword(Keyword::Miracle(cost(9)))]),
        &card(CardType::Sorcery, 0, vec![look]),
        &card(CardType::Instant, 9, vec![]),
        &card(CardType::Sorcery, 0, vec![put]),
        &card(CardType::Artifact, 9, vec![]),
        &card(creature, 0, vec![comes]),
        &card(CardType::Sorcery, 0, vec![each]),
        &card(CardType::Sorcery, 0, vec![show]),
        &card(CardType::Sorcery, 0, vec![toss, drawn.clone()]),
        &card(CardType::Sorcery, 0, vec![deep.clone()]),
        &card(CardType::Instant, 0, vec![deep]),
        &card(CardType::Sorcery, 0, vec![open_hand]),
        &card(CardType::Sorcery, 0, vec![pitch, drawn]),
        &card(CardType::Sorcery, 0, vec![put_land]),
        &hideout,
        &card(CardType::Sorcery, 0, vec![each_toss]),
        &card(CardType::Sorcery, 0, vec![secrets]),
        &card(CardType::Sorcery, 0, vec![seek]),
        &card(creature, 0, vec![gives]),
        &card(CardType::Sorcery, 0, vec![words]),
        &card(CardType::Sorcery, 0, vec![ballot]),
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

/// The same, but a land that may be put onto the battlefield is, and the last of two bare options is
/// taken, as by who does not reveal a card for it.
fn answer_for_land(a: &Ask) -> Answer {
    let land = (a.options.iter()).find(|o| o.card == Some(i64::from(HIDEOUT)) && a.kind == "choose");
    let bare = a.kind == "choose" && a.options.iter().all(|o| o.act == "choose" && o.own.is_none());
    let taken = land.or(a.options.last().filter(|_| bare));
    taken.map_or_else(
        || answer(a),
        |o| Answer {
            tag: a.tag,
            ids: vec![o.id],
        },
    )
}

/// The same, but an artifact card that a search may find is taken.
fn answer_finding(a: &Ask) -> Answer {
    let found = (a.options.iter()).find(|o| o.card == Some(i64::from(RELIC)) && a.kind == "choose");
    found.map_or_else(
        || answer(a),
        |o| Answer {
            tag: a.tag,
            ids: vec![o.id],
        },
    )
}

/// A game in which seat 0's library is all [`PLAIN`] but for `cards` (place, card).
fn deal_alone(cards: &[(usize, u16)]) -> Session<RealBook> {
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
    Session::new(book(), vec![String::new(); 20], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// The same with a spectator.
fn deal(cards: &[(usize, u16)]) -> Session<RealBook> {
    let mut s = deal_alone(cards);
    s.watch(view::PUBLIC).unwrap_or_else(|e| panic!("{e}"));
    s
}

/// Plays the game of `cards` ([`deal`]), answered `by`. Once seats 1 to 3 have been asked `until` times they concede.
/// Returns every line each seat, and last the spectator, was sent, and how often seat 0 was asked.
fn play(cards: &[(usize, u16)], until: u64, by: fn(&Ask) -> Answer) -> ([Vec<String>; N + 1], usize) {
    let mut s = deal(cards);
    let mut told: [Vec<String>; N + 1] = Default::default();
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
        told[N].extend(s.take_watch());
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
        s.answer(seat, &by(&a))
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    (told, asked)
}

/// Plays both games and compares what seats 1 to 3 were sent; `more`: how many more questions
/// seat 0 was asked in the first.
fn same(what: &str, one: &[(usize, u16)], other: &[(usize, u16)], more: usize) {
    same_by(answer, what, one, other, more);
}

type Cards<'a> = &'a [(usize, u16)];

fn same_by(by: fn(&Ask) -> Answer, what: &str, one: Cards, other: Cards, more: usize) {
    same_for(40, by, what, (one, other), more);
}

/// The same in games in which seats 1 to 3 are asked `until` times.
fn same_for(until: u64, by: fn(&Ask) -> Answer, what: &str, (one, other): (Cards, Cards), more: usize) {
    let ((a, m), (b, n)) = (play(one, until, by), play(other, until, by));
    assert_eq!(m, n + more, "{what}: how often seat 0 was asked");
    for seat in 1..=N {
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

/// The creature is cast on the first turn; the card drawn on the second is given miracle, and nobody
/// else learns that its owner was asked (CR 702.94a).
#[test]
fn a_question_about_a_drawn_card_that_was_given_miracle_leaves_no_trace() {
    let (one, other) = (&[(3, GIVER), (8, RELIC)], &[(3, GIVER)]);
    same_for(120, answer, "given miracle", (one, other), 1);
}

/// Nothing among the cards looked at may be taken, so nothing is asked; or something may, and is not.
#[test]
fn a_question_about_cards_looked_at_leaves_no_trace() {
    let look = (0, LOOK);
    same("look", &[look, (9, QUICK_SPELL)], &[look], 1);
}

/// No card in the hand may be put onto the battlefield, so nothing is asked; or one may, and is not.
#[test]
fn a_question_about_a_card_to_put_from_the_hand_leaves_no_trace() {
    let put = (0, PUT);
    same("put", &[put, (3, RELIC)], &[put], 1);
}

/// A player need not find a card of the kind they search for (CR 701.23b): who declines to find one, or to put onto
/// the battlefield the one they found, looks the same as who has none in the library.
#[test]
fn a_question_about_a_card_to_find_in_the_library_leaves_no_trace() {
    let seek = (0, SEEK);
    same("not found", &[seek, (20, RELIC)], &[seek], 1);
    same_by(answer_finding, "found, not put", &[seek, (20, RELIC)], &[seek], 2);
}

#[test]
fn a_question_of_a_trigger_about_a_card_of_the_hand_leaves_no_trace() {
    let comes = (0, COMES);
    same("comes", &[comes, (3, RELIC)], &[comes], 1);
}

/// The same after the spell drew a card, which the others are told of with the rest.
#[test]
fn a_question_about_cards_looked_at_after_a_draw_leaves_no_trace() {
    let deep = (0, DEEP);
    same("deep", &[deep, (10, QUICK_SPELL)], &[deep], 1);
}

/// The first card drawn in the turn has miracle, and an instant cast in the upkeep draws it (CR 702.94a):
/// its holder is asked while that spell still has cards to look at.
#[test]
fn a_question_about_a_card_drawn_as_a_spell_resolves_leaves_no_trace() {
    let deep = (0, QUICK_DEEP);
    same("drawn by a spell", &[deep, (7, MIRACLE)], &[deep], 1);
}

/// The others know one artifact card of the hand, which was revealed, and seat 0 is asked in both games;
/// whether it holds a second one, that nobody saw, shows in neither.
#[test]
fn a_hidden_card_beside_a_known_one_leaves_no_trace() {
    let known = [(0, OPEN_HAND), (1, PUT), (2, RELIC)];
    let mut both = known.to_vec();
    both.push((8, RELIC));
    same("known and hidden", &both, &known, 0);
}

/// Only who holds an artifact card may exile it instead of paying (CR 118.9), so only they are asked.
#[test]
fn a_question_about_a_cost_paid_from_the_hand_leaves_no_trace() {
    let pitch = (0, PITCH);
    same("cost", &[pitch, (3, RELIC)], &[pitch], 1);
}

/// A land that a spell puts onto the battlefield asks who holds an artifact card whether they reveal it.
#[test]
fn a_question_of_an_entering_land_about_the_hand_leaves_no_trace() {
    let land = [(0, PUT_LAND), (1, HIDEOUT)];
    let relic = [land[0], land[1], (3, RELIC)];
    same_by(answer_for_land, "land", &relic, &land, 1);
}

/// Every player sees the cards that are revealed (CR 701.20a), whether or not one of them may be taken.
#[test]
fn a_card_revealed_and_put_on_the_bottom_at_once_is_named_to_all() {
    for cards in [&[(0, SHOW), (9, QUICK_SPELL)][..], &[(0, SHOW)]] {
        let (told, _) = play(cards, 25, answer);
        for (seat, lines) in told.iter().enumerate().skip(1) {
            let events = lines.iter().flat_map(|l| l.split("{\"k\":"));
            let shown: Vec<&str> = events.filter(|e| e.starts_with("\"reveal\"")).collect();
            assert_eq!(shown.len(), 3, "seat {seat}: {shown:?}");
            assert!(shown.iter().all(|e| e.contains("\"card\":")), "seat {seat}: {shown:?}");
        }
    }
}

/// The caster leaves while they choose the card to discard as a cost: the cast is undone (CR 800.4a,
/// 733.1), and nobody who was not told of it is told that something was undone.
#[test]
fn a_cast_undone_before_it_was_told_is_not_told() {
    at_choice(&[(0, TOSS)], |s, _| {
        let before: Vec<String> = (1..N as u8).flat_map(|q| s.take_out(q)).collect();
        assert!(before.iter().all(|l| !l.contains("\"k\":\"cast\"")), "{before:?}");
        s.concede(0).unwrap_or_else(|e| panic!("{}", e.reason()));
        let mut told: Vec<String> = (1..N as u8).flat_map(|q| s.take_out(q)).collect();
        told.extend(s.take_watch());
        assert!(told.len() >= N, "{told:?}");
        for line in &told {
            assert!(!line.contains("rollback") && !line.contains("\"k\":\"cast\""), "{line}");
        }
    });
}

/// Each player in turn: seat 0 is asked or not, nobody else holds an artifact card.
#[test]
fn a_question_to_each_player_about_their_hand_leaves_no_trace() {
    let each = (0, EACH);
    same("each", &[each, (3, RELIC)], &[each], 1);
}

/// Plays the game of `cards` until seat 0 is asked to choose, then `f`.
fn at_choice(cards: &[(usize, u16)], f: impl FnOnce(&mut Session<RealBook>, &Ask)) {
    at_choice_of(deal(cards), f);
}

fn at_choice_of(mut s: Session<RealBook>, f: impl FnOnce(&mut Session<RealBook>, &Ask)) {
    loop {
        let ask = (0..N as u8).find_map(|seat| {
            let lines = s.take_out(seat);
            let last = wire::read(lines.last()?).ok()?;
            (wire::kind(&last) == "decision").then(|| (seat, wire::read_ask(&last).ok()))
        });
        let Some((seat, Some(a))) = ask else {
            panic!("a posed decision was sent")
        };
        s.take_watch();
        if a.kind == "choose" {
            assert_eq!(seat, 0);
            return f(&mut s, &a);
        }
        s.answer(seat, &answer(&a))
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
}

fn kinds(lines: &[String]) -> Vec<String> {
    let read = |l: &String| wire::read(l).unwrap_or_else(|e| panic!("{e}"));
    lines.iter().map(|l| wire::kind(&read(l)).to_string()).collect()
}

/// While seat 0 is asked, a seat that joins again and a spectator are shown the game as it was before
/// what they are not told yet: seat 0's spell on the stack, and seat 0 has not drawn. The answer brings
/// the rest.
#[test]
fn a_view_asked_for_during_such_a_question_shows_the_game_before_it() {
    at_choice(&[(0, PUT), (3, RELIC)], |s, a| {
        let (one, all) = (s.resync(1), s.resync_watch());
        assert_eq!((kinds(&one), kinds(&all)), (vec!["view".into()], vec!["view".into()]));
        for line in [&one[0], &all[0]] {
            assert!(line.contains("\"seat\":0,\"life\":20,\"hand\":7,\"library\":32"), "{line}");
            assert!(line.contains("\"z\":\"stack\""), "{line}");
        }
        assert!(s.take_out(1).is_empty() && s.take_out(2).is_empty());
        assert_eq!(s.resync(0).len(), 2, "who is asked sees the game");
        s.answer(0, &answer(a))
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        let told = s.take_out(1);
        assert_eq!(kinds(&told)[0], "update");
        assert!(told[0].contains("\"k\":\"draw\""), "{told:?}");
        assert!(!s.take_out(2).is_empty() && !s.take_watch().is_empty());
    });
}

/// A spectator who comes while seat 0 is asked sees what the seats that wait see, and is told the rest
/// with them.
#[test]
fn a_spectator_who_comes_during_such_a_question_sees_the_game_before_it() {
    at_choice_of(deal_alone(&[(0, PUT), (3, RELIC)]), |s, a| {
        s.watch(view::PUBLIC).unwrap_or_else(|e| panic!("{e}"));
        let seen = s.resync_watch();
        assert!(seen[0].contains("\"seat\":0,\"life\":20,\"hand\":7,\"library\":32"), "{seen:?}");
        s.answer(0, &answer(a))
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        let told = s.take_watch();
        assert!(told[0].contains("\"k\":\"draw\""), "{told:?}");
    });
}

/// Four players choose one after the other, and each choice is public once made: each player is told of
/// all the earlier ones before they answer (CR 101.4, 608.2c), those who come later at their own turn,
/// and in the end everybody was told the same events in the same order.
#[test]
fn who_is_asked_knows_every_earlier_public_choice() {
    at_choice_of(deal(&[(0, EACH_TOSS)]), |s, first| {
        let mut ask = first.clone();
        let mut told: [Vec<String>; N + 1] = Default::default();
        for seat in 0..N as u8 {
            assert_eq!((ask.seat, ask.kind.as_str()), (seat, "choose"));
            let seen = tossed(&told[usize::from(seat)]);
            let all: Vec<i64> = (0..i64::from(seat)).collect();
            assert_eq!(seen, all, "seat {seat} at its choice");
            for later in &told[usize::from(seat) + 1..] {
                assert!(tossed(later).is_empty(), "who isn't asked yet: {later:?}");
            }
            s.answer(seat, &answer(&ask))
                .unwrap_or_else(|e| panic!("{}", e.reason()));
            for q in 0..N as u8 {
                let lines = s.take_out(q);
                let last = lines.last().and_then(|l| wire::read(l).ok());
                if let Some(v) = last.filter(|v| wire::kind(v) == "decision") {
                    ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                }
                told[usize::from(q)].extend(lines);
            }
            told[N].extend(s.take_watch());
        }
        for (q, lines) in told.iter().enumerate() {
            assert_eq!(tossed(lines), [0, 1, 2, 3], "seat {q} in the end");
        }
    });
}

/// Four players choose a number, a word or a player secretly, seat 1 one or another. Until the last has chosen, every other seat and the
/// spectator are sent the same to the byte in both games, and nobody is sent a chosen number; then all four are told
/// at once (CR 101.4).
#[test]
fn a_secret_choice_is_sent_to_nobody_before_all_are_revealed() {
    // The card, what seat 1 takes in the two games, what the others take, and those as they are told: a player by
    // their bit.
    secret_until_shown(SECRETS, (3, 7, 5), |n| n);
    secret_until_shown(WORDS, (1, 3, 2), |n| n);
    secret_until_shown(BALLOT, (0, 3, 2), |seat| 1 << seat);
}

fn secret_until_shown(spell: u16, (one, other, rest): (i64, i64, i64), told_as: fn(i64) -> i64) {
    let numbers = |of_one: i64| {
        let mut out: [Vec<String>; N + 1] = Default::default();
        at_choice_of(deal(&[(0, spell)]), |s, first| {
            let mut ask = first.clone();
            for seat in 0..N as u8 {
                assert_eq!((ask.seat, ask.kind.as_str()), (seat, "choose"));
                let told = out.iter().flatten().any(|l| l.contains("{\"k\":\"chose\""));
                assert!(!told, "seat {seat} is still to choose");
                let n = if seat == 1 { of_one } else { rest };
                let picked = ask.options.iter().find(|o| o.target_seat.or(o.n) == Some(n));
                let ids = vec![picked.map_or_else(|| panic!("{ask:?}"), |o| o.id)];
                s.answer(seat, &Answer { tag: ask.tag, ids })
                    .unwrap_or_else(|e| panic!("{}", e.reason()));
                for q in 0..N as u8 {
                    let lines = s.take_out(q);
                    let last = lines.last().and_then(|l| wire::read(l).ok());
                    if let Some(v) = last.filter(|v| wire::kind(v) == "decision") {
                        ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                    }
                    out[usize::from(q)].extend(lines);
                }
                out[N].extend(s.take_watch());
            }
        });
        out
    };
    let (three, seven) = (numbers(one), numbers(other));
    let shown = |l: &String| l.contains("{\"k\":\"chose\"");
    for seat in (0..=N).filter(|&q| q != 1) {
        let (a, b) = (&three[seat], &seven[seat]);
        let before = a.iter().position(shown).unwrap_or(a.len());
        assert_eq!(a[..before], b[..before], "seat {seat} can tell the two games apart");
        for (lines, n) in [(a, told_as(one)), (b, told_as(other))] {
            let all: Vec<&str> = lines.iter().flat_map(|l| l.split("{\"k\":\"chose\"").skip(1)).collect();
            assert_eq!(all.len(), N, "seat {seat}: {all:?}");
            assert!(all[1].contains("\"seat\":1,") && all[1].contains(&format!("\"n\":{n}")), "{all:?}");
        }
    }
}

/// The owners of the cards that `lines` tell were put into a graveyard, each named, in order.
fn tossed(lines: &[String]) -> Vec<i64> {
    let events = lines.iter().flat_map(|l| l.split("{\"k\":").skip(1));
    let moved = events.filter(|e| {
        let cause = format!("\"cause\":{}", Cause::Discard as u8);
        e.starts_with("\"move\"") && e.split(['}', ',']).any(|w| w == cause)
    });
    moved
        .map(|e| {
            assert!(e.contains("\"card\":"), "{e}");
            let own = e.split("\"own\":").nth(1).and_then(|t| t.chars().next());
            own.and_then(|c| c.to_digit(10)).map_or(-1, i64::from)
        })
        .collect()
}

/// The questions for attackers and blockers are not held (`Session::waits`). Where every attack or
/// block is taxed they are asked only of a player who can pay, so mana from a card in hand would show
/// that card (#7775). The two cards that give such mana (CR 605.1a, 113.6j) are refused for now. When
/// this test fails, one of them is read: first hold those two questions as well, with the test that
/// the issue describes, then delete this one.
#[test]
fn no_card_gives_mana_from_the_hand_while_attacks_and_blocks_are_not_held() {
    const FROM_HAND: [&str; 2] = [
        "44e0ffa3-8915-4c1f-8f1a-4aeea1365f07",
        "6b0e23cf-7d68-4329-86db-7adc26abd86b",
    ];
    let Some(dir) = gx_front::ogram::default_dir() else {
        assert!(std::env::var_os("GX_ORACLE_REQUIRE").is_none(), "{}", gx_front::ogram::ABSENT);
        println!("hidden_questions: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("the release opens");
    let verdicts = gx_front::lower::verdicts_shared(&rel).expect("the faces decode");
    for card in FROM_HAND {
        let (_, refused) = verdicts
            .iter()
            .find(|(id, _)| *id == card)
            .expect("the release has the card");
        assert!(!refused.is_empty(), "{card} is read: see #7775 before it is switched on");
    }
}
