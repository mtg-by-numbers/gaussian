//! Fixed deal with a concession at the start choice (CR 103.1, 103.3, 701.24a,
//! 800.4a; issue #729): each live seat receives its own stored permutation, a
//! later mulligan shuffle draws from the deal's seed instead of a stored
//! permutation, and a length mismatch returns `ChanceError::BadResult` rather
//! than silently shuffling randomly.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_server::deal::{Deal, Dealt};
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::wire::{self, Ask, Value};
use gx_state::rng::{ChanceError, ChanceSource};

const DECK_LEN: usize = 40;

fn book_and_names() -> (RealBook, Vec<String>) {
    let cards: Vec<Lowered> = (0..DECK_LEN)
        .map(|i| Lowered {
            oracle_id: format!("stub-deal-{i:02}"),
            name: String::new(),
            kinds: Default::default(),
            card: Card {
                types: vec![CardType::Creature],
                cost: Some(ManaCost {
                    generic: 1,
                    ..ManaCost::default()
                }),
                pt: Some((1, 1)),
                ..Card::default()
            },
            ..Default::default()
        })
        .collect();
    let refs: Vec<&Lowered> = cards.iter().collect();
    let book = RealBook::of(&refs).unwrap_or_else(|e| panic!("{e}"));
    let names = (0..DECK_LEN).map(|i| format!("Stub {i:02}")).collect();
    (book, names)
}

fn decks_and_deal(toss: u8) -> (Vec<Vec<u16>>, Deal) {
    let base: Vec<u16> = (1..=DECK_LEN as u16).collect();
    let decks = vec![base.clone(); N];
    let mut lib0 = base.clone();
    lib0.reverse();
    let mut lib1 = base.clone();
    lib1.rotate_left(7);
    let mut lib2 = base.clone();
    lib2.rotate_left(17);
    let mut lib3 = base;
    lib3.rotate_left(29);
    let deal = Deal {
        seed: 77,
        toss,
        libraries: vec![lib0, lib1, lib2, lib3],
    };
    (decks, deal)
}

fn new_session(toss: u8) -> (Session<RealBook>, Deal) {
    let (book, names) = book_and_names();
    let (decks, deal) = decks_and_deal(toss);
    let setup = Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 40,
        format: 0,
        seed: 1,
        mask: 0,
        autopay: false,
        start_choice: true,
        deal: Some(deal.clone()),
    };
    let s = Session::new(book, names, setup).unwrap_or_else(|e| panic!("{e}"));
    (s, deal)
}

