// card-data: none (every card is invented in the IR)
//! No line names an object its reader does not know by anything that tells which card it is (CR 400.2, 402.3,
//! 406.3, 708.5): not the slot, which a card keeps for the whole game, nor the order of several. What was sent
//! answers, and a game played again gives the same numbers. Every card is invented in the IR; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{
    Body, ChooseCards, Counter, Destination, Effect, KeywordAct, ManifestKind, Players, Recipient, Target,
    TargetKind,
};
use gx_front::ir::enter::Entry;
use gx_front::ir::keyword::Keyword;
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::library::Library;
use gx_front::ir::players::{ForEach, Seats};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_policy::registry;
use gx_server::bot::Policy;
use gx_server::deal::Deal;
use gx_server::json::Out;
use gx_server::record::{self, FileSink, Happened, Header, Pins};
use gx_server::session::{Answer, Dv, N, Session, Setup, St};
use gx_server::view::{Defs, For, Numbers, PUBLIC, write_event, write_view};
use gx_server::wire::{self, Ask};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// A creature nobody can pay for.
const PLAIN: u16 = 1;
/// Two others.
const ONE: u16 = 2;
const TWO: u16 = 3;
/// A free sorcery: manifest the top two cards of your library.
const DOWN: u16 = 4;
/// A free sorcery: destroy target creature.
const SHOT: u16 = 5;
/// A free sorcery: reveal your hand, then each player in turn puts a card from their hand on the bottom of their
/// library.
const OPEN: u16 = 6;
/// A free creature.
const FREE: u16 = 7;
/// A free sorcery: gain control of all creatures until end of turn.
const TAKE: u16 = 8;
/// A free 5/5 creature.
const BIG: u16 = 9;
/// Another, with trample.
const TRAMPLER: u16 = 10;
/// A free 8/8 with trample over planeswalkers.
const OVER: u16 = 11;
/// A free planeswalker with two loyalty.
const WALKER: u16 = 12;
/// A free sorcery: exile the top card of your library face down, shuffle target creature into its owner's library
/// (starting on top, so slot 1 stays at position 0), then draw a card (CR 406.3, 701.24a, 400.2).
const TUCK: u16 = 13;
/// A second free 1/1 creature, distinct from `FREE`.
const OTHER: u16 = 14;
/// A free sorcery: gain control of all creatures indefinitely.
const STEAL: u16 = 15;
/// A free 5/5 creature with haste.
const HASTY: u16 = 16;
/// Like `TUCK`, putting the target on the bottom before shuffling (so slot 9 stays at position 0).
const TUCK_BOT: u16 = 17;
/// Three free 1/1 creatures with upkeep gain-life triggers.
const TRIG_A: u16 = 18;
const TRIG_B: u16 = 19;
const TRIG_C: u16 = 20;

/// The store's slots; every number past them stands for a hidden object.
const SLOTS: i64 = 160 * N as i64;

fn card(types: CardType, generic: u8, effects: Vec<Effect>, targets: Vec<Target>) -> Lowered {
    let body = Body {
        effects,
        targets,
        ..Default::default()
    };
    let spell = types == CardType::Sorcery;
    Lowered {
        oracle_id: format!("invented-{generic}-{}-{}", body.effects.len(), body.targets.len()),
        card: Card {
            types: vec![types],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: (!spell).then_some((1, 1)),
            abilities: if spell { vec![Ability::Spell(body)] } else { vec![] },
            ..Card::default()
        },
        ..Default::default()
    }
}

fn book() -> RealBook {
    let down = Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who: PlayerRef::You,
        library: None,
        kind: ManifestKind::Manifest,
        count: Num::Fixed(2),
    }));
    let shot = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let hand = |who| ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(who)),
        filter: Filter::Card,
    };
    let under = Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats: Seats::All,
        body: vec![Effect::ChooseCards(Box::new(ChooseCards {
            player: PlayerRef::Bound(0),
            set: hand(PlayerRef::Bound(0)),
            n: 1,
            upto: false,
            to: Some(Destination::LibraryBottom),
            tapped: false,
        }))],
    }));
    let take = Effect::Continuous(Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::Control],
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
    });
    let mut big = card(CardType::Creature, 0, vec![], vec![]);
    (big.oracle_id, big.card.pt) = ("invented-big".into(), Some((5, 5)));
    let tramples = |id: &str, pt, k| {
        let mut c = card(CardType::Creature, 0, vec![], vec![]);
        (c.oracle_id, c.card.pt, c.card.abilities) = (id.into(), Some((pt, pt)), vec![Ability::Keyword(k)]);
        c
    };
    let mut walker = card(CardType::Planeswalker, 0, vec![], vec![]);
    (walker.oracle_id, walker.card.pt) = ("invented-walker".into(), None);
    walker.card.abilities = vec![Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::Loyalty, Num::Fixed(2))],
        ..Entry::default()
    }))];
    let open = vec![Effect::Reveal(hand(PlayerRef::You)), under];
    let tuck = |dest| {
        vec![
            Effect::Library(Box::new(Library::ExileTopFaceDown {
                player: PlayerRef::You,
                n: Num::Fixed(1),
            })),
            Effect::Move(ObjSet::One(ObjRef::Target(0)), dest),
            Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(PlayerRef::You)))),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)),
        ]
    };
    let steal = Effect::Continuous(Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::Control],
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
    });
    let plain = |n| card(CardType::Creature, n, vec![], vec![]);
    let mut other = plain(0);
    other.oracle_id = "invented-other".into();
    let trig = |id: &str| {
        let mut c = plain(0);
        c.oracle_id = id.into();
        c.card.abilities = vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players: PlayerSet::All,
            },
            body: Body {
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Num::Fixed(1),
                )],
                ..Default::default()
            },
        }];
        c
    };
    RealBook::of(&[
        &plain(9),
        &plain(10),
        &plain(11),
        &card(CardType::Sorcery, 0, vec![down], vec![]),
        &card(CardType::Sorcery, 0, vec![shot], vec![target.clone()]),
        &card(CardType::Sorcery, 0, open, vec![]),
        &plain(0),
        &Lowered {
            oracle_id: "invented-taking".into(),
            ..card(CardType::Sorcery, 0, vec![take], vec![])
        },
        &big,
        &tramples("invented-trample", 5, Keyword::Trample),
        &tramples("invented-trample-over", 8, Keyword::TrampleOverPlaneswalkers),
        &walker,
        &Lowered {
            oracle_id: "invented-tuck".into(),
            ..card(
                CardType::Sorcery,
                0,
                tuck(Destination::LibraryTop),
                vec![target.clone()],
            )
        },
        &other,
        &Lowered {
            oracle_id: "invented-steal".into(),
            ..card(CardType::Sorcery, 0, vec![steal], vec![])
        },
        &tramples("invented-hasty", 5, Keyword::Haste),
        &Lowered {
            oracle_id: "invented-tuck-bot".into(),
            ..card(
                CardType::Sorcery,
                0,
                tuck(Destination::LibraryBottom),
                vec![target],
            )
        },
        &trig("invented-trig-a"),
        &trig("invented-trig-b"),
        &trig("invented-trig-c"),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// A game in which seat 0 manifests `ONE` and `TWO` (`turned`: `TWO` and `ONE`), which trade their two slots, and
/// seat 1 destroys one of them. Watched by the public spectator.
fn game(seed: u64, turned: bool) -> Session<RealBook> {
    let mut decks = vec![vec![PLAIN; 40]; N];
    decks[0][2] = DOWN;
    // The first player draws one (CR 103.8c), then two are manifested.
    (decks[0][8], decks[0][9]) = (ONE, TWO);
    decks[1][2] = SHOT;
    let mut libraries = decks.clone();
    if turned {
        libraries[0].swap(8, 9);
    }
    dealt(seed, decks, libraries)
}

/// A game of these decks and libraries, watched by the public spectator.
fn dealt(seed: u64, decks: Vec<Vec<u16>>, libraries: Vec<Vec<u16>>) -> Session<RealBook> {
    start(setup_of(seed, decks, libraries))
}

fn setup_of(seed: u64, decks: Vec<Vec<u16>>, libraries: Vec<Vec<u16>>) -> Setup {
    Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 2,
        seed,
        deal: Some(Deal {
            seed: 1,
            toss: 0,
            libraries,
        }),
        ..Default::default()
    }
}

/// The game of `setup`, watched by the public spectator.
fn start(setup: Setup) -> Session<RealBook> {
    let names = vec![String::new(); 7];
    let mut s = Session::new(book(), names, setup).unwrap_or_else(|e| panic!("{e}"));
    s.watch(PUBLIC).unwrap_or_else(|e| panic!("{e}"));
    s
}

/// Everything one game wrote: the lines of each seat and of the spectator.
type Told = [Vec<String>; N + 1];

/// Plays on until `stop` says so of a decision, which it returns.
fn play(s: &mut Session<RealBook>, told: &mut Told, stop: impl Fn(&Ask) -> bool) -> (u8, Ask) {
    for _ in 0..400 {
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
        let (seat, a) = ask.expect("a decision was sent");
        if stop(&a) {
            return (seat, a);
        }
        let first = ["keep", "cast", "done", "pass"]
            .iter()
            .find_map(|w| a.options.iter().find(|o| o.act == *w))
            .or(a.options.first());
        let ids = vec![first.map_or(0, |o| o.id)];
        s.answer(seat, &Answer { tag: a.tag, ids })
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    panic!("the game never came to it");
}

/// Each number after `key` in `line`, and whether a card is named right after it.
fn numbers(line: &str, key: &str) -> Vec<(i64, bool)> {
    let after = line.split(key).skip(1);
    let read = after.map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let n = rest[..end].parse().unwrap_or_else(|e| panic!("{e}: {line}"));
        (n, rest[end..].starts_with(",\"card\""))
    });
    read.collect()
}

/// `lines` with each number of a hidden object written as how many others came before it.
fn as_met(lines: &[String]) -> Vec<String> {
    let mut met: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    for l in lines {
        let mut text = l.clone();
        for (n, _) in numbers(l, "\"o\":").into_iter().chain(numbers(l, "\"was\":")) {
            if n >= SLOTS {
                let at = met.iter().position(|&m| m == n).unwrap_or_else(|| {
                    met.push(n);
                    met.len() - 1
                });
                text = text.replace(&format!("\":{n},"), &format!("\":#{at},"));
            }
        }
        out.push(text);
    }
    out
}

fn targets(a: &Ask) -> bool {
    a.options.first().is_some_and(|o| o.act == "choose")
}

/// CR 701.40a, 708.5: two games that differ only in which of the two cards was on top send seats 1 to 3 and the
/// spectator the same, down to the names given to what lies face down.
#[test]
fn the_seats_that_do_not_know_a_card_are_sent_the_same_whichever_it_is() {
    let read = |turned| {
        let (mut s, mut told) = (game(7, turned), Told::default());
        play(&mut s, &mut told, targets);
        for (who, line) in (0..N as u8).map(|q| (q, s.resync(q)[0].clone())).collect::<Vec<_>>() {
            told[usize::from(who)].push(line);
        }
        told[N].extend(s.resync_watch());
        told
    };
    let (a, b) = (read(false), read(true));
    for who in 1..=N {
        let mut unknown = 0;
        for l in &a[who] {
            for (n, _) in numbers(l, "\"o\":").into_iter().filter(|x| !x.1) {
                assert!(n >= SLOTS, "reader {who} is told slot {n}: {l}");
                unknown += 1;
            }
        }
        assert!(unknown > 4, "reader {who} was told of {unknown} hidden objects");
        assert_eq!(as_met(&a[who]), as_met(&b[who]), "reader {who}");
    }
    let own = a[0].iter().filter(|l| l.contains("\"o\":8,\"card\":2,"));
    assert!(own.count() > 0, "seat 0 knows its card (CR 708.5)");
}

/// The option on a face-down creature is answered by the id the seat was sent; the engine's own code, which holds the
/// slot, is refused, or a guess would tell the slot. Then the creature that died is named with the number it had.
#[test]
fn what_was_sent_answers_and_a_guessed_slot_does_not() {
    let (mut s, mut told) = (game(7, false), Told::default());
    let (seat, a) = play(&mut s, &mut told, targets);
    assert_eq!(seat, 1);
    let codes = s.posed().expect("posed").codes.clone();
    assert_eq!((codes.len(), a.options.len()), (2, 2));
    for c in codes {
        assert!(a.options.iter().all(|o| o.id != c), "option {c} holds a slot");
        let guess = Answer {
            tag: a.tag,
            ids: vec![c],
        };
        assert!(s.answer(seat, &guess).is_err(), "a guessed slot was taken");
    }
    let pick = &a.options[1];
    let n = pick.n.expect("an object") - 16;
    s.answer(seat, &Answer {
        tag: a.tag,
        ids: vec![pick.id],
    })
    .unwrap_or_else(|e| panic!("{}", e.reason()));
    play(&mut s, &mut told, |a| a.turn > 2);
    for (who, lines) in told.iter().enumerate().skip(1) {
        let died = lines.iter().any(|l| l.contains(&format!("\"was\":{n},")));
        assert_eq!(died, who == 1, "reader {who} has its own number for it");
        let named = lines.iter().filter(|l| l.contains("\"was\":"));
        assert!(named.count() > 0, "reader {who} is told what died");
    }
}

