//! `Session::flush_deferred` with a pending seat that answers the posed
//! decision while another seat's cast is open (CR 104.3a, 800.4a; #1636).
//! Four seats play invented cards; no card data is read.

use super::{Answer, N, Session, Setup};
use crate::record::{self, Entry};
use crate::wire::{self, Ask};
use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{
    Body, Chooser, Effect, Mana, Players, Recipient, Target, TargetChooser, TargetKind,
};
use gx_front::ir::filter::{CardType, Filter};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add one), 2 an instant for `{1}` that deals 1
/// damage to any target, which `chooser` chooses (the caster by default).
fn book(chooser: Option<TargetChooser>) -> RealBook {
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
    let bolt = invented(
        "invented-bolt",
        Card {
            types: vec![CardType::Instant],
            cost: Some(ManaCost {
                generic: 1,
                ..ManaCost::default()
            }),
            abilities: vec![Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Any,
                    filter: Filter::Any,
                    players: Players::All,
                }],
                effects: vec![Effect::Damage {
                    to: Recipient::Target(0),
                    amount: Num::Fixed(1),
                }],
                chooser,
                ..Default::default()
            })],
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bolt]).unwrap_or_else(|e| panic!("{e}"))
}

fn setup(seed: u64) -> Setup {
    Setup {
        decks: vec![(0..40u16).map(|i| 1 + i % 2).collect(); N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    }
}

fn ask(s: &mut Session<RealBook>) -> Ask {
    let seat = s.posed().map(|p| p.decision.answerer).expect("a decision");
    let line = s
        .resync(seat)
        .into_iter()
        .find(|l| l.contains(r#""t":"decision""#))
        .expect("the decision line");
    wire::read_ask(&wire::read(&line).unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("{e}"))
}

fn answer(s: &mut Session<RealBook>, want: &[&str]) -> Ask {
    let a = ask(s);
    let id = want
        .iter()
        .find_map(|w| a.options.iter().find(|o| o.act == *w))
        .or(a.options.first())
        .map_or(0, |o| o.id);
    s.answer(
        a.seat,
        &Answer {
            tag: a.tag,
            ids: vec![id],
        },
    )
    .unwrap_or_else(|e| panic!("seat {} refused: {}", a.seat, e.reason()));
    a
}

/// Plays to a seat's target choice for the bolt (its cast open); `None` if
/// that seat is seat 0 (no lower seat can then be a bystander).
fn to_target(seed: u64, chooser: Option<TargetChooser>) -> Option<(u8, Session<RealBook>)> {
    let mut s = Session::new(book(chooser), vec![String::new(); 2], setup(seed))
        .unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..2000 {
        let a = ask(&mut s);
        if a.kind == "priority" && a.options.iter().any(|o| o.act == "cast") {
            if a.seat == 0 {
                return None;
            }
            answer(&mut s, &["cast"]);
            return Some((a.seat, s));
        }
        answer(&mut s, &["play_land", "keep", "pass", "done"]);
    }
    None
}

/// CR 104.3a, 800.4a (#1636): seat `b` and the caster `c` (`b < c`) have
/// both conceded, and the posed decision is the caster's, so the pair is not
/// blocked as a mask while `b` alone is (the caster's cast is open). `b` is
/// not departed first and its concession is not dropped: the caster leaves,
/// its rollback closes the cast, then `b` leaves.
#[test]
fn a_pending_seat_below_the_answerer_is_not_dropped() {
    let (c, mut s) = (1..64)
        .find_map(|n| to_target(n, None))
        .expect("a seed whose caster is not seat 0");
    let b = 0u8;
    s.deferred = (1 << b) | (1 << c);
    let mut rows = Vec::new();
    s.flush_deferred(&mut rows)
        .unwrap_or_else(|e| panic!("{}", e.reason()));
    let seats: Vec<u8> = s
        .entries()
        .iter()
        .filter_map(|e| match e {
            Entry::Leave(seat) => Some(*seat),
            Entry::Answer(_) => None,
        })
        .collect();
    assert_eq!(seats, [c, b], "the caster leaves first, then seat {b}");
    assert_eq!(s.deferred, 0, "nothing stays pending");
    let _ = N;
}

/// CR 800.4g, 104.3a, 734.1 (#7870): an opponent chooses the bolt's target. The one named leaves, the caster names
/// another, who chooses; then the caster leaves at the payment, and the cast goes back. Both stay gone, each leave is
/// recorded once, and the record replays to the same hash and the same store, byte for byte.
#[test]
fn a_cast_that_goes_back_after_its_chooser_left_replays_to_the_same_store() {
    let chooser = Some(TargetChooser {
        who: Chooser::AnOpponent,
        places: 1,
    });
    let (seed, (c, mut s)) = (1..64)
        .find_map(|n| Some((n, to_target(n, chooser)?)))
        .expect("a seed whose caster is not seat 0");
    assert_eq!(answer(&mut s, &[]).seat, c, "the caster names an opponent");
    let gone = ask(&mut s).seat;
    assert_ne!(gone, c);
    s.concede(gone).unwrap_or_else(|e| panic!("{}", e.reason()));
    assert_eq!(answer(&mut s, &[]).seat, c, "the caster names another");
    let next = answer(&mut s, &[]).seat;
    assert!(next != c && next != gone, "seat {next} chooses");
    assert_eq!(ask(&mut s).seat, c, "the caster pays");
    s.concede(c).unwrap_or_else(|e| panic!("{}", e.reason()));
    for _ in 0..60 {
        let seat = ask(&mut s).seat;
        assert!(seat != gone && seat != c, "seat {seat} left and is asked");
        answer(&mut s, &["play_land", "pass", "done"]);
    }
    let entries = s.entries();
    let leaves = entries.iter().filter(|e| matches!(e, Entry::Leave(_)));
    assert_eq!(leaves.count(), 2);
    let names = vec![String::new(); 2];
    let again = record::replay(book(chooser), names, setup(seed), &entries, |_, _| Ok(()))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.log.hash, s.log.hash);
    assert!(*again.g == *s.g, "the stores differ");
}
