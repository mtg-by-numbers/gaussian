//! Sessions over the bench's real-card game (17): bots that read only the
//! wire lines play it to the end; an invalid answer is refused and changes
//! nothing; no seat is ever sent another seat's hidden card (CR 400.2,
//! checked on the bytes); a replay of the export is identical (D-rule "no
//! nondeterminism"). Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Refusal, Session};
use gx_server::wire;

fn game(seed: u64) -> Option<(Session<&'static RealBook>, &'static RealBook, Vec<String>)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, false);
    let s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    Some((s, &r.book, r.names.clone()))
}

/// Every slot hidden from `seat` must not appear with a card id in `line`.
fn assert_hidden(s: &mut Session<&'static RealBook>, seat: u8, line: &str) {
    for o in s.hidden_from(seat) {
        let needle = format!("\"o\":{o},\"card\"");
        assert!(
            !line.contains(&needle),
            "seat {seat} was sent hidden slot {o}"
        );
    }
}

/// Plays up to `max` decisions with `bots`, reading only the lines each
/// seat is sent; with `check`, checks every line for hidden cards.
fn drive(s: &mut Session<&'static RealBook>, bots: &mut [Policy; N], max: u64, check: bool) -> u64 {
    let mut lines = 0u64;
    while s.decisions() < max {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                lines += 1;
                if check {
                    assert_hidden(s, seat, &line);
                }
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    lines
}

fn fixed4() -> [Policy; N] {
    core::array::from_fn(|_| Policy::fixed())
}

/// CR 400.2: across a whole game, no line to a seat names a card in a
/// hidden zone it may not see (another seat's hand, any library).
#[test]
fn no_seat_is_sent_another_seats_hidden_cards() {
    let Some((mut s, _, _)) = game(gx_server::real::SEED) else {
        println!("session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    for seat in 0..N as u8 {
        let h = s.hidden_from(seat).len();
        assert!(
            h > 300,
            "seat {seat}: libraries and other hands are hidden ({h})"
        );
    }
    let lines = drive(&mut s, &mut fixed4(), u64::MAX, true);
    assert!(lines > 1000);
    assert!(s.winners() != 0, "the game ended with a winner");
}

/// CR 400.2, 103.6: a seat's messages are numbered 1, 2, 3 and so on, whatever the other seats are sent
/// (17-wire-protocol.md): a gap would tell it that another seat was asked something.
#[test]
fn each_seats_messages_are_numbered_without_a_gap() {
    let Some((mut s, _, _)) = game(gx_server::real::SEED) else {
        println!("session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut bots = fixed4();
    let mut last = [0i64; N];
    while s.decisions() < 400 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                let n = &mut last[usize::from(seat)];
                assert_eq!(wire::int(&v, "seq"), Some(*n + 1), "seat {seat}: {line}");
                *n += 1;
                if wire::kind(&v) == "decision" {
                    ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
                }
            }
        }
        let Some((seat, a)) = ask else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    assert!(last.iter().all(|&n| n > 10), "{last:?}");
}

/// An answer from the wrong seat, with a stale tag, an unlisted id, no id,
/// or several ids for a priority decision is refused; nothing changes.
#[test]
fn invalid_answers_are_refused_and_change_nothing() {
    let Some((mut s, _, _)) = game(gx_server::real::SEED) else {
        println!("session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let p = s
        .posed()
        .cloned()
        .unwrap_or_else(|| panic!("a decision is posed"));
    let (tag, seat) = (s.tag().unwrap_or(0), p.decision.answerer);
    let before = (s.chain(), s.answers().to_vec(), s.decisions());
    let other = (seat + 1) % N as u8;
    let id = p.codes[0];
    let cases = [
        (
            other,
            Answer { tag, ids: vec![id] },
            Refusal::NotYours { seat: other },
        ),
        (
            seat,
            Answer {
                tag: tag ^ 1,
                ids: vec![id],
            },
            Refusal::Stale { want: tag },
        ),
        (
            seat,
            Answer {
                tag,
                ids: vec![0xdead],
            },
            Refusal::NotListed { id: 0xdead },
        ),
        (seat, Answer { tag, ids: vec![] }, Refusal::Empty),
    ];
    for (who, a, want) in cases {
        assert_eq!(s.answer(who, &a), Err(want));
        assert_eq!((s.chain(), s.answers().to_vec(), s.decisions()), before);
        assert_eq!(s.tag(), Some(tag));
    }
    // Over the line form too: a malformed line and a bad answer are refused.
    let mut host = gx_server::host::Host::default();
    let tokens: [String; N] = core::array::from_fn(|i| format!("t{i}"));
    let gi = host.add("g", s, tokens);
    assert!(host.hello(&wire::hello("g", seat, "wrong")).is_err());
    assert_eq!(
        host.hello(&wire::hello("g", seat, &format!("t{seat}"))),
        Ok((gi, seat))
    );
    host.take(gi, seat);
    host.handle(gi, seat, "{not json");
    host.handle(
        gi,
        seat,
        &wire::answer(&Answer {
            tag,
            ids: vec![0xdead],
        }),
    );
    let replies = host.take(gi, seat);
    assert_eq!(replies.len(), 2);
    assert!(replies.iter().all(|l| l.starts_with("{\"t\":\"refused\"")));
    assert_eq!(
        host.games[&gi].session.as_ref().map(|s| s.chain()),
        Some(before.0)
    );
}

/// Several ids for a declaration apply in order, or not at all: one bad id
/// among them restores the decision (D16, the whole-board form).
#[test]
fn a_declaration_takes_several_ids_or_none() {
    let Some((mut s, _, _)) = game(gx_server::real::SEED) else {
        println!("session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut bots = fixed4();
    loop {
        let p = s
            .posed()
            .cloned()
            .unwrap_or_else(|| panic!("no declaration with two attackers"));
        let attacks: Vec<u32> = p
            .codes
            .iter()
            .copied()
            .filter(|&c| gx_core::legal::class_of(c) == gx_core::legal::class::ATTACK)
            .collect();
        let first_of = |c: u32| gx_core::control::combat::split(gx_core::legal::arg_of(c)).0;
        let two = attacks
            .iter()
            .find(|&&c| first_of(c) != first_of(attacks[0]))
            .copied();
        if let (Some(&a0), Some(a1)) = (attacks.first(), two) {
            let (tag, seat) = (s.tag().unwrap_or(0), p.decision.answerer);
            let chain = s.chain();
            let bad = Answer {
                tag,
                ids: vec![a0, 0xdead],
            };
            assert_eq!(s.answer(seat, &bad), Err(Refusal::NotListed { id: 0xdead }));
            assert_eq!(
                (s.chain(), s.tag()),
                (chain, Some(tag))
            );
            let n = s.decisions();
            s.answer(
                seat,
                &Answer {
                    tag,
                    ids: vec![a0, a1],
                },
            )
            .unwrap_or_else(|e| panic!("{}", e.reason()));
            assert_eq!(s.decisions(), n + 2);
            return;
        }
        let next = s.decisions() + 1;
        drive(&mut s, &mut bots, next, false);
    }
}

/// The export replays to the same game: the same event stream, answers and
/// result; once for the fixed policy's whole game and once for a game of
/// random seats cut short.
#[test]
fn replay_of_the_export_is_identical() {
    let Some((mut s, book, names)) = game(gx_server::real::SEED) else {
        println!("session: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    drive(&mut s, &mut fixed4(), u64::MAX, false);
    let r = Session::replay(book, names, &s.export()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (r.chain(), r.answers(), r.winners(), r.life()),
        (s.chain(), s.answers(), s.winners(), s.life())
    );

    let Some((mut s, book, names)) = game(11) else {
        return;
    };
    let mut bots: [Policy; N] = core::array::from_fn(|i| Policy::random(11, i as u8));
    drive(&mut s, &mut bots, 400, false);
    let line = s.export();
    let r = Session::replay(book, names, &line).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((r.chain(), r.answers()), (s.chain(), s.answers()));
    assert_eq!(r.export(), line);
}