/// The order of two hidden objects does not tell their slots' order: over some games either comes first.
#[test]
fn the_first_of_two_is_either() {
    let first = |seed| {
        let (mut s, mut told) = (game(seed, false), Told::default());
        let (seat, a) = play(&mut s, &mut told, targets);
        s.answer(seat, &Answer {
            tag: a.tag,
            ids: vec![a.options[0].id],
        })
        .unwrap_or_else(|e| panic!("{}", e.reason()));
        play(&mut s, &mut told, |a| a.turn > 2);
        told[2].iter().any(|l| l.contains(&format!("\"card\":{ONE},")))
    };
    let n = (0..12).filter(|&seed| first(seed)).count();
    assert!(n > 0 && n < 12, "the lower slot came first in {n} of 12");
}

/// A game played again from its record, which holds the engine's codes, sends the same numbers.
#[test]
fn a_replayed_game_gives_the_same_numbers() {
    let (mut s, mut told) = (game(7, false), Told::default());
    play(&mut s, &mut told, targets);
    let line = s.export();
    let mut again =
        Session::replay(book(), vec![String::new(); 7], &line).unwrap_or_else(|e| panic!("{e}"));
    again.watch(PUBLIC).unwrap_or_else(|e| panic!("{e}"));
    for q in 0..N as u8 {
        assert_eq!(s.resync(q), again.resync(q), "seat {q}");
    }
    let view = |l: Vec<String>| l[0][l[0].find("\"view\":{").expect("a view")..].to_string();
    assert_eq!(view(s.resync_watch()), view(again.resync_watch()));
}

/// Seat 0 shows its hand and puts its card `pick` under its library, then each other seat one of its own. Every line
/// that was sent until the turn ends, and the views of seats 2 and 3 and the spectator, as seat 0 and as seat 1 choose.
fn shown_and_hidden(seed: u64, pick: usize) -> (Told, [[Vec<String>; 3]; 2]) {
    let mut decks = vec![vec![PLAIN; 40]; N];
    (decks[0][2], decks[0][3], decks[0][4]) = (OPEN, ONE, TWO);
    let (mut s, mut told) = (dealt(seed, decks.clone(), decks), Told::default());
    let mut views = Vec::new();
    for asked in 0..2 {
        let (seat, a) = play(&mut s, &mut told, targets);
        assert_eq!(seat, asked, "who chooses");
        views.push([s.resync(2), s.resync(3), s.resync_watch()]);
        let one = |o: &wire::Opt| o.card == Some(i64::from([ONE, TWO][pick]));
        let of = a.options.iter().find(|o| asked == 0 && one(o));
        let ids = vec![of.unwrap_or(&a.options[0]).id];
        s.answer(seat, &Answer { tag: a.tag, ids })
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    play(&mut s, &mut told, |a| a.turn > 1);
    (told, views.try_into().unwrap_or_else(|_| panic!("two views")))
}

/// CR 400.2, 401.2, 402.3: all saw the hand, and not which of its cards went under the library. Seat 1 is told so as it
/// chooses, the others later; none of them can tell the two cards apart by a number. Who waits is shown the game, and
/// the numbers, as before. A number that is free again may come to another card by chance, which one game in some shows.
#[test]
fn a_card_of_a_shown_hand_is_not_followed_by_who_is_told_at_once_or_later() {
    let view = |l: &Vec<String>| l[0][l[0].find("\"view\":{").expect("a view")..].to_owned();
    let mut same = [0; N + 1];
    for seed in 7..12 {
        let ((a, seen), (b, _)) = (shown_and_hidden(seed, 0), shown_and_hidden(seed, 1));
        for who in 1..=N {
            let shown = a[who].iter().any(|l| l.contains(&format!("\"card\":{ONE},")));
            assert!(shown, "reader {who} was shown the hand");
            same[who] += u32::from(as_met(&a[who]) == as_met(&b[who]));
        }
        let [first, then] = seen.each_ref().map(|s| s.each_ref().map(view));
        assert_eq!(first, then, "who waits is shown the same");
    }
    assert!(same[1..].iter().all(|&k| k >= 3), "the two cards look alike in {same:?} of 5 games");
}

/// One recipient of [`Numbers`]: what it is told of `rows`, each with the numbers of that moment.
fn follow(nums: &mut Numbers, g: &mut St, who: u8, rows: &[Happened]) -> Vec<String> {
    let mut lines = Vec::new();
    nums.follow(who, rows, |nums, h| {
        let mut defs = Defs::default();
        let mut o = Out::new();
        let mut f = For {
            g: &mut *g,
            seat: who,
            defs: &mut defs,
            nums,
        };
        write_event(&mut o, &mut f, h);
        lines.push(o.finish());
    });
    nums.catch_up(who, g);
    lines
}

/// Emits `ev` and returns it with its objects as it left them, as the session's journal does.
fn happen(g: &mut St, d: &mut Dv, ev: Event) -> Happened {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
    let obj = |v: u32| g.slots.get(usize::from(v as u16)).copied();
    Happened {
        ev,
        objs: [obj(ev.a), obj(ev.b)],
        left: 0,
    }
}

/// Per kind of event in `line`, the numbers of the hidden objects it names first, in the order they come in.
fn hidden_first(line: &str) -> std::collections::BTreeMap<String, Vec<i64>> {
    let mut of = std::collections::BTreeMap::<String, Vec<i64>>::new();
    for e in line.split("{\"k\":\"").skip(1) {
        let kind = e.split('"').next().unwrap_or_default().to_owned();
        let first = numbers(e, "\"obj\":{\"o\":").first().copied();
        if let Some((n, false)) = first {
            of.entry(kind).or_default().push(n);
        }
    }
    of
}

/// Seats 0 and 1 each have two face-down creatures and a face-up one. Seat 0 attacks seat 1 with all of its own, and
/// seat 1 blocks with one of the face-down ones the attacker it is told as the last. What was sent from the attack on,
/// the ask for blockers as seat 1 got it, and the number of the attacker it blocked.
fn fight(seed: u64) -> (Told, String, i64) {
    let mut decks = vec![vec![PLAIN; 40]; N];
    (decks[0][2], decks[0][3]) = (DOWN, FREE);
    (decks[1][2], decks[1][3]) = (DOWN, FREE);
    let (mut s, mut told) = (dealt(seed, decks.clone(), decks), Told::default());
    let attacks = |a: &Ask| a.kind == "declare_attackers" && a.turn > 4;
    let (seat, a) = play(&mut s, &mut told, attacks);
    assert_eq!(seat, 0);
    let at = |o: &&wire::Opt| o.act == "attack" && o.target_seat == Some(1);
    let ids: Vec<u32> = a.options.iter().filter(at).map(|o| o.id).collect();
    assert_eq!(ids.len(), 3);
    told = Told::default();
    let answer = Answer { tag: a.tag, ids };
    s.answer(0, &answer).unwrap_or_else(|e| panic!("{}", e.reason()));
    let (seat, a) = play(&mut s, &mut told, |a| a.kind == "declare_blockers");
    assert_eq!(seat, 1);
    let ask = told[1].last().expect("the ask").clone();
    let attackers = numbers(&ask, "\"attacker\":{\"o\":");
    let last = attackers.last().expect("an attacker").0;
    // The options are in the order of the ask: a face-down creature blocks the last attacker.
    let k = attackers.iter().rposition(|x| x.0 == last).expect("one");
    let blocks: Vec<&wire::Opt> = a.options.iter().filter(|o| o.act == "block").collect();
    let answer = Answer {
        tag: a.tag,
        ids: vec![blocks[k].id],
    };
    s.answer(1, &answer).unwrap_or_else(|e| panic!("{}", e.reason()));
    play(&mut s, &mut told, |a| a.turn > 5);
    (told, ask, last)
}

/// CR 508.1, 509.1, 510.2, 708.5: who may not look at the face-down attackers and blockers is told of them in the order
/// of their numbers, which says nothing of their cards, and not in that of their slots or of their combat rows.
#[test]
fn what_face_down_creatures_do_at_once_is_told_in_the_order_of_their_numbers() {
    for seed in 0..8 {
        let (told, ask, blocked) = fight(seed);
        let mut seen = std::collections::BTreeSet::new();
        for (who, lines) in told.iter().enumerate().skip(1) {
            for l in lines {
                for (kind, n) in hidden_first(l) {
                    assert!(n.is_sorted(), "seed {seed}, reader {who}, {kind}: {n:?} in {l}");
                    if n.len() > 1 {
                        seen.insert(kind);
                    }
                }
            }
        }
        for kind in ["attack", "tap", "damage"] {
            assert!(seen.contains(kind), "seed {seed}: no two of {kind} in {seen:?}");
        }
        // The rows the blocks name go by the numbers too.
        let mut rows: Vec<(i64, i64)> = Vec::new();
        for o in ask.split("\"attacker_row\":").skip(1) {
            let row = o.split(',').next().and_then(|r| r.parse().ok()).expect("a row");
            rows.push((numbers(o, "\"attacker\":{\"o\":")[0].0, row));
        }
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [0, 1, 2], "seed {seed}: {rows:?}");
        // The answer reaches the attacker it was given for.
        let block = told[1].iter().find(|l| l.contains("{\"k\":\"block\"")).expect("a block");
        let block = &block[block.find("{\"k\":\"block\"").expect("a block")..];
        assert_eq!(numbers(block, "\"with\":{\"o\":")[0].0, blocked, "seed {seed}");
    }
}

/// CR 708.5: seat 1 gains control of the two face-down creatures of seat 0 until end of turn. Who may not look at them
/// is told of both changes of control, and of the looks after them, in the order of their numbers.
#[test]
fn hidden_creatures_change_control_in_the_order_of_their_numbers() {
    for seed in 0..12 {
        let mut decks = vec![vec![PLAIN; 40]; N];
        (decks[0][2], decks[1][2]) = (DOWN, TAKE);
        let (mut s, mut told) = (dealt(seed, decks.clone(), decks), Told::default());
        play(&mut s, &mut told, |a| a.turn > 2);
        for (who, lines) in told.iter().enumerate().skip(1) {
            let mut times = 0;
            for l in lines {
                let taken = |k: &str| k == "control" || k == "look";
                for (kind, n) in hidden_first(l).into_iter().filter(|x| taken(&x.0)) {
                    assert!(n.is_sorted(), "seed {seed}, reader {who}, {kind}: {n:?} in {l}");
                    times += u32::from(kind == "control" && n.len() == 2);
                }
            }
            // Gained, and given back; seat 1 knows them by then.
            assert_eq!(times, if who == 1 { 1 } else { 2 }, "seed {seed}, reader {who}");
        }
        let nums = |who: usize| -> Vec<i64> {
            let events = told[who].iter().flat_map(|l| l.split("{\"k\":\"").skip(1));
            let taken = events.filter(|e| e.starts_with("control\""));
            taken.map(|e| numbers(e, "\"obj\":{\"o\":")[0].0).collect()
        };
        let (own, other) = (nums(0), nums(N));
        assert_eq!((own.len(), other.len()), (4, 4), "seed {seed}");
        // The spectator meets the same two both times.
        assert_eq!(other[..2], other[2..], "seed {seed}");
    }
}

/// The number of the 5/5: it damages more creatures than any blocker does.
fn numbers_of_big(lines: &[String]) -> i64 {
    let events = lines.iter().flat_map(|l| l.split("{\"k\":\"").skip(1));
    let mut by = std::collections::BTreeMap::<i64, i64>::new();
    for e in events.filter(|e| e.starts_with("mark_damage\"")) {
        *by.entry(numbers(e, "\"with\":{\"o\":")[0].0).or_default() += 1;
    }
    by.into_iter().max_by_key(|x| x.1).expect("damage").0
}

/// The number `lines` give the object of card `card`, if they name one.
fn numbers_with(lines: &[String], card: u16) -> Option<i64> {
    let named = format!(",\"card\":{card},");
    lines.iter().flat_map(|l| l.split("\"o\":").skip(1)).find_map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        rest[end..].starts_with(&named).then(|| rest[..end].parse().ok())?
    })
}

/// The damage each creature was dealt, by the number it was told by.
fn dealt_to(lines: &[String]) -> Vec<(i64, i64)> {
    let events = lines.iter().flat_map(|l| l.split("{\"k\":\"").skip(1));
    let hurt = events.filter(|e| e.starts_with("mark_damage\""));
    let n = |e: &str| e.split("\"n\":").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok();
    let mut all: Vec<_> = hurt.map(|e| (numbers(e, "\"obj\":{\"o\":")[0].0, n(e).expect("an amount"))).collect();
    all.sort_unstable();
    all
}

