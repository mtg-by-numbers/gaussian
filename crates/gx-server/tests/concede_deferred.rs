//! A concession while another seat's cast is open (CR 104.3a, 601.2,
//! 800.4a; #433): the session accepts it and holds it, the cast goes on,
//! and the seat leaves at the first settled answer after which no other
//! seat's cast or activation is open. The recorded leave names the answer
//! index it took effect at, so the record replays to the same event hash.
//! Four seats play invented cards; no card data is read.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::record::Entry;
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

/// Card ids: 1 a land (`{T}`: add one), 2 an instant for `{1}` that deals 1
/// damage to any target.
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

/// The decision now posed, as its seat reads it.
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

/// Answers the posed decision with the first option of `want` (in that
/// order of preference), else the first listed.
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

/// Plays lands and passes until a seat's priority lists the bolt; casts it
/// and returns at its target choice (the seat, the session).
fn to_target(seed: u64) -> (u8, Session<RealBook>) {
    let mut s =
        Session::new(book(), vec![String::new(); 2], setup(seed)).unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..2000 {
        let a = ask(&mut s);
        if a.kind == "priority" && a.options.iter().any(|o| o.act == "cast") {
            answer(&mut s, &["cast"]);
            let t = ask(&mut s);
            assert_eq!((t.kind.as_str(), t.seat), ("choose", a.seat));
            return (a.seat, s);
        }
        answer(&mut s, &["play_land", "keep", "pass", "done"]);
    }
    panic!("no cast");
}

/// The caster answers its cast's decisions (a target, mana, done) until a
/// priority decision is posed: the cast committed.
fn finish_cast(s: &mut Session<RealBook>, caster: u8) {
    for _ in 0..16 {
        let a = ask(s);
        if a.kind == "priority" {
            return;
        }
        assert_eq!(a.seat, caster, "the cast's decisions are the caster's");
        answer(s, &["choose", "mana", "done"]);
    }
    panic!("the cast did not commit");
}

fn leaves(s: &Session<RealBook>) -> Vec<(usize, u8)> {
    s.entries()
        .iter()
        .enumerate()
        .filter_map(|(k, e)| match e {
            Entry::Leave(seat) => Some((k, *seat)),
            Entry::Answer(_) => None,
        })
        .collect()
}

/// CR 104.3a, 601.2, 800.4a (#433): a seat concedes at another seat's
/// target choice: accepted, nothing changes until the cast commits, then
/// the seat leaves; the one recorded leave sits after the committing
/// answer, and a replay of the record ends with the same event hash.
#[test]
fn a_concession_during_another_seats_cast_waits_and_then_lands() {
    let (caster, mut s) = to_target(3);
    let gone = (caster + 2) % 4;
    let before = ask(&mut s);
    let chain = s.chain();
    s.concede(gone)
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    assert_eq!(
        ask(&mut s).tag,
        before.tag,
        "the posed decision is unchanged"
    );
    assert_eq!(s.chain(), chain, "nothing is written");
    assert!(leaves(&s).is_empty(), "nothing is recorded yet");
    s.concede(gone)
        .expect("a pending seat conceding again is a no-op");
    finish_cast(&mut s, caster);
    let rows = leaves(&s);
    assert_eq!(rows.len(), 1, "one leave: {rows:?}");
    assert_eq!(rows[0].1, gone);
    assert_eq!(
        rows[0].0,
        s.entries().len() - 1,
        "after the committing answer"
    );
    assert!(matches!(s.concede(gone), Err(Refusal::Left { .. })), "gone");
    let next = ask(&mut s);
    assert_eq!(next.kind, "priority");
    assert_ne!(next.seat, gone);
    let again = Session::replay(book(), vec![String::new(); 2], &s.export())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.chain(), s.chain(), "the record replays");
}

/// CR 104.3a (#433): two seats concede during one cast; both leave, in
/// seat order, once it commits.
#[test]
fn two_concessions_during_one_cast_leave_in_seat_order() {
    let (caster, mut s) = to_target(5);
    let (a, b) = ((caster + 3) % 4, (caster + 1) % 4);
    s.concede(a).unwrap_or_else(|e| panic!("{}", e.reason()));
    s.concede(b).unwrap_or_else(|e| panic!("{}", e.reason()));
    assert!(leaves(&s).is_empty());
    finish_cast(&mut s, caster);
    let seats: Vec<u8> = leaves(&s).iter().map(|&(_, seat)| seat).collect();
    assert_eq!(seats, [a.min(b), a.max(b)], "seat order");
}

/// CR 104.3a (#433, #1635): a seat concedes during another seat's cast
/// (pending), then the caster itself concedes. Its rollback closes the
/// mark, so the pending seat's concession takes effect at once: both
/// leave, the pending one after the caster, and the record replays.
#[test]
fn a_leavers_rollback_flushes_the_other_pending_concessions() {
    let (caster, mut s) = to_target(3);
    let pending = (caster + 2) % 4;
    s.concede(pending)
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    assert!(leaves(&s).is_empty(), "nothing is recorded yet");
    s.concede(caster)
        .unwrap_or_else(|e| panic!("refused: {}", e.reason()));
    let seats: Vec<u8> = leaves(&s).iter().map(|&(_, seat)| seat).collect();
    assert_eq!(seats, [caster, pending], "the pending leave follows");
    assert!(
        matches!(s.concede(pending), Err(Refusal::Left { .. })),
        "the pending seat is out of the live mask"
    );
    let again = Session::replay(book(), vec![String::new(); 2], &s.export())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.chain(), s.chain(), "the record replays");
}
