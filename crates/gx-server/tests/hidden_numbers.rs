// card-data: none (every card is invented in the IR)
//! No line names an object its reader does not know by anything that tells which card it is (CR 400.2, 402.3,
//! 406.3, 708.5): not the slot, which a card keeps for the whole game, nor the order of several. What was sent
//! answers, and a game played again gives the same numbers. Every card is invented in the IR; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{
    Body, ChooseCards, Destination, Effect, KeywordAct, ManifestKind, Players, Target, TargetKind,
};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::players::{ForEach, Seats};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::deal::Deal;
use gx_server::json::Out;
use gx_server::record::Happened;
use gx_server::session::{Answer, Dv, N, Session, Setup, St};
use gx_server::view::{Defs, For, Numbers, PUBLIC, write_event};
use gx_server::wire::{self, Ask};
use gx_state::event::{Event, EventKind as K, emit};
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
    let open = vec![Effect::Reveal(hand(PlayerRef::You)), under];
    let plain = |n| card(CardType::Creature, n, vec![], vec![]);
    RealBook::of(&[
        &plain(9),
        &plain(10),
        &plain(11),
        &card(CardType::Sorcery, 0, vec![down], vec![]),
        &card(CardType::Sorcery, 0, vec![shot], vec![target]),
        &card(CardType::Sorcery, 0, open, vec![]),
        &plain(0),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// A game in which seat 0 manifests `ONE` and `TWO` (`turned`: `TWO` and `ONE`), which have the same slots in both,
/// and seat 1 destroys one of them. Watched by the public spectator.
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