/// Seat 0's 5/5 is blocked by all creatures of seat 1: those it manifested when `down`, and a face-up one when `up`.
/// Seat 0 is asked to divide the damage: the session, what was told, the ask and its line.
fn blocked(seed: u64, down: bool, up: usize) -> (Session<RealBook>, Told, Ask) {
    clash(seed, BIG, down, up, false)
}

/// [`blocked`] with the attacker `big`, which attacks a planeswalker of seat 1 when `walker`, else seat 1.
fn clash(seed: u64, big: u16, down: bool, up: usize, walker: bool) -> (Session<RealBook>, Told, Ask) {
    let mut decks = vec![vec![PLAIN; 40]; N];
    decks[0][2] = big;
    if walker {
        decks[1][6] = WALKER;
    }
    decks[1][2] = if down { DOWN } else { FREE };
    decks[1][3..3 + up].fill(FREE);
    let mut setup = setup_of(seed, decks.clone(), decks);
    setup.mask = seed * 7919 + 1;
    let (mut s, mut told) = (start(setup), Told::default());
    let late = |a: &Ask| a.turn > 4;
    for (kind, who, act) in [("declare_attackers", 0, "attack"), ("declare_blockers", 1, "block")] {
        let (seat, a) = play(&mut s, &mut told, |a| a.kind == kind && late(a));
        assert_eq!(seat, who, "seed {seed}");
        let seat_1 = (act == "attack" && !walker).then_some(1);
        let at = |o: &&wire::Opt| o.act == act && o.target_seat == seat_1;
        let ids: Vec<u32> = a.options.iter().filter(at).map(|o| o.id).collect();
        assert!(!ids.is_empty(), "seed {seed}: {act}");
        s.answer(seat, &Answer { tag: a.tag, ids }).unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    told = Told::default();
    let (seat, a) = play(&mut s, &mut told, |a| a.kind == "choose");
    assert_eq!(seat, 0, "seed {seed}");
    (s, told, a)
}

/// The number of the creature the ask `line` is about, how many come later, and how many were given an amount.
fn about(line: &str) -> (i64, i64, usize) {
    let later = line.split("\"later\":").nth(1).expect("later");
    let later = later.split(',').next().and_then(|n| n.parse().ok()).expect("a count");
    let given = line.split("\"given\":[").nth(1).and_then(|g| g.split(']').next()).expect("given");
    (numbers(line, "\"about\":{\"o\":")[0].0, later, given.matches("\"obj\":").count())
}

/// CR 510.1c, 708.5: who divides damage among creatures it does not know is asked in the order of their numbers, each
/// question says whom it is about, and that creature is dealt the amount. The engine's own record plays the same game.
#[test]
fn damage_goes_to_the_hidden_creature_the_question_is_about() {
    let mut turned = 0;
    for seed in 0..24 {
        for up in [0, 1] {
            let (mut s, mut told, mut a) = blocked(seed, true, up);
            let (mut want, mut left, mut met) = (Vec::new(), 5, Vec::new());
            for k in 0..=up {
                let line = told[0].last().expect("the ask").clone();
                let (who, later, given) = about(&line);
                assert_eq!((later, given), ((1 + up - k) as i64, k), "seed {seed}: {line}");
                assert_eq!(a.options.len() as i64, left + 1, "seed {seed}");
                met.push(who);
                let n = 1 + k as i64;
                want.push((who, n));
                left -= n;
                let before = s.answers().len();
                let refused = Answer { tag: a.tag, ids: vec![a.options[0].id + 77] };
                assert!(s.answer(0, &refused).is_err());
                let answer = Answer { tag: a.tag, ids: vec![a.options[n as usize].id] };
                s.answer(0, &answer).unwrap_or_else(|e| panic!("{}", e.reason()));
                assert!(s.answer(0, &answer).is_err(), "the tag is spent");
                if k < up {
                    // The engine hears nothing yet, nor does anybody else; the seat may ask for its question again.
                    assert_eq!(s.answers().len(), before);
                    assert!((1..N as u8).all(|q| s.take_out(q).is_empty()), "seed {seed}");
                    let again = s.resync(0);
                    assert_eq!(about(again.last().expect("the ask")).2, k + 1);
                    // The record has no part of a division: a game resumed now asks it from its start, and says so.
                    let line = s.export();
                    let resumed = Session::replay(book(), vec![String::new(); 14], &line);
                    let anew = resumed.unwrap_or_else(|e| panic!("{e}")).resync(0);
                    assert_eq!(about(anew.last().expect("the ask")), (met[0], 1 + up as i64, 0));
                    a = play(&mut s, &mut told, |a| a.kind == "choose").1;
                }
            }
            assert!(met.is_sorted(), "seed {seed}: {met:?}");
            told = Told::default();
            play(&mut s, &mut told, |a| a.turn > 5);
            let hurt = dealt_to(&told[0]);
            let last = hurt.iter().filter(|h| !met.contains(&h.0) && h.0 != numbers_of_big(&told[0]));
            want.extend(last.copied());
            want.sort_unstable();
            let taken: Vec<_> = hurt.iter().filter(|h| h.0 != numbers_of_big(&told[0])).copied().collect();
            assert_eq!(taken, want, "seed {seed}");
            assert_eq!(taken.iter().map(|h| h.1).sum::<i64>(), 5, "seed {seed}");
            // The owner is told the slots: does the first question name the higher one?
            let own = dealt_to(&told[1]);
            let first = own.iter().find(|h| h.1 == 1 && h.0 != numbers_of_big(&told[1]));
            turned += u32::from(first.map(|h| h.0) > own.iter().map(|h| h.0).filter(|&n| n != numbers_of_big(&told[1])).min());
            let same = Session::replay(book(), vec![String::new(); 14], &s.export()).expect("a replay");
            assert_eq!(same.chain(), s.chain(), "seed {seed}");
        }
    }
    println!("{turned} of 48");
    assert!((6..42).contains(&turned), "{turned} of 48 first questions are not about the lowest slot");
}

/// Seat 0's question as it is sent again to who joins anew: it, and its line.
fn asked(s: &mut Session<RealBook>) -> (Ask, String) {
    let line = s.resync(0).pop().expect("the ask");
    let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
    (wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}")), line)
}

/// Seat 0 gives `n` to whom it is asked about, one of `lo` to `hi`.
fn give(s: &mut Session<RealBook>, (lo, hi): (i64, i64), n: i64) {
    let a = asked(s).0;
    let ns: Vec<_> = a.options.iter().map(|o| o.n.expect("an amount")).collect();
    assert_eq!(ns, (lo..=hi).collect::<Vec<_>>());
    let ids = vec![a.options[(n - lo) as usize].id];
    s.answer(0, &Answer { tag: a.tag, ids }).unwrap_or_else(|e| panic!("{}", e.reason()));
}

/// Who has what so far, as the ask `line` lists it.
fn given(line: &str) -> Vec<(i64, i64)> {
    let list = line.split("\"given\":[").nth(1).and_then(|g| g.split(']').next()).expect("given");
    let n = |e: &str| numbers(e, "\"n\":").last().expect("an amount").0;
    list.split("{\"obj\":").skip(1).map(|e| (numbers(e, "{\"o\":")[0].0, n(e))).collect()
}

/// The combat damage told in `lines` to what `whom` says.
fn past(lines: &[String], whom: &str) -> i64 {
    let events = lines.iter().flat_map(|l| l.split("{\"k\":\"").skip(1));
    let hits = events.filter(|e| e.starts_with("damage\"") && e.contains(whom));
    hits.map(|e| numbers(e, "\"n\":").last().expect("an amount").0).sum()
}

/// CR 702.19b, 702.19c, 708.5: an attacker with trample is blocked by two creatures that who divides doesn't know. The
/// rest goes to the player, to the planeswalker it attacks, or, over the planeswalker, to both. The creatures are asked
/// about and listed in the order of their numbers, up to the question for the planeswalker.
#[test]
fn trample_past_two_hidden_blockers_goes_where_the_answers_say() {
    let walker = format!("\"card\":{WALKER},");
    let mut turned = 0;
    for seed in 0..24 {
        for (big, power, at_walker, first) in [
            (TRAMPLER, 5, false, 2),
            // Not lethal: the other takes all the rest, and nothing goes past.
            (TRAMPLER, 5, false, 1),
            (TRAMPLER, 5, true, 2),
            (OVER, 8, true, 2),
        ] {
            let what = format!("seed {seed}, {big} {first}");
            let (mut s, ..) = clash(seed, big, true, 0, at_walker);
            let line = asked(&mut s).1;
            assert_eq!((about(&line).1, about(&line).2), (1, 0), "{what}");
            let mut want = vec![(about(&line).0, first)];
            give(&mut s, (0, power), first);
            let (mut to_walker, mut to_seat) = (0, 0);
            if first == 2 {
                let line = asked(&mut s).1;
                assert_eq!((about(&line).1, given(&line)), (0, want.clone()), "{what}");
                assert!(about(&line).0 > want[0].0, "{what}");
                let n = if big == OVER { 3 } else { 2 };
                want.push((about(&line).0, n));
                give(&mut s, (2, power - 2), n);
                match (big, at_walker) {
                    (OVER, _) => {
                        // Three are left, and two are lethal for the planeswalker.
                        let line = asked(&mut s).1;
                        assert_eq!((about(&line).1, given(&line)), (0, want.clone()), "{what}");
                        assert!(line.contains(&format!("\"about\":{{\"o\":{},{walker}", about(&line).0)), "{line}");
                        give(&mut s, (2, 3), 2);
                        (to_walker, to_seat) = (2, 1);
                    }
                    (_, true) => to_walker = 1,
                    _ => to_seat = 1,
                }
            }
            let mut told = Told::default();
            play(&mut s, &mut told, |a| a.turn > 5);
            let big_is = numbers_of_big(&told[0]);
            let mut hurt = dealt_to(&told[0]);
            hurt.retain(|h| h.0 != big_is && Some(h.0) != numbers_with(&told[0], WALKER));
            if first == 1 {
                let other = hurt.iter().find(|h| h.0 != want[0].0).expect("the other");
                want.push((other.0, 4));
            }
            assert_eq!(hurt, want, "{what}");
            let of = |whom: &str| past(&told[0], &format!("\"with\":{{{whom}"));
            assert_eq!(of("\"seat\":1}"), to_seat, "{what}");
            let named = numbers_with(&told[0], WALKER).map_or(0, |n| of(&format!("\"o\":{n},")));
            assert_eq!(named, to_walker, "{what}");
            let own = dealt_to(&told[1]);
            let own_big = numbers_of_big(&told[1]);
            let mine: Vec<_> = own.iter().filter(|h| h.0 != own_big).map(|h| h.1).collect();
            turned += u32::from(first == 2 && big == OVER && mine.first() == Some(&3));
            let same = Session::replay(book(), vec![String::new(); 14], &s.export()).expect("a replay");
            assert_eq!(same.chain(), s.chain(), "{what}");
        }
    }
    println!("{turned} of 24 trample");
    assert!((2..23).contains(&turned), "{turned} of 24 first questions are not about the lowest slot");
}

/// In the middle of such a division who joins anew is sent the same question; a game resumed from its record, and one
/// that another player leaves, ask it from its start and say so. Every way it ends as it was answered.
#[test]
fn a_trample_division_broken_off_starts_anew_and_says_so() {
    let again = |s: &Session<RealBook>| {
        Session::replay(book(), vec![String::new(); 14], &s.export()).unwrap_or_else(|e| panic!("{e}"))
    };
    for seed in 0..6 {
        let (mut s, _, _) = clash(seed, OVER, true, 0, true);
        let start = about(&asked(&mut s).1);
        assert_eq!((start.1, start.2), (1, 0));
        give(&mut s, (0, 8), 2);
        let (a, line) = asked(&mut s);
        let (b, once_more) = asked(&mut s);
        assert_eq!((a.tag, given(&line)), (b.tag, vec![(start.0, 2)]), "seed {seed}");
        assert_eq!((about(&line), given(&line)), (about(&once_more), given(&once_more)));
        let mut resumed = again(&s);
        let mut left = again(&s);
        give(&mut left, (0, 8), 4);
        assert_eq!(about(&asked(&mut left).1).2, 1);
        left.concede(2).unwrap_or_else(|e| panic!("{}", e.reason()));
        for (name, g) in [("resumed", &mut resumed), ("left", &mut left)] {
            assert_eq!(about(&asked(g).1), start, "seed {seed}: {name}");
            give(g, (0, 8), 2);
        }
        for g in [&mut s, &mut resumed, &mut left] {
            give(g, (2, 6), 3);
            let line = asked(g).1;
            assert_eq!(given(&line).iter().map(|x| x.1).collect::<Vec<_>>(), [2, 3]);
            // The planeswalker's question is the engine's own: the record keeps what came before it.
            let after = given(&asked(&mut again(g)).1);
            assert_eq!(after, given(&line), "seed {seed}");
            give(g, (2, 3), 3);
        }
        assert_eq!(s.chain(), resumed.chain(), "seed {seed}");
    }
}

/// With every blocker known the engine's own questions are asked, each with its creature.
#[test]
fn damage_among_known_creatures_is_asked_for_in_the_order_of_the_blocks() {
    let (mut s, told, a) = blocked(1, false, 2);
    let (who, later, given) = about(told[0].last().expect("the ask"));
    assert_eq!((later, given), (2, 0));
    assert!(who < SLOTS);
    let before = s.answers().len();
    let ids = vec![a.options[1].id];
    s.answer(0, &Answer { tag: a.tag, ids }).unwrap_or_else(|e| panic!("{}", e.reason()));
    assert_eq!(s.answers().len(), before + 1);
}

/// `Setup::mask` keeps the numbers from who knows the seed: another gives other numbers, and a replay has them again.
#[test]
fn the_second_seed_changes_the_numbers_and_a_replay_keeps_them() {
    let of = |mask| {
        let mut setup = setup_of(7, vec![vec![PLAIN; 40]; N], vec![vec![PLAIN; 40]; N]);
        setup.decks[0][2] = DOWN;
        setup.deal.iter_mut().for_each(|d| d.libraries[0][2] = DOWN);
        setup.mask = mask;
        let (mut s, mut told) = (start(setup), Told::default());
        play(&mut s, &mut told, |a| a.turn > 1);
        let line = s.export();
        let names = vec![String::new(); 7];
        let mut again = Session::replay(book(), names, &line).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s.resync(2), again.resync(2), "mask {mask}");
        let down = numbers(&s.resync(2)[0], "\"o\":");
        down.into_iter().filter(|x| x.0 >= SLOTS).map(|x| x.0).collect::<Vec<_>>()
    };
    let (a, b) = (of(0), of(1 << 63 | 5));
    assert_eq!((a.len(), b.len()), (2, 2));
    assert_ne!(a, b);
}