fn ask_of(s: &mut Session<RealBook>) -> Ask {
    let seat = s.posed().map(|p| p.decision.answerer).expect("a decision");
    let line = s
        .resync(seat)
        .into_iter()
        .find(|l| l.contains(r#""t":"decision""#))
        .expect("the decision line");
    wire::read_ask(&wire::read(&line).unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("{e}"))
}

fn hand_of(s: &mut Session<RealBook>, seat: u8) -> Vec<u16> {
    let line = s
        .resync(seat)
        .into_iter()
        .find(|l| l.contains(r#""t":"view""#))
        .expect("a view");
    let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
    let hand = v
        .get("view")
        .and_then(|x| x.get("zones"))
        .and_then(Value::arr)
        .and_then(|z| {
            z.iter()
                .find(|z| z.get("z").and_then(Value::str) == Some("hand"))
        })
        .and_then(|z| z.get("objs"))
        .and_then(Value::arr)
        .unwrap_or_default();
    hand.iter()
        .map(|o| wire::int(o, "card").unwrap_or(0) as u16)
        .collect()
}

/// Completes the start choice (if still posed) by picking the first listed
/// seat, then keeps every mulligan until the first non-mulligan decision.
fn finish_opening(s: &mut Session<RealBook>) {
    for _ in 0..32 {
        let a = ask_of(s);
        if a.kind == "choose" {
            let pick = a.options[0].id;
            s.answer(
                a.seat,
                &Answer {
                    tag: a.tag,
                    ids: vec![pick],
                },
            )
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        } else if a.kind == "mulligan" {
            let keep = a.options.iter().find(|o| o.act == "keep").expect("keep").id;
            s.answer(
                a.seat,
                &Answer {
                    tag: a.tag,
                    ids: vec![keep],
                },
            )
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        } else {
            return;
        }
    }
    panic!("opening did not finish");
}

#[test]
fn a_concession_at_the_start_choice_leaves_each_live_seat_its_dealt_library() {
    let (mut s, deal) = new_session(0);
    assert_eq!(ask_of(&mut s).kind, "choose");
    s.concede(1).unwrap_or_else(|e| panic!("{}", e.reason()));
    finish_opening(&mut s);

    assert!(hand_of(&mut s, 1).is_empty(), "conceded seat has no hand");
    for seat in [0u8, 2, 3] {
        let mut got = hand_of(&mut s, seat);
        let mut want: Vec<u16> = deal.libraries[usize::from(seat)][..7].to_vec();
        got.sort_unstable();
        want.sort_unstable();
        assert_eq!(
            got, want,
            "seat {seat} must draw the top 7 of its own dealt library"
        );
    }
}

#[test]
fn the_same_with_the_first_seat_conceding_and_with_the_last() {
    for gone in [0u8, 3u8] {
        let (mut s, deal) = new_session(0);
        assert_eq!(ask_of(&mut s).kind, "choose");
        s.concede(gone).unwrap_or_else(|e| panic!("{}", e.reason()));
        finish_opening(&mut s);

        assert!(hand_of(&mut s, gone).is_empty());
        for seat in 0..N as u8 {
            if seat == gone {
                continue;
            }
            let mut got = hand_of(&mut s, seat);
            let mut want: Vec<u16> = deal.libraries[usize::from(seat)][..7].to_vec();
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(
                got, want,
                "after seat {gone} concedes, seat {seat} must draw its own dealt hand"
            );
        }
    }
}

#[test]
fn a_mulligan_after_a_concession_does_not_take_a_stored_permutation() {
    let (mut s, deal) = new_session(0);
    s.concede(1).unwrap_or_else(|e| panic!("{}", e.reason()));

    // Answer the start choice with seat 0.
    let a = ask_of(&mut s);
    assert_eq!(a.kind, "choose");
    let pick0 = a
        .options
        .iter()
        .find(|o| o.n == Some(0))
        .expect("seat 0")
        .id;
    s.answer(
        a.seat,
        &Answer {
            tag: a.tag,
            ids: vec![pick0],
        },
    )
    .unwrap_or_else(|e| panic!("{}", e.reason()));

    // Seat 0 mulligans once, then everyone keeps.
    let mut mulliganed = false;
    for _ in 0..32 {
        let a = ask_of(&mut s);
        if a.kind != "mulligan" {
            break;
        }
        let act = if a.seat == 0 && !mulliganed {
            mulliganed = true;
            "mulligan"
        } else {
            "keep"
        };
        let id = a
            .options
            .iter()
            .find(|o| o.act == act)
            .expect("mulligan/keep")
            .id;
        s.answer(
            a.seat,
            &Answer {
                tag: a.tag,
                ids: vec![id],
            },
        )
        .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    assert!(mulliganed);

    // Seat 0's post-mulligan hand (before bottoming 1 card, or after) must not
    // be any seat's stored opening 7.
    let mut hand0 = hand_of(&mut s, 0);
    hand0.sort_unstable();
    for (seat, lib) in deal.libraries.iter().enumerate() {
        let mut stored: Vec<u16> = lib[..7].to_vec();
        stored.sort_unstable();
        assert_ne!(
            hand0, stored,
            "mulligan after concession must not reuse seat {seat}'s stored permutation"
        );
    }

    // Export and replay must reach the exact same event hash.
    let line = s.export();
    let (book, names) = book_and_names();
    let replayed = Session::replay(book, names, &line).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(replayed.chain(), s.chain());
}

#[test]
fn a_deal_that_cannot_be_applied_is_refused_not_shuffled() {
    let (_, names) = book_and_names();
    let (decks, deal) = decks_and_deal(0);
    let mut dealt = Dealt::new(&deal, &decks, &names).unwrap_or_else(|e| panic!("{e}"));
    let mut wrong_len = vec![0u16; DECK_LEN - 1];
    assert_eq!(
        dealt.shuffle(&mut wrong_len),
        Err(ChanceError::BadResult { draw: 0 })
    );

    // After seat 1 leaves before the deal, 3 deal shuffles serve seats 0, 2, 3
    // and the 4th shuffle (a mulligan) draws from `deal.seed`, not seat 3's
    // stored permutation.
    let mut dealt2 = Dealt::new(&deal, &decks, &names).unwrap_or_else(|e| panic!("{e}"));
    dealt2.leave(1);
    let mut buf = vec![0u16; DECK_LEN];
    for _ in 0..3 {
        dealt2.shuffle(&mut buf).expect("live seat deal shuffle");
    }
    let seat3_perm = buf.clone();
    dealt2
        .shuffle(&mut buf)
        .expect("mulligan shuffle from seed");
    assert_ne!(
        buf, seat3_perm,
        "4th shuffle after a concession must draw from seed, not seat 3's permutation"
    );
    let mut seeded = gx_state::rng::Rng::new(gx_state::rng::Xoshiro256::from_seed(deal.seed));
    let mut expect = vec![0u16; DECK_LEN];
    seeded.shuffle(&mut expect).expect("rng shuffle");
    assert_eq!(buf, expect);
}