/// What seat 0 is told of slot 11 of seat 1's hand: after it was shown, after it went to `to`, and after it was
/// turned face down there.
fn put_down(to: u8) -> [String; 3] {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut nums = Numbers::new(3, 0);
    let mut step = |g: &mut St, ev: Event| {
        let h = happen(g, &mut d, ev);
        follow(&mut nums, g, 0, &[h]).concat()
    };
    let hand = pack_dest(zone::hand(1), Pos::Bottom);
    for slot in [10, 11] {
        let made = Event::zone_move(0, slot, hand, Cause::Create);
        step(&mut g, made.with_b(7 | 1 << 24));
    }
    let at = |g: &St| g.obj(11).expect("live").to_u32();
    let shown = Event::new(K::Reveal, 0).with_a(at(&g)).with_b(15);
    let shown = step(&mut g, shown);
    let went = Event::zone_move(0, at(&g), pack_dest(to, Pos::Bottom), Cause::Effect);
    let went = step(&mut g, went);
    let down = Event::new(K::TurnFaceDown, 0).with_a(at(&g));
    [shown, went, step(&mut g, down)]
}

/// A permanent turned face down where everyone saw it is still that permanent (CR 708.2a): its number stays.
#[test]
fn a_permanent_turned_face_down_in_place_keeps_its_number() {
    let [_, went, down] = put_down(zone::battlefield(N));
    let (a, b) = (numbers(&went, "\"o\":"), numbers(&down, "\"o\":"));
    assert!(a[0].1 && !b[0].1, "seen, then hidden: {went} {down}");
    assert_eq!(a[0].0, b[0].0);
}

/// CR 400.2, 402.3: a card of seat 1's hand is shown to all, and hidden again or not. Seat 0 is told of each step, seat
/// 2 of all of them at the end. Until then seat 2's numbers stay; the reveal names the number the card had; and after
/// it neither finds that card nor those beside it by a number it was told before.
#[test]
fn a_hand_that_showed_a_card_is_numbered_anew_for_each_reader_as_it_is_told() {
    for hides in [false, true] {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut nums = Numbers::new(3, 0);
        let of = |n: &Numbers, who| [10, 11, 12].map(|slot| n.num(who, slot));
        let hand = pack_dest(zone::hand(1), Pos::Bottom);
        for slot in [10, 11, 12] {
            let made = Event::zone_move(0, slot, hand, Cause::Create);
            let h = happen(&mut g, &mut d, made.with_b(7 | 1 << 24));
            follow(&mut nums, &mut g, 0, &[h]);
            follow(&mut nums, &mut g, 2, &[h]);
        }
        let before = [of(&nums, 0), of(&nums, 2)];
        let at = g.obj(11).expect("live").to_u32();
        let mut rows = vec![Event::new(K::Reveal, 0).with_a(at).with_b(15)];
        if hides {
            rows.push(Event::new(K::Conceal, 0).with_a(at).with_b(13));
        }
        let mut late = Vec::new();
        let mut early = Vec::new();
        for ev in rows {
            let h = happen(&mut g, &mut d, ev);
            early.extend(follow(&mut nums, &mut g, 0, &[h]));
            late.push(h);
            assert_eq!(of(&nums, 2), before[1], "seat 2 is told nothing yet");
        }
        let late = follow(&mut nums, &mut g, 2, &late);
        for (k, (who, lines)) in [(0, early), (2, late)].into_iter().enumerate() {
            let named = numbers(&lines[0], "\"o\":");
            assert_eq!(named, [(i64::from(before[k][1]), true)], "the reveal: {lines:?}");
            let after = of(&nums, who);
            assert!(after.iter().all(|n| *n >= SLOTS as u16));
            for (i, n) in after.iter().enumerate() {
                // The one still shown is no secret and keeps its number.
                let same = !hides && i == 1;
                assert_eq!(before[k].contains(n), same, "card {i}: {before:?} {after:?}");
            }
            nums.catch_up(who, &mut g);
            assert_eq!(of(&nums, who), after, "nothing was told of the hand since");
        }
    }
}

/// CR 400.2, 401.2: of two equal cards of seat 1 one is seen, goes back to the hand or the library and is hidden there,
/// and one of the two is seen. A reader who may not know which one it is isn't told that by the number either; who knew
/// the card all the time is told the number it had.
#[test]
fn a_card_seen_again_is_not_told_from_its_equal() {
    let field = pack_dest(zone::battlefield(N), Pos::Bottom);
    for (back, hides) in [(zone::hand(1), 13), (zone::library(1), 15), (zone::hand(1), 0)] {
        for who in [0, 1, 2, PUBLIC] {
            for again in [10, 11] {
                let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let mut nums = Numbers::new(3, 0);
                let from = pack_dest(back, Pos::Bottom);
                let mut tell = |g: &mut St, ev: Event| {
                    let h = happen(g, &mut d, ev);
                    follow(&mut nums, g, who, &[h]).pop().unwrap_or_default()
                };
                for slot in [10, 11] {
                    let made = Event::zone_move(0, slot, from, Cause::Create);
                    tell(&mut g, made.with_b(7 | 1 << 24));
                }
                let at = |g: &St, slot| g.obj(slot).expect("live").to_u32();
                let mut go = |slot, to| {
                    let ev = Event::zone_move(0, at(&g, slot), to, Cause::Effect);
                    // A library's cards aren't named to every reader.
                    numbers(&tell(&mut g, ev), "\"obj\":{\"o\":").first().copied().unwrap_or((0, false))
                };
                let seen = go(10, field);
                go(10, from);
                if hides != 0 {
                    let hidden = Event::new(K::Conceal, 0).with_a(at(&g, 10)).with_b(hides);
                    tell(&mut g, hidden);
                }
                let ev = Event::zone_move(0, at(&g, again), field, Cause::Effect);
                let then = numbers(&tell(&mut g, ev), "\"obj\":{\"o\":")[0];
                assert!(seen.1 && then.1, "both are seen");
                let knew = hides == 0 || who == 1 && hides == 13;
                if knew {
                    assert_eq!(seen.0 == then.0, again == 10, "reader {who}, zone {back}, card {again}");
                } else {
                    assert!(then.0 >= SLOTS, "reader {who}, zone {back}, card {again}: slot {}", then.0);
                    assert_ne!(seen.0, then.0, "reader {who}, zone {back}, card {again}");
                }
            }
        }
    }
}

/// CR 111.1, 903.3: a commander keeps its slot as its number while it goes through public zones; hidden in the library,
/// it gets another when it is seen again, as any card. A token gets its slot, before and after that.
#[test]
fn a_token_and_a_commander_are_told_by_their_slot() {
    let [field, yard, library] = [zone::battlefield(N), zone::graveyard(1), zone::library(1)];
    let command = zone::command(N);
    for who in [0, 1, PUBLIC] {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut nums = Numbers::new(3, 0);
        let mut tell = |g: &mut St, nums: &mut Numbers, ev: Event| {
            let h = happen(g, &mut d, ev);
            follow(nums, g, who, &[h]);
        };
        let made = |slot, to| {
            let made = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create);
            made.with_b(7 | 1 << 24)
        };
        tell(&mut g, &mut nums, made(10, command));
        tell(&mut g, &mut nums, made(20, field));
        assert_eq!([nums.num(who, 10), nums.num(who, 20)], [10, 20], "reader {who}");
        for z in [field, yard, command, field, library, field, yard] {
            let hid = nums.num(who, 10) != 10;
            let at = g.obj(10).expect("live").to_u32();
            let to = pack_dest(z, Pos::Bottom);
            tell(&mut g, &mut nums, Event::zone_move(0, at, to, Cause::Effect));
            if z == library {
                let at = g.obj(10).expect("live").to_u32();
                tell(&mut g, &mut nums, Event::new(K::Conceal, 0).with_a(at).with_b(15));
            }
            assert_eq!(nums.num(who, 10) == 10, !hid && z != library, "reader {who}, zone {z}");
        }
        tell(&mut g, &mut nums, made(21, field));
        assert_eq!([nums.num(who, 20), nums.num(who, 21)], [20, 21], "reader {who}");
    }
}

/// CR 702.143a, 702.37c, 708.5: a card shown from a hand and hidden again, then exiled face down (as a foretold card
/// is) or cast face down, is named by another number there than the one it was shown with.
#[test]
fn a_shown_card_exiled_or_cast_face_down_has_another_number() {
    for place in [zone::exile(N), zone::stack(N)] {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut nums = Numbers::new(3, 0);
        let hand = pack_dest(zone::hand(1), Pos::Bottom);
        let made = Event::zone_move(0, 11, hand, Cause::Create).with_b(7 | 1 << 24);
        let h = happen(&mut g, &mut d, made);
        follow(&mut nums, &mut g, 0, &[h]);
        let had = nums.num(0, 11);
        let at = |g: &St| g.obj(11).expect("live").to_u32();
        let shown = Event::new(K::Reveal, 0).with_a(at(&g)).with_b(15);
        let shown = happen(&mut g, &mut d, shown);
        let hidden = Event::new(K::Conceal, 0).with_a(at(&g)).with_b(13);
        let hidden = happen(&mut g, &mut d, hidden);
        let went = Event::zone_move(0, at(&g), pack_dest(place, Pos::Bottom), Cause::Effect);
        let mut went = happen(&mut g, &mut d, went);
        let down = Event::new(K::TurnFaceDown, 0).with_a(at(&g));
        let down = happen(&mut g, &mut d, down);
        went.objs = down.objs;
        let lines = follow(&mut nums, &mut g, 0, &[shown, hidden, went, down]);
        assert_eq!(numbers(&lines[0], "\"o\":"), [(i64::from(had), true)], "{lines:?}");
        let now = nums.num(0, 11);
        assert_ne!(now, had, "zone {place}");
        for l in lines.iter().skip(2) {
            assert_eq!(numbers(l, "\"o\":"), [(i64::from(now), false)], "{lines:?}");
        }
    }
}

/// CR 708.5: a card shown from a hand and then put face down onto the battlefield, all told in one message, is named by
/// the number it had in the hand and then by another.
#[test]
fn one_message_does_not_name_a_shown_card_by_the_number_it_has_later() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut nums = Numbers::new(3, 0);
    let hand = pack_dest(zone::hand(1), Pos::Bottom);
    let made = Event::zone_move(0, 11, hand, Cause::Create).with_b(7 | 1 << 24);
    let h = happen(&mut g, &mut d, made);
    follow(&mut nums, &mut g, 0, &[h]);
    let had = nums.num(0, 11);
    let at = |g: &St| g.obj(11).expect("live").to_u32();
    let shown = Event::new(K::Reveal, 0).with_a(at(&g)).with_b(15);
    let shown = happen(&mut g, &mut d, shown);
    let hidden = Event::new(K::Conceal, 0).with_a(at(&g)).with_b(13);
    let hidden = happen(&mut g, &mut d, hidden);
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let went = Event::zone_move(0, at(&g), to, Cause::Effect);
    let mut went = happen(&mut g, &mut d, went);
    let down = Event::new(K::TurnFaceDown, 0).with_a(at(&g));
    let down = happen(&mut g, &mut d, down);
    // One batch: the card is never seen face up there (`Collect::folded`).
    went.objs = down.objs;
    let lines = follow(&mut nums, &mut g, 0, &[shown, hidden, went, down]);
    assert_eq!(numbers(&lines[0], "\"o\":"), [(i64::from(had), true)], "{lines:?}");
    let now = nums.num(0, 11);
    assert_ne!(now, had);
    for l in lines.iter().skip(2) {
        assert_eq!(numbers(l, "\"o\":"), [(i64::from(now), false)], "{lines:?}");
        assert!(!l.contains("\"was\""), "{lines:?}");
    }
}

/// CR 400.2: of two equal cards of seat 1, in slots 5 and 20, one was seen and hidden again. Now one of the two is on the
/// battlefield, seen, beside another card that was known all along and lies in slot 10. Whatever happens to both at once,
/// and the list of the view, names them in one order: by slot it would tell which of the two it is.
#[test]
fn the_place_beside_a_known_card_does_not_tell_which_of_two_equals_is_seen() {
    let field = pack_dest(zone::battlefield(N), Pos::Bottom);
    let hand = pack_dest(zone::hand(1), Pos::Bottom);
    for who in [0, PUBLIC] {
        for (beside, kinds) in [(zone::battlefield(N), [K::Tap, K::DeclareAttacker]), (zone::exile(N), [K::ZoneMove, K::Untap])] {
            for again in [5u16, 20] {
                let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let mut nums = Numbers::new(3, 0);
                let mut tell = |g: &mut St, evs: &[Event]| {
                    let rows: Vec<_> = evs.iter().map(|&e| happen(g, &mut d, e)).collect();
                    follow(&mut nums, g, who, &rows).concat()
                };
                let at = |g: &St, s: u16| g.obj(s).expect("live").to_u32();
                for (slot, card) in [(5, 7), (10, 6), (20, 7)] {
                    let made = Event::zone_move(0, slot, hand, Cause::Create);
                    tell(&mut g, &[made.with_b(card | 1 << 24)]);
                }
                let first = [(10, pack_dest(beside, Pos::Bottom)), (5, field), (5, hand)];
                for (slot, to) in first {
                    let went = Event::zone_move(0, at(&g, slot), to, Cause::Effect);
                    tell(&mut g, &[went]);
                }
                let hidden = Event::new(K::Conceal, 0).with_a(at(&g, 5)).with_b(13);
                tell(&mut g, &[hidden]);
                if beside == zone::battlefield(N) {
                    let went = Event::zone_move(0, at(&g, again), field, Cause::Effect);
                    tell(&mut g, &[went]);
                }
                let mut both = [10, again];
                both.sort_unstable();
                for (batch, kind) in (77..).zip(kinds) {
                    let evs = both.map(|s| {
                        let mut e = match kind {
                            K::ZoneMove => Event::zone_move(0, at(&g, s), field, Cause::Effect),
                            _ => Event::new(kind, 1).with_a(at(&g, s)),
                        };
                        e.batch = batch;
                        e
                    });
                    let told = numbers(&tell(&mut g, &evs), "\"obj\":{\"o\":");
                    let known: Vec<bool> = told.iter().map(|x| x.0 == 10).collect();
                    assert_eq!(known, [true, false], "reader {who}, {kind:?}, card {again}: {told:?}");
                    assert!(told.iter().all(|x| x.1), "all are seen: {told:?}");
                }
                let mut o = Out::default();
                let mut defs = Defs::default();
                write_view(&mut o, &mut For { g: &mut g, seat: who, defs: &mut defs, nums: &nums });
                let view = o.finish();
                let list = view.split("\"z\":\"battlefield\"").nth(1).expect("the battlefield");
                let list = numbers(list.split("\"z\":").next().unwrap_or_default(), "{\"o\":");
                assert!(list.len() == 2 && list[1].0 >= SLOTS, "reader {who}: {list:?}");
                assert_eq!(list[0].0, 10, "reader {who}, card {again}");
            }
        }
    }
}

/// CR 401.4: two known creatures of seat 1 go on top of its library at one time, in either order. The messages of the
/// moves are the same whichever is on top, for every seat and the spectator: seat 1 knows the order by its own answers.
#[test]
fn no_move_tells_the_order_of_cards_put_into_a_library() {
    let field = pack_dest(zone::battlefield(N), Pos::Bottom);
    let top = pack_dest(zone::library(1), Pos::Top);
    let told = |who: u8, order: [u16; 2]| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut nums = Numbers::new(3, 0);
        let mut tell = |g: &mut St, evs: &[Event]| {
            let rows: Vec<_> = evs.iter().map(|&e| happen(g, &mut d, e)).collect();
            follow(&mut nums, g, who, &rows).concat()
        };
        for (slot, card) in [(5, 7), (10, 6)] {
            let made = Event::zone_move(0, slot, field, Cause::Create);
            tell(&mut g, &[made.with_b(card | 1 << 24)]);
        }
        let evs = order.map(|s| {
            let at = g.obj(s).expect("live").to_u32();
            Event::zone_move(77, at, top, Cause::Destroy)
        });
        tell(&mut g, &evs)
    };
    for who in [0, 1, 2, 3, PUBLIC] {
        let (one, two) = (told(who, [5, 10]), told(who, [10, 5]));
        assert!(!one.is_empty());
        assert_eq!(one, two, "reader {who}");
    }
}

/// CR 400.2, 406.3, 701.24a (#7947): of two equal cards of seat 0 itself, in slots 5 and 20, one was on the
/// battlefield and shuffled into seat 0's library while the other lay in the library. When seat 0 gets back one of the
/// two beside a card of slot 10 that it knew all along, batched events and zone lists name them in number order so the
/// place does not tell whether it is slot 5 or slot 20.
#[test]
fn the_place_of_an_own_card_does_not_tell_which_of_two_equals_was_drawn() {
    let field = pack_dest(zone::battlefield(N), Pos::Bottom);
    let hand = pack_dest(zone::hand(0), Pos::Bottom);
    let lib = pack_dest(zone::library(0), Pos::Bottom);
    for (beside, dest, kinds, zone_key) in [
        (zone::battlefield(N), field, [K::Tap, K::DeclareAttacker], "\"z\":\"battlefield\""),
        (zone::exile(N), field, [K::ZoneMove, K::Untap], "\"z\":\"battlefield\""),
        (zone::exile(N), hand, [K::ZoneMove, K::ZoneMove], "\"z\":\"hand\""),
    ] {
        for again in [5u16, 20] {
            let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
            let mut nums = Numbers::new(3, 0);
            let mut tell = |g: &mut St, evs: &[Event]| {
                let rows: Vec<_> = evs.iter().map(|&e| happen(g, &mut d, e)).collect();
                follow(&mut nums, g, 0, &rows).concat()
            };
            let at = |g: &St, s: u16| g.obj(s).expect("live").to_u32();
            for (slot, card, to) in [(5, 7, hand), (10, 6, hand), (20, 7, lib)] {
                let made = Event::zone_move(0, slot, to, Cause::Create);
                tell(&mut g, &[made.with_b(card)]);
            }
            for (slot, to) in [(10, pack_dest(beside, Pos::Bottom)), (5, field), (5, lib)] {
                let went = Event::zone_move(0, at(&g, slot), to, Cause::Effect);
                tell(&mut g, &[went]);
            }
            if beside == zone::battlefield(N) {
                let went = Event::zone_move(0, at(&g, again), field, Cause::Effect);
                tell(&mut g, &[went]);
            }
            let mut both = [10, again];
            both.sort_unstable();
            let ev_count = if dest == hand { 1 } else { kinds.len() };
            for (batch, &kind) in (77..).zip(&kinds[..ev_count]) {
                let evs = both.map(|s| {
                    let mut e = match kind {
                        K::ZoneMove => Event::zone_move(0, at(&g, s), dest, Cause::Effect),
                        K::DeclareAttacker => Event::new(kind, 0).with_a(at(&g, s)).with_b(1),
                        _ => Event::new(kind, 0).with_a(at(&g, s)),
                    };
                    e.batch = batch;
                    e
                });
                let told = numbers(&tell(&mut g, &evs), "\"obj\":{\"o\":");
                let known: Vec<bool> = told.iter().map(|x| x.0 == 10).collect();
                assert_eq!(known, [true, false], "{kind:?}, card {again}: {told:?}");
                assert!(told.iter().all(|x| x.1), "seat 0 sees both: {told:?}");
            }
            let mut o = Out::default();
            let mut defs = Defs::default();
            write_view(&mut o, &mut For { g: &mut g, seat: 0, defs: &mut defs, nums: &nums });
            let view = o.finish();
            let list = view.split(zone_key).nth(1).expect("the zone");
            let list = numbers(list.split("\"z\":").next().unwrap_or_default(), "{\"o\":");
            assert!(list.len() == 2 && list[1].0 >= SLOTS, "{zone_key}, card {again}: {list:?}");
            assert_eq!(list[0].0, 10, "{zone_key}, card {again}: {list:?}");
        }
    }
    // Multiple drawn own cards (slots 5 and 20) alongside a known card (slot 10): sorted strictly by drawn number.
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut nums = Numbers::new(3, 0);
    let mut tell = |g: &mut St, evs: &[Event]| {
        let rows: Vec<_> = evs.iter().map(|&e| happen(g, &mut d, e)).collect();
        follow(&mut nums, g, 0, &rows).concat()
    };
    let at = |g: &St, s: u16| g.obj(s).expect("live").to_u32();
    for (slot, card, to) in [(5, 7, hand), (10, 6, hand), (20, 7, lib)] {
        let made = Event::zone_move(0, slot, to, Cause::Create);
        tell(&mut g, &[made.with_b(card)]);
    }
    for (slot, to) in [(10, pack_dest(zone::exile(N), Pos::Bottom)), (5, field), (5, lib)] {
        let went = Event::zone_move(0, at(&g, slot), to, Cause::Effect);
        tell(&mut g, &[went]);
    }
    let evs = [5u16, 10, 20].map(|s| {
        let mut e = Event::zone_move(0, at(&g, s), field, Cause::Effect);
        e.batch = 99;
        e
    });
    let told: Vec<i64> = numbers(&tell(&mut g, &evs), "\"obj\":{\"o\":").into_iter().map(|x| x.0).collect();
    assert_eq!(told.len(), 3, "three moved: {told:?}");
    assert_eq!(told[0], 10, "known slot 10 first: {told:?}");
    assert!(told[1] >= SLOTS && told[2] >= SLOTS && told.is_sorted(), "sorted by number: {told:?}");
    let mut o = Out::default();
    let mut defs = Defs::default();
    write_view(&mut o, &mut For { g: &mut g, seat: 0, defs: &mut defs, nums: &nums });
    let view = o.finish();
    let list = view.split("\"z\":\"battlefield\"").nth(1).expect("battlefield");
    let list: Vec<i64> = numbers(list.split("\"z\":").next().unwrap_or_default(), "{\"o\":")
        .into_iter()
        .map(|x| x.0)
        .collect();
    assert_eq!(list, told, "view list matches number order: {list:?}");
}

/// Plays seat 0 through casting `FREE` (slot 1) and `tuck_card` (`TUCK` draws slot 1 < 5; `TUCK_BOT` draws slot 9 > 5),
/// leaving `OTHER` (slot 5, known all along) and the drawn `FREE` (slot 1 or slot 9, drawn number) in seat 0's hand.
fn own_drawn_setup(tuck_card: u16) -> Setup {
    let mut decks = vec![vec![PLAIN; 12]; N];
    // Opening 7 + turn-1 draw = slots 0..8; library holds slots 8 and 9 (both `FREE`), so exiling top (slot 8) face
    // down and shuffling slot 1 into the library leaves {slot 1, slot 9}.
    decks[0] = vec![tuck_card, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    setup_of(7, decks.clone(), decks)
}

/// Runs `s` until seat 0 has cast `FREE` and `tuck_card` (targeting `FREE`) and holds priority again in Main 1 with
/// both `OTHER` and the newly drawn `FREE` castable; returns that ask and the true engine slot of the drawn `FREE`.
fn reach_after_tuck(s: &mut Session<RealBook>, tuck_card: u16) -> (Ask, u16) {
    let mut cast_free = false;
    let mut cast_tuck = false;
    for _ in 0..200 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let (seat, a) = ask.expect("a decision");
        let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
        if seat == 0 && cast_free && cast_tuck && a.kind == "priority" && a.stack == 0 {
            let free_slot = s
                .posed()
                .expect("posed")
                .codes
                .iter()
                .filter_map(|&c| match gx_core::legal::operand::decode(c) {
                    gx_core::legal::operand::Action::Cast { slot, .. } if matches!(slot, 1 | 9) => Some(slot),
                    _ => None,
                })
                .next()
                .expect("drawn FREE cast option");
            return (a, free_slot);
        }
        let pick = if seat == 0 && !cast_free && cast_of(FREE).is_some() {
            cast_free = true;
            cast_of(FREE)
        } else if seat == 0 && cast_free && !cast_tuck && cast_of(tuck_card).is_some() {
            cast_tuck = true;
            cast_of(tuck_card)
        } else {
            ["keep", "choose", "done", "pass"]
                .iter()
                .find_map(|w| a.options.iter().find(|o| o.act == *w))
                .or(a.options.first())
        };
        let ids = vec![pick.expect("option").id];
        s.answer(seat, &Answer { tag: a.tag, ids })
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    panic!("never reached priority after TUCK");
}

/// CR 400.2, 406.3, 701.24a (#7947): after seat 0 exiles the top of its library face down, shuffles slot 1 (`FREE`)
/// into the library alongside slot 9 (`FREE`), and draws one of the two, the wire casts list `OTHER` (known slot 5)
/// before `FREE` (drawn number) whether slot 1 or slot 9 was drawn, and a native `fixed` bot gets the same option
/// order and makes the same choice as the wire `fixed` bot.
#[test]
fn own_drawn_card_options_do_not_tell_its_slot_and_match_native_bots() {
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let mut s = start(own_drawn_setup(tuck_card));
        let (a, free_slot) = reach_after_tuck(&mut s, tuck_card);
        assert_eq!(free_slot, want_slot, "tuck {tuck_card}: expected slot {want_slot}");
        let casts: Vec<i64> = a
            .options
            .iter()
            .filter(|o| o.act == "cast")
            .map(|o| o.card.expect("known card in hand"))
            .collect();
        assert_eq!(
            casts,
            vec![i64::from(OTHER), i64::from(FREE)],
            "drawn slot {free_slot}: OTHER (slot 5) must precede drawn FREE"
        );

        // Parity between wire `fixed` and native `native-fixed` for BOTH low (slot 1 < 5) and high (slot 9 > 5) drawn
        // own cards: both pass Main 1 into Main 2 where `fixed` casts the first listed cast (`OTHER`, not slot 1 `FREE`).
        let mut wire_s = start(own_drawn_setup(tuck_card));
        reach_after_tuck(&mut wire_s, tuck_card);
        let mut nat_s = start(own_drawn_setup(tuck_card));
        reach_after_tuck(&mut nat_s, tuck_card);
        nat_s.mute(0);
        nat_s.take_out(0);

        let mut wire_bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
        let mut nat_bots: [_; N] = core::array::from_fn(|i| {
            let mut b = registry::baseline("fixed").expect("fixed");
            gx_policy::Policy::reset(&mut b, 7, i as u8);
            b
        });
        let mut wire_first_cast = None;
        let mut nat_first_cast = None;
        for _ in 0..40 {
            let Some(p) = wire_s.posed() else { break };
            let seat = p.decision.answerer;
            let line = wire_s.resync(seat).pop().expect("decision");
            let ask = wire::read_ask(&wire::read(&line).expect("json")).expect("ask");
            let wa = wire_bots[usize::from(seat)].choose(&ask);
            if wire_first_cast.is_none() && seat == 0 {
                let chosen = ask.options.iter().find(|o| o.id == wa.ids[0]);
                if chosen.is_some_and(|o| o.act == "cast") {
                    wire_first_cast = chosen.and_then(|o| o.card);
                }
            }
            wire_s.answer(seat, &wa).unwrap_or_else(|e| panic!("wire: {}", e.reason()));

            let na = nat_s
                .native_choose(seat, &mut nat_bots[usize::from(seat)])
                .expect("native");
            if nat_first_cast.is_none() && seat == 0
                && let gx_core::legal::operand::Action::Cast { slot, .. } =
                    gx_core::legal::operand::decode(na.ids[0])
            {
                nat_first_cast = Some(if slot == 5 { i64::from(OTHER) } else { i64::from(FREE) });
            }
            nat_s
                .answer_codes(seat, &na)
                .unwrap_or_else(|e| panic!("native: {}", e.reason()));
            if wire_first_cast.is_some() && nat_first_cast.is_some() {
                break;
            }
        }
        assert_eq!(wire_first_cast, Some(i64::from(OTHER)), "slot {want_slot}: wire fixed casts OTHER first");
        assert_eq!(nat_first_cast, Some(i64::from(OTHER)), "slot {want_slot}: native fixed casts OTHER first");
        assert_eq!(wire_s.chain(), nat_s.chain(), "slot {want_slot}: wire and native fixed play the same game");
        assert_eq!(wire_s.answers(), nat_s.answers(), "slot {want_slot}: wire and native fixed record the same answers");
    }
}

/// CR 400.2, 406.3, 510.1c, 701.24a (#7947): seat 0's own drawn-number card (`FREE`, slot 1 or slot 9) and known card
/// (`OTHER`, slot 5) are stolen by seat 1 and block seat 0's 5/5. Seat 0 is always asked about `OTHER` (slot 5) before
/// the drawn `FREE`, so the division order does not reveal which slot was drawn.
#[test]
fn combat_damage_division_does_not_tell_an_own_drawn_card_slot() {
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck_card, FREE, HASTY, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
        decks[1][2] = STEAL;
        let setup = setup_of(7, decks.clone(), decks);
        let mut s = start(setup);
        let (first_a, free_slot) = reach_after_tuck(&mut s, tuck_card);
        assert_eq!(free_slot, want_slot, "tuck {tuck_card}: expected slot {want_slot}");
        let mut told = Told::default();
        let mut pending = Some((0u8, first_a));
        // Seat 0 casts OTHER and drawn FREE on turn 1, holds HASTY until turn 5 (after seat 1 casts STEAL on turn 2).
        let mut checked = false;
        for _ in 0..300 {
            let mut ask = pending.take();
            for seat in 0..N as u8 {
                for line in s.take_out(seat) {
                    let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                    if wire::kind(&v) == "decision" {
                        ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                    }
                    told[usize::from(seat)].push(line);
                }
            }
            let (seat, a) = ask.expect("a decision");
            if seat == 0 && a.kind == "choose" && a.turn == 5 {
                let line = told[0].last().expect("ask");
                let (first_o, later, given_n) = about(line);
                assert_eq!((later, given_n), (1, 0), "slot {free_slot}: {line}");
                assert_eq!(first_o, 5, "slot {free_slot}: OTHER (5) must be asked first: {line}");
                assert!(
                    line.contains("\"blk\":[5,"),
                    "slot {free_slot}: blocker list must put OTHER (5) before drawn FREE: {line}"
                );
                checked = true;
                break;
            }
            let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
            let ids = if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                let id = a.options.iter().find(|o| o.act == "attack" && o.target_seat == Some(1)).expect("attack").id;
                vec![id]
            } else if seat == 1 && a.kind == "declare_blockers" && a.turn == 5 {
                let blks: Vec<u32> = a.options.iter().filter(|o| o.act == "block").map(|o| o.id).collect();
                assert_eq!(blks.len(), 2, "slot {free_slot}: two stolen blockers");
                blks
            } else {
                let pick = if seat == 0 && a.turn == 1 {
                    cast_of(OTHER).or_else(|| cast_of(FREE))
                } else if seat == 1 && a.turn == 2 {
                    cast_of(STEAL)
                } else if seat == 0 && a.turn == 5 {
                    cast_of(HASTY)
                } else {
                    None
                }
                .or_else(|| ["done", "pass"].iter().find_map(|w| a.options.iter().find(|o| o.act == *w)))
                .or(a.options.first());
                vec![pick.expect("option").id]
            };
            s.answer(seat, &Answer { tag: a.tag, ids })
                .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
        }
        assert!(checked, "slot {want_slot}: reached combat damage division");
    }
}

/// Drives `own_drawn_setup(tuck_card)` until seat 0 has cast `OTHER` (slot 5) and drawn `FREE` (slot 1 or slot 9)
/// on turn 1 and reaches its turn-5 `DeclareAttackers` decision with both creatures ready to attack.
fn reach_own_attackers(tuck_card: u16, want_slot: u16) -> (Session<RealBook>, Ask) {
    let mut s = start(own_drawn_setup(tuck_card));
    let (first_a, free_slot) = reach_after_tuck(&mut s, tuck_card);
    assert_eq!(free_slot, want_slot, "tuck {tuck_card}: expected slot {want_slot}");
    let mut pending = Some((0u8, first_a));
    for _ in 0..300 {
        let mut ask = pending.take();
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let (seat, a) = ask.expect("a decision");
        if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
            return (s, a);
        }
        let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
        let pick = if seat == 0 && a.turn == 1 {
            cast_of(OTHER).or_else(|| cast_of(FREE))
        } else {
            None
        }
        .or_else(|| ["done", "pass"].iter().find_map(|w| a.options.iter().find(|o| o.act == *w)))
        .or(a.options.first());
        s.answer(seat, &Answer { tag: a.tag, ids: vec![pick.expect("opt").id] })
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    panic!("slot {want_slot}: never reached turn-5 declare_attackers");
}

/// CR 508.1a (#7947): with own known `OTHER` (slot 5) and own drawn-number `FREE` (slot 1 or slot 9), both wire
/// `fixed` and native `fixed` declare TWO attackers in both cases (no lower-slot attacker is lost behind `gx-core`'s
/// attack cursor), produce the same event chain and answers, and still send a drawn wire number for `FREE`.
#[test]
fn own_drawn_card_attack_declaration_keeps_both_attackers_and_matches_wire_and_native() {
    use gx_core::legal::operand::{Action, decode};
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let (mut ws, first_ask) = reach_own_attackers(tuck_card, want_slot);
        let free_id = first_ask
            .options
            .iter()
            .find(|o| o.act == "attack" && o.card == Some(i64::from(FREE)))
            .expect("FREE attack option")
            .id;
        assert!(
            ((free_id >> 12) & 0xfff) >= SLOTS as u32,
            "slot {want_slot}: FREE wire option id still carries drawn number, not slot"
        );
        let mut wbot = Policy::fixed();
        let mut cur = Some(first_ask);
        let mut wire_attacks = 0usize;
        for _ in 0..8 {
            let Some(p) = ws.posed() else { break };
            if p.decision.answerer != 0 || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers {
                break;
            }
            let a = cur.take().unwrap_or_else(|| {
                let line = ws.resync(0).pop().expect("decision");
                wire::read_ask(&wire::read(&line).expect("json")).expect("ask")
            });
            let ans = wbot.choose(&a);
            if a.options.iter().any(|o| o.id == ans.ids[0] && o.act == "attack") {
                wire_attacks += 1;
            }
            ws.answer(0, &ans).unwrap_or_else(|e| panic!("wire: {}", e.reason()));
        }

        let (mut ns, _) = reach_own_attackers(tuck_card, want_slot);
        let mut nbot = registry::baseline("fixed").expect("fixed");
        gx_policy::Policy::reset(&mut nbot, 7, 0);
        let mut nat_attacks = 0usize;
        for _ in 0..8 {
            let Some(p) = ns.posed() else { break };
            if p.decision.answerer != 0 || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers {
                break;
            }
            let ans = ns.native_choose(0, &mut nbot).expect("native");
            if matches!(decode(ans.ids[0]), Action::Attack { .. }) {
                nat_attacks += 1;
            }
            ns.answer_codes(0, &ans).unwrap_or_else(|e| panic!("native: {}", e.reason()));
        }
        assert_eq!(wire_attacks, 2, "slot {want_slot}: wire fixed must attack with both creatures");
        assert_eq!(nat_attacks, 2, "slot {want_slot}: native fixed must attack with both creatures");
        assert_eq!(ws.chain(), ns.chain(), "slot {want_slot}: wire and native chains match");
        assert_eq!(ws.answers(), ns.answers(), "slot {want_slot}: wire and native answers match");
    }
}

/// CR 508.1a (#7947): muted and unmuted native seats (`fixed`, `random`, `heuristic`, `hbot`) play identical games
/// across both slot 1 and slot 9 own-drawn setups, with unique option ids on every decision.
#[test]
fn own_drawn_card_muted_and_open_native_bots_play_the_same_game() {
    for name in ["fixed", "random", "heuristic", "hbot"] {
        for tuck_card in [TUCK, TUCK_BOT] {
            let run = |mute: bool| {
                let mut s = start(own_drawn_setup(tuck_card));
                reach_after_tuck(&mut s, tuck_card);
                if mute {
                    for q in 0..N as u8 {
                        s.mute(q);
                        s.take_out(q);
                    }
                }
                let mut bots: [_; N] = core::array::from_fn(|i| {
                    let mut b = registry::baseline(name).expect("registered");
                    gx_policy::Policy::reset(&mut b, 7, i as u8);
                    b
                });
                let mut n = 0usize;
                for _ in 0..600 {
                    let Some(p) = s.posed() else { break };
                    let seat = p.decision.answerer;
                    if !mute {
                        let line = s.resync(seat).pop().expect("decision");
                        let ask = wire::read_ask(&wire::read(&line).expect("json")).expect("ask");
                        let mut ids: Vec<u32> = ask.options.iter().map(|o| o.id).collect();
                        let k = ids.len();
                        ids.sort_unstable();
                        ids.dedup();
                        assert_eq!(k, ids.len(), "{name} {tuck_card}: one id per option");
                    }
                    let a = s.native_choose(seat, &mut bots[usize::from(seat)]).expect("native");
                    s.answer_codes(seat, &a).unwrap_or_else(|e| panic!("{}", e.reason()));
                    n += 1;
                }
                (s.chain(), n)
            };
            assert_eq!(run(true), run(false), "{name} {tuck_card}: muted vs open");
        }
    }
}

/// CR 508.1a (#7947): saving and resuming (both `export`/`Session::replay` and `FileSink`/`record::resume`) in the
/// middle of a buffered attack declaration with an own drawn-number attacker restarts that declaration from its
/// start (like `session::divide`), and once both attackers are declared, live, export-replayed, and record-resumed
/// sessions match on chain hash and recorded entries for both slot 1 and slot 9.
#[test]
fn save_and_resume_in_the_middle_of_an_attack_declaration() {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(std::path::PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("gx-hn-atk-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let (mut s, first_ask) = reach_own_attackers(tuck_card, want_slot);
        let names = s.card_names().to_vec();
        let pins = Pins::current(&names);
        let first_id = first_ask.options.iter().find(|o| o.act == "attack").expect("first").id;
        s.answer(0, &Answer { tag: first_ask.tag, ids: vec![first_id] })
            .unwrap_or_else(|e| panic!("first attack: {}", e.reason()));
        let mid_line = s.export();
        let mut from_export =
            Session::replay(book(), names.clone(), &mid_line).unwrap_or_else(|e| panic!("{e}"));
        let game_id = format!("hn-atk-{want_slot}");
        let hdr = Header {
            game: game_id.clone(),
            pins: pins.clone(),
            seats: vec!["human".into(); N],
            setup: s.setup().clone(),
            source: None,
        };
        let mut file_s = start(s.setup().clone());
        let sink = FileSink::create(&dir, &hdr, false).unwrap_or_else(|e| panic!("{e}"));
        file_s.set_sink(Box::new(sink));
        for entry in s.entries() {
            let record::Entry::Answer(id) = entry else { panic!("unexpected leave") };
            let p = file_s.posed().expect("posed");
            let (tag, seat) = (file_s.tag().unwrap_or(0), p.decision.answerer);
            file_s
                .answer_codes(seat, &Answer { tag, ids: vec![id] })
                .unwrap_or_else(|e| panic!("{}", e.reason()));
        }
        let rec_path = record::path(&dir, &game_id);
        let (_, mut resumed) =
            record::resume(book(), names, &pins, &rec_path, false).unwrap_or_else(|e| panic!("{e}"));
        for (label, r) in [("export", &mut from_export), ("record", &mut resumed)] {
            assert_eq!((r.chain(), r.entries()), (s.chain(), s.entries()), "slot {want_slot} {label}");
            let ask1 = wire::read_ask(&wire::read(&r.resync(0).pop().expect("ask")).expect("json")).expect("ask");
            assert_eq!(ask1.options.iter().filter(|o| o.act == "attack").count(), 6, "slot {want_slot} {label}: declaration restarts from start");
            let id1 = ask1.options.iter().find(|o| o.act == "attack").expect("first").id;
            r.answer(0, &Answer { tag: ask1.tag, ids: vec![id1] })
                .unwrap_or_else(|e| panic!("first attack: {}", e.reason()));
            let ask2 = wire::read_ask(&wire::read(&r.resync(0).pop().expect("ask")).expect("json")).expect("ask");
            assert_eq!(ask2.options.iter().filter(|o| o.act == "attack").count(), 3, "slot {want_slot} {label}: second attacker open");
            let id2 = ask2.options.iter().find(|o| o.act == "attack").expect("second").id;
            r.answer(0, &Answer { tag: ask2.tag, ids: vec![id2] })
                .unwrap_or_else(|e| panic!("second attack: {}", e.reason()));
        }
        let ask_s = wire::read_ask(&wire::read(&s.resync(0).pop().expect("ask")).expect("json")).expect("ask");
        assert_eq!(ask_s.options.iter().filter(|o| o.act == "attack").count(), 3, "slot {want_slot} live: second attacker open");
        let second_id = ask_s.options.iter().find(|o| o.act == "attack").expect("second").id;
        s.answer(0, &Answer { tag: ask_s.tag, ids: vec![second_id] })
            .unwrap_or_else(|e| panic!("live second attack: {}", e.reason()));
        assert_eq!(from_export.chain(), s.chain(), "slot {want_slot}: export resume matches live");
        assert_eq!(resumed.chain(), s.chain(), "slot {want_slot}: record resume matches live");
        assert_eq!(resumed.entries(), s.entries(), "slot {want_slot}: record entries match live");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// CR 509.1a (#7947): `DeclareBlockers` has no slot cursor in `gx-core`, so sorting own drawn-number `FREE` (slot 1
/// or slot 9) after known `OTHER` (slot 5) keeps both blockers available when declared one at a time on both wire and
/// native seats.
#[test]
fn own_drawn_card_block_declaration_has_no_cursor_and_keeps_both_blockers() {
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let mut setup = own_drawn_setup(tuck_card);
        setup.decks[1][2] = HASTY;
        setup.deal.iter_mut().for_each(|d| d.libraries[1][2] = HASTY);
        let mut s = start(setup);
        let (first_a, free_slot) = reach_after_tuck(&mut s, tuck_card);
        assert_eq!(free_slot, want_slot);
        let mut pending = Some((0u8, first_a));
        let mut blocked = 0usize;
        for _ in 0..300 {
            let mut ask = pending.take();
            for seat in 0..N as u8 {
                for line in s.take_out(seat) {
                    let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                    if wire::kind(&v) == "decision" {
                        ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                    }
                }
            }
            let (seat, a) = ask.expect("a decision");
            if seat == 0 && a.kind == "declare_blockers" && a.turn == 2 {
                let blks: Vec<_> = a.options.iter().filter(|o| o.act == "block").collect();
                if blocked == 0 {
                    assert_eq!(blks.len(), 2, "slot {want_slot}: two blockers offered");
                    assert_eq!(blks[0].card, Some(i64::from(OTHER)), "slot {want_slot}: OTHER (slot 5) precedes drawn FREE");
                    assert_eq!(blks[1].card, Some(i64::from(FREE)), "slot {want_slot}: drawn FREE is second");
                    s.answer(0, &Answer { tag: a.tag, ids: vec![blks[0].id] }).unwrap_or_else(|e| panic!("{}", e.reason()));
                    blocked = 1;
                    continue;
                }
                assert_eq!(blks.len(), 1, "slot {want_slot}: drawn FREE still offered after higher-slot OTHER");
                assert_eq!(blks[0].card, Some(i64::from(FREE)), "slot {want_slot}: remaining blocker is FREE");
                s.answer(0, &Answer { tag: a.tag, ids: vec![blks[0].id] }).unwrap_or_else(|e| panic!("{}", e.reason()));
                blocked = 2;
                break;
            }
            let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
            let pick = if seat == 0 && a.turn == 1 {
                cast_of(OTHER).or_else(|| cast_of(FREE))
            } else if seat == 1 && a.turn == 2 {
                cast_of(HASTY).or_else(|| a.options.iter().find(|o| o.act == "attack" && o.target_seat == Some(0)))
            } else {
                None
            }
            .or_else(|| ["done", "pass"].iter().find_map(|w| a.options.iter().find(|o| o.act == *w)))
            .or(a.options.first());
            s.answer(seat, &Answer { tag: a.tag, ids: vec![pick.expect("opt").id] })
                .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
        }
        assert_eq!(blocked, 2, "slot {want_slot}: both blockers declared one at a time");
    }
}

/// CR 508.1a, 400.2, 406.3 (#7947): when seat 1 steals seat 0's drawn-number `FREE` (slot 1 or slot 9) alongside
/// seat 1's own known `OTHER` (higher slot), every visible attacker keeps engine slot order so wire `fixed` and all
/// four native bots (`fixed`, `first`, `heuristic`, `hbot`) declare TWO attackers (one at a time) for both slots,
/// wire and native `fixed` agree on chain and answers, `FREE` keeps its drawn wire number, and both-at-once answers
/// succeed in either order.
#[test]
fn stolen_drawn_creature_attack_wire_and_native_agree() {
    use gx_core::control::DecisionKind;
    use gx_core::legal::operand::{Action, decode};
    for (tuck_card, want_slot) in [(TUCK, 1u16), (TUCK_BOT, 9u16)] {
        let make = || {
            let mut setup = own_drawn_setup(tuck_card);
            (setup.decks[1][2], setup.decks[1][3]) = (STEAL, OTHER);
            setup
                .deal
                .iter_mut()
                .for_each(|d| (d.libraries[1][2], d.libraries[1][3]) = (STEAL, OTHER));
            let mut s = start(setup);
            let (first_a, free_slot) = reach_after_tuck(&mut s, tuck_card);
            assert_eq!(free_slot, want_slot);
            let mut pending = Some((0u8, first_a));
            for _ in 0..300 {
                let mut ask = pending.take();
                for seat in 0..N as u8 {
                    for line in s.take_out(seat) {
                        let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                        if wire::kind(&v) == "decision" {
                            ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                        }
                    }
                }
                let (seat, a) = ask.expect("a decision");
                if seat == 1 && a.kind == "declare_attackers" && a.turn == 6 {
                    return (s, a);
                }
                let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
                let pick = if seat == 0 && a.turn == 1 {
                    cast_of(FREE)
                } else if seat == 1 && a.turn == 2 {
                    cast_of(OTHER).or_else(|| cast_of(STEAL))
                } else {
                    None
                }
                .or_else(|| ["done", "pass"].iter().find_map(|w| a.options.iter().find(|o| o.act == *w)))
                .or(a.options.first());
                s.answer(seat, &Answer { tag: a.tag, ids: vec![pick.expect("opt").id] })
                    .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
            }
            panic!("slot {want_slot}: never reached seat 1 declare_attackers");
        };
        let (mut ws, first_ask) = make();
        let free_id = first_ask
            .options
            .iter()
            .find(|o| o.act == "attack" && o.card == Some(i64::from(FREE)))
            .expect("FREE attack option")
            .id;
        assert!(
            ((free_id >> 12) & 0xfff) >= SLOTS as u32,
            "slot {want_slot}: stolen FREE wire option id still carries drawn number"
        );
        let mut wbot = Policy::fixed();
        let mut cur = Some(first_ask);
        let mut wire_attacks = 0usize;
        while ws
            .posed()
            .is_some_and(|p| p.decision.kind == DecisionKind::DeclareAttackers && p.decision.answerer == 1)
        {
            let a = cur.take().unwrap_or_else(|| {
                let line = ws.resync(1).pop().expect("decision");
                wire::read_ask(&wire::read(&line).expect("json")).expect("ask")
            });
            let ans = wbot.choose(&a);
            wire_attacks += usize::from(a.options.iter().any(|o| o.id == ans.ids[0] && o.act == "attack"));
            ws.answer(1, &ans).unwrap_or_else(|e| panic!("wire: {}", e.reason()));
        }
        assert_eq!(wire_attacks, 2, "slot {want_slot}: wire fixed must attack with 2 creatures");

        for name in ["fixed", "first", "heuristic", "hbot"] {
            let (mut ns, _) = make();
            let mut nbot = registry::baseline(name).expect("baseline");
            gx_policy::Policy::reset(&mut nbot, 7, 1);
            let mut nat_attacks = 0usize;
            while ns
                .posed()
                .is_some_and(|p| p.decision.kind == DecisionKind::DeclareAttackers && p.decision.answerer == 1)
            {
                let ans = ns.native_choose(1, &mut nbot).expect("native");
                nat_attacks += usize::from(matches!(decode(ans.ids[0]), Action::Attack { .. }));
                ns.answer_codes(1, &ans).unwrap_or_else(|e| panic!("{name}: {}", e.reason()));
            }
            assert_eq!(nat_attacks, 2, "slot {want_slot}: native {name} must attack with 2 creatures");
            if name == "fixed" {
                assert_eq!(ws.chain(), ns.chain(), "slot {want_slot}: wire and native fixed chains agree");
                assert_eq!(ws.answers(), ns.answers(), "slot {want_slot}: wire and native fixed answers agree");
            }
        }
        for rev in [false, true] {
            let (mut bs, a) = make();
            let mut ids: Vec<u32> = [FREE, OTHER]
                .into_iter()
                .map(|c| {
                    a.options
                        .iter()
                        .find(|o| o.act == "attack" && o.card == Some(i64::from(c)))
                        .expect("attack")
                        .id
                })
                .collect();
            if rev {
                ids.reverse();
            }
            bs.answer(1, &Answer { tag: a.tag, ids })
                .unwrap_or_else(|e| panic!("slot {want_slot} rev {rev}: {}", e.reason()));
        }
    }
}

/// CR 400.2, 406.3, 603.3b (#7947): simultaneous `trigger_order` options and their `n` row indices are ordered by
/// source told number when any pending source has a drawn number (on wire and for native bots alike), so slot 1 and
/// slot 9 send identical `trigger_order` decisions; both single answers and 3-trigger `answer_chain` permutations
/// place triggers on the stack in the requested order.
#[test]
fn trigger_order_does_not_tell_an_own_drawn_card_slot() {
    let reach = |tuck_card: u16, extra: Option<u16>| {
        let mut decks = vec![vec![PLAIN; 12]; N];
        let slot6 = extra.unwrap_or(PLAIN);
        decks[0] = vec![tuck_card, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, slot6, PLAIN, TRIG_A, TRIG_A];
        let mut s = start(setup_of(7, decks.clone(), decks));
        let mut cast_first = false;
        let mut cast_tuck = false;
        let mut cast_rest = 0usize;
        let want_rest = if extra.is_some() { 3 } else { 2 };
        for _ in 0..300 {
            let mut ask = None;
            for seat in 0..N as u8 {
                for line in s.take_out(seat) {
                    let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                    if wire::kind(&v) == "decision" {
                        ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}")), line));
                    }
                }
            }
            let (seat, a, line) = ask.expect("a decision");
            if seat == 0 && a.kind == "trigger_order" {
                return (s, a, line);
            }
            let cast_of = |c: u16| a.options.iter().find(|o| o.act == "cast" && o.card == Some(i64::from(c)));
            let pick = if seat == 0 && a.turn == 1 && a.kind == "priority" && a.stack == 0 {
                if !cast_first && cast_of(TRIG_A).is_some() {
                    cast_first = true;
                    cast_of(TRIG_A)
                } else if cast_first && !cast_tuck && cast_of(tuck_card).is_some() {
                    cast_tuck = true;
                    cast_of(tuck_card)
                } else if cast_tuck && cast_rest < want_rest {
                    let c = [TRIG_B, TRIG_A, TRIG_C][cast_rest];
                    let found = cast_of(c);
                    if found.is_some() {
                        cast_rest += 1;
                    }
                    found
                } else {
                    None
                }
            } else {
                None
            }
            .or_else(|| ["keep", "choose", "done", "pass"].iter().find_map(|w| a.options.iter().find(|o| o.act == *w)))
            .or(a.options.first());
            s.answer(seat, &Answer { tag: a.tag, ids: vec![pick.expect("opt").id] })
                .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
        }
        panic!("tuck {tuck_card}: never reached trigger_order");
    };

    // 2 triggers (`TRIG_B` known slot 5, drawn `TRIG_A` slot 1 vs slot 9): identical wire lines & wire/native parity.
    let mut lines_2 = Vec::new();
    for tuck_card in [TUCK, TUCK_BOT] {
        let (mut ws, a, line) = reach(tuck_card, None);
        let cards: Vec<Option<i64>> = a.options.iter().map(|o| o.card).collect();
        let ns: Vec<Option<i64>> = a.options.iter().map(|o| o.n).collect();
        assert_eq!(cards, vec![Some(i64::from(TRIG_B)), Some(i64::from(TRIG_A))], "tuck {tuck_card}");
        assert_eq!(ns, vec![Some(0), Some(1)], "tuck {tuck_card}: told rows are 0, 1");
        lines_2.push(as_met(&[line])[0].replace("\"card\":17", "\"card\":13"));
        let wans = Policy::fixed().choose(&a);
        ws.answer(0, &wans).unwrap_or_else(|e| panic!("wire: {}", e.reason()));
        for name in ["fixed", "first", "heuristic", "hbot"] {
            let (mut ns, _, _) = reach(tuck_card, None);
            let mut nbot = registry::baseline(name).expect("baseline");
            gx_policy::Policy::reset(&mut nbot, 7, 0);
            let nans = ns.native_choose(0, &mut nbot).expect("native");
            ns.answer_codes(0, &nans).unwrap_or_else(|e| panic!("{name}: {}", e.reason()));
            assert_eq!(ws.chain(), ns.chain(), "tuck {tuck_card} {name}: chain matches wire");
            assert_eq!(ws.answers(), ns.answers(), "tuck {tuck_card} {name}: answers match wire");
        }
        // Picking option 1 (drawn `TRIG_A`) puts `TRIG_A` on the stack below `TRIG_B`.
        let (mut s2, a2, _) = reach(tuck_card, None);
        s2.answer(0, &Answer { tag: a2.tag, ids: vec![a2.options[1].id] })
            .unwrap_or_else(|e| panic!("pick second: {}", e.reason()));
        let view = s2.resync(0)[0].clone();
        let stack = view.split("\"z\":\"stack\"").nth(1).expect("stack");
        let stack = stack.split("\"z\":").next().unwrap_or(stack);
        let srcs: Vec<i64> = numbers(stack, "\"src\":").into_iter().map(|x| x.0).collect();
        assert_eq!(srcs.len(), 2, "tuck {tuck_card}: two triggers on stack: {stack}");
        // Stack is top-first: `TRIG_B` (5) on top, drawn `TRIG_A` (>= SLOTS) underneath.
        assert_eq!(srcs[0], 5, "tuck {tuck_card}: TRIG_B on top: {srcs:?}");
        assert!(srcs[1] >= SLOTS, "tuck {tuck_card}: drawn TRIG_A below: {srcs:?}");
    }
    assert_eq!(lines_2[0], lines_2[1], "slot 1 and slot 9 send identical trigger_order lines");

    // 3 triggers (`TRIG_B` slot 5, `TRIG_C` slot 6, drawn `TRIG_A` slot 1 or 9): `answer_chain` permutations apply
    // in the exact requested order (first chosen at bottom of stack, last chosen on top).
    for tuck_card in [TUCK, TUCK_BOT] {
        for perm in [[0usize, 1, 2], [1, 2, 0], [2, 0, 1]] {
            let (mut s, a, _) = reach(tuck_card, Some(TRIG_C));
            let cards: Vec<Option<i64>> = a.options.iter().map(|o| o.card).collect();
            assert_eq!(
                cards,
                vec![Some(i64::from(TRIG_B)), Some(i64::from(TRIG_C)), Some(i64::from(TRIG_A))],
                "tuck {tuck_card}: 3 triggers in source-number order"
            );
            let groups: Vec<Vec<u32>> = perm.iter().map(|&i| vec![a.options[i].id]).collect();
            s.answer_chain(0, a.tag, &groups)
                .unwrap_or_else(|e| panic!("tuck {tuck_card} perm {perm:?}: {}", e.reason()));
            let view = s.resync(0)[0].clone();
            let stack = view.split("\"z\":\"stack\"").nth(1).expect("stack");
            let stack = stack.split("\"z\":").next().unwrap_or(stack);
            let srcs: Vec<i64> = numbers(stack, "\"src\":").into_iter().map(|x| x.0).collect();
            assert_eq!(srcs.len(), 3, "tuck {tuck_card} perm {perm:?}: 3 triggers on stack");
            let want_top_first: Vec<usize> = perm.into_iter().rev().collect();
            let got: Vec<usize> = srcs
                .iter()
                .map(|&n| match n {
                    5 => 0,
                    6 => 1,
                    n if n >= SLOTS => 2,
                    other => panic!("unexpected src {other}"),
                })
                .collect();
            assert_eq!(got, want_top_first, "tuck {tuck_card} perm {perm:?}: stack order {srcs:?}");
        }
    }
}

/// An offered trigger-order option as told to the seat: `(card, n, id)`.
type ToldOrderOpt = (Option<i64>, Option<i64>, u32);

/// Plays on, answering with `pick` (else keep, choose, done or pass), until seat 0 is asked for the order of its
/// triggers; the options as it is told them: card, `n` and id.
fn asked_for_the_order(
    s: &mut Session<RealBook>,
    mut pick: impl FnMut(u8, &Ask) -> Option<u32>,
) -> (Ask, Vec<ToldOrderOpt>) {
    for _ in 0..600 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let (seat, a) = ask.expect("a decision");
        if seat == 0 && a.kind == "trigger_order" {
            let told = a.options.iter().map(|o| (o.card, o.n, o.id)).collect();
            return (a, told);
        }
        let plain = |w: &str| a.options.iter().find(|o| o.act == w).map(|o| o.id);
        let id = pick(seat, &a)
            .or_else(|| ["keep", "choose", "done", "pass"].into_iter().find_map(plain))
            .unwrap_or_else(|| a.options[0].id);
        s.answer(seat, &Answer { tag: a.tag, ids: vec![id] })
            .unwrap_or_else(|e| panic!("seat {seat}: {}", e.reason()));
    }
    panic!("never asked for the order of triggers");
}

/// The id by which `a` offers to cast `card`, with the stack empty.
fn casts(a: &Ask, card: u16) -> Option<u32> {
    let of = |o: &&wire::Opt| o.act == "cast" && o.card == Some(i64::from(card));
    (a.kind == "priority" && a.stack == 0)
        .then(|| a.options.iter().find(of))
        .flatten()
        .map(|o| o.id)
}

/// CR 400.2, 406.3, 603.3b (#7947): the rows of `trigger_order` are places among those that wait, so the question after
/// the drawn card's trigger was placed is the same whichever of the two equal cards it was.
#[test]
fn the_next_question_for_the_order_of_triggers_does_not_tell_the_slot() {
    let next = |tuck: u16| {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN];
        decks[0].extend([TRIG_A; 8]);
        let mut s = start(setup_of(7, decks.clone(), decks));
        let mut script = [TRIG_A, tuck, TRIG_B, TRIG_C, TRIG_A].into_iter().peekable();
        let (a, first) = asked_for_the_order(&mut s, |seat, a| {
            let of = script.peek().copied().filter(|_| seat == 0 && a.turn == 1);
            let id = casts(a, of?)?;
            script.next();
            Some(id)
        });
        let drawn = first.iter().find(|o| o.0 == Some(i64::from(TRIG_A)));
        let ids = vec![drawn.expect("the drawn card's trigger").2];
        s.answer(0, &Answer { tag: a.tag, ids }).unwrap_or_else(|e| panic!("{}", e.reason()));
        (first, asked_for_the_order(&mut s, |_, _| None).1)
    };
    let (one, two) = (next(TUCK), next(TUCK_BOT));
    assert_eq!((one.0.len(), one.1.len()), (3, 2));
    assert_eq!(one, two);
}

/// The same beside a card of its own that another player controls: the triggers of the others are not counted.
#[test]
fn a_stolen_card_does_not_tell_its_slot_by_the_rows_of_its_owners_triggers() {
    let told = |tuck: u16| {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN];
        decks[0].extend([TRIG_A; 8]);
        decks[1][2] = STEAL;
        let mut s = start(setup_of(7, decks.clone(), decks));
        let mut script = [(0, 1, TRIG_A), (0, 1, tuck), (0, 1, TRIG_A), (1, 2, STEAL), (0, 5, TRIG_B), (0, 5, TRIG_C)]
            .into_iter()
            .peekable();
        asked_for_the_order(&mut s, |seat, a| {
            let (who, turn, card) = *script.peek()?;
            let id = casts(a, card).filter(|_| (seat, a.turn) == (who, turn))?;
            script.next();
            Some(id)
        })
        .1
    };
    let (one, two) = (told(TUCK), told(TUCK_BOT));
    assert_eq!(one.len(), 2, "{one:?}");
    assert_eq!(one, two);
}

/// CR 401.4, 701.24a, 608.2d: a public pick is told to every seat and to who watches; of a draw that orders hidden
/// cards none of them is told the value, as none may know the order.
#[test]
fn a_public_pick_is_told_to_all_and_an_ordering_draw_to_none() {
    let mut g = Box::new(St::EMPTY);
    for (purpose, told) in [(Purpose::Pick, true), (Purpose::Order, false)] {
        let ev = Event::chance(0, purpose, 3, 2, SourceFlag::Tape);
        let h = Happened {
            ev,
            objs: [None, None],
            left: 0,
        };
        for who in (0..N as u8).chain([PUBLIC]) {
            let (mut defs, nums, mut o) = (Defs::default(), Numbers::new(3, 0), Out::new());
            let mut f = For {
                g: &mut g,
                seat: who,
                defs: &mut defs,
                nums: &nums,
            };
            assert!(write_event(&mut o, &mut f, &h));
            let line = o.finish();
            assert!(line.contains("\"bound\":3"), "{line}");
            assert_eq!(line.contains("\"value\":2"), told, "{purpose:?} to {who}: {line}");
        }
    }
}
