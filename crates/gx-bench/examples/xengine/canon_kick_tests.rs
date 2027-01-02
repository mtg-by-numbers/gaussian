//! The kicker as part of the cast option (`canon_kick.rs`; CR 601.2b, 702.33a):
//! a kicked cast is its own `CAST` code (the plain code with `FLAG_KICKED`),
//! listed only where the engine would offer YES at the kicker ask, and the
//! chosen option answers that ask without posing it.

use gx_core::control::{DecisionKind, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{FLAG_KICKED, act, kind, pack, seat_ref, unpack};
use gx_oracle::trace::{Record, parse_line, parse_options_into};
use gx_prog::casting::{Casting, flag};
use gx_state::event::EmitStore;
use gx_state::zone;

use super::advance_to;
use super::unless_tests::{DivBook, with_session};
use crate::canon_adapter::kick::ask_shape;

/// Card 4: a sorcery costing {W}{1} with a kicker of one more generic mana.
fn kicker_book() -> DivBook {
    let mut b = DivBook::build(0, false);
    b.castings = vec![Casting {
        flags: flag::KICK,
        pips: [0, 0, 0, 0, 0, 0, 0, 1],
        ..Default::default()
    }];
    b
}

/// The option sets of every `PRIORITY` decision of `trace`.
fn priority_options(trace: &str) -> Vec<Vec<u64>> {
    let mut ks = Vec::new();
    for l in trace.lines() {
        if let Ok(Record::Decision(r)) = parse_line(l)
            && r.kind == kind::PRIORITY
        {
            ks.push(r.k);
        }
    }
    let mut out = Vec::new();
    let mut buf = [0u64; 256];
    for l in trace.lines() {
        if let Ok(Record::OptionsRaw { k, raw, .. }) = parse_line(l)
            && ks.contains(&k)
        {
            let n = parse_options_into(raw, &mut buf).expect("options");
            out.push(buf[..n].to_vec());
        }
    }
    out
}

fn kicked(c: u64) -> bool {
    unpack(c).act == act::CAST && unpack(c).flags & FLAG_KICKED != 0
}

#[test]
fn a_kicked_cast_is_listed_beside_the_plain_one_only_where_the_kicker_is_payable() {
    let book = kicker_book();
    let trace = with_session(&book, |sess, o| {
        sess.kick.on = true;
        let mut o = o;
        for _ in 0..1500 {
            let Outcome::Decision(d) = o else { break };
            o = sess.handle_decision(d).expect("decision");
            if sess.stopped {
                break;
            }
        }
        sess.out.trace.clone()
    });
    let sets = priority_options(&trace);
    let mut plain_only = 0;
    let mut with_kicked = 0;
    for opts in &sets {
        for &c in opts.iter().filter(|&&c| kicked(c)) {
            let twin = c & !u64::from(FLAG_KICKED);
            assert!(
                opts.contains(&twin),
                "plain twin of {c:016x} in {opts:016x?}"
            );
        }
        for &c in opts
            .iter()
            .filter(|&&c| unpack(c).act == act::CAST && !kicked(c))
        {
            if opts.contains(&(c | u64::from(FLAG_KICKED))) {
                with_kicked += 1;
            } else {
                plain_only += 1;
            }
        }
    }
    assert!(plain_only > 0, "a cast with the kicker unpayable: {trace}");
    assert!(with_kicked > 0, "a cast with the kicker payable: {trace}");
}

#[test]
fn choosing_the_kicked_cast_answers_the_kicker_ask_yes_and_the_plain_one_no() {
    let book = kicker_book();
    for want in [true, false] {
        with_session(&book, |sess, o| {
            sess.kick.on = true;
            // A priority decision where the kicker is payable.
            let d = advance_to(sess, o, |s, d| {
                if d.kind != DecisionKind::Priority {
                    return false;
                }
                let mut buf = [0u32; 1024];
                let n = s.list_codes(d, &mut buf);
                (0..n).any(|i| {
                    matches!(decode(buf[i]), Action::Cast { slot, face, .. }
                        if s.single_kicker(slot, face))
                        && s.kick_offered(d, i as u16)
                })
            });
            let mut buf = [0u32; 1024];
            let n = sess.list_codes(&d, &mut buf);
            let i = (0..n)
                .find(|&i| matches!(decode(buf[i]), Action::Cast { .. }))
                .expect("a cast") as u16;
            let i = (0..n as u16)
                .find(|&i| {
                    matches!(decode(buf[usize::from(i)]), Action::Cast { slot, face, .. }
                        if sess.single_kicker(slot, face))
                })
                .unwrap_or(i);
            let o = sess.apply_native(&d, i).expect("begin the cast");
            let Outcome::Decision(ask) = o else {
                panic!("no kicker ask")
            };
            assert_eq!(ask.topic, Topic::Announce);
            let mut codes = [0u32; 1024];
            let n = sess.list_codes(&ask, &mut codes);
            assert_eq!(
                ask_shape(sess.g, &ask, &codes[..n]),
                Some((true, true)),
                "a YES / NO kicker ask"
            );
            sess.kick.cast = want;
            let pos = sess.kick_answer(&ask, &codes[..n]).expect("answered");
            assert!(
                matches!(decode(codes[usize::from(pos)]), Action::Choose { n } if (n != 0) == want),
                "kicked={want}: answered position {pos}"
            );
            assert!(!sess.kick.cast, "the flag is spent");
        });
    }
}

#[test]
fn with_the_listing_off_no_kicked_cast_is_listed() {
    let book = kicker_book();
    let trace = with_session(&book, |sess, o| {
        let mut o = o;
        for _ in 0..1500 {
            let Outcome::Decision(d) = o else { break };
            o = sess.handle_decision(d).expect("decision");
            if sess.stopped {
                break;
            }
        }
        sess.out.trace.clone()
    });
    let sets = priority_options(&trace);
    assert!(sets.iter().flatten().any(|&c| unpack(c).act == act::CAST));
    assert!(!sets.iter().flatten().any(|&c| kicked(c)), "{trace}");
}

/// Whether native code `c` casts card 4 from a hand.
fn cast_of_card4<P: gx_view::ce::part::Program>(
    s: &mut crate::canon_adapter::CanonSession<'_, P>,
    c: u32,
) -> bool {
    matches!(decode(c), Action::Cast { slot, .. }
        if EmitStore::regions(s.g).slots[usize::from(slot)].card == 4)
}

/// `Part of #3180` (CR 601.2b, 702.174a): the gift promise asked as a spell is
/// cast is one CHOOSE: DECLINE for "promise nothing" and one TARGET of the
/// opponent's seat per opponent still in the game, the reference engine's
/// decline plus one option per opponent. It is no unencodable cast announce.
#[test]
fn the_gift_promise_is_decline_and_one_target_per_opponent() {
    let mut book = DivBook::build(0, false);
    book.gift = true;
    with_session(&book, |sess, o| {
        let d = advance_to(sess, o, |s, d| {
            if d.kind != DecisionKind::Priority {
                return false;
            }
            let mut buf = [0u32; 1024];
            let n = s.list_codes(d, &mut buf);
            (0..n).any(|i| cast_of_card4(s, buf[i]))
        });
        let mut buf = [0u32; 1024];
        let n = sess.list_codes(&d, &mut buf);
        let i = (0..n)
            .find(|&i| cast_of_card4(sess, buf[i]))
            .expect("a cast of card 4") as u16;
        let Outcome::Decision(ask) = sess.apply_native(&d, i).expect("begin the cast") else {
            panic!("no gift ask")
        };
        assert_eq!(ask.topic, Topic::Announce);
        let caster = ask.answerer;
        sess.handle_choose(ask).expect("gift ask");
        assert!(!sess.stopped, "no stop: {}", sess.out.trace);
        let k = sess
            .out
            .trace
            .lines()
            .filter_map(|l| match parse_line(l) {
                Ok(Record::Decision(r)) if r.kind == kind::CHOOSE => Some(r.k),
                _ => None,
            })
            .next_back()
            .expect("a CHOOSE is posed");
        let mut buf = [0u64; 16];
        let opts = sess
            .out
            .trace
            .lines()
            .find_map(|l| match parse_line(l) {
                Ok(Record::OptionsRaw { k: rk, raw, .. }) if rk == k => {
                    let n = parse_options_into(raw, &mut buf).expect("options");
                    Some(buf[..n].to_vec())
                }
                _ => None,
            })
            .expect("the options of the gift ask");
        let mut want = vec![pack(act::DECLINE, 0, 0, 0, 0)];
        want.extend(
            (0..4u8)
                .filter(|&s| s != caster)
                .map(|s| pack(act::TARGET, 0, seat_ref(s), 0, 0)),
        );
        want.sort_unstable();
        assert_eq!(opts, want, "decline and one target per opponent");
    });
}

#[test]
fn a_cast_from_exile_has_no_kicked_twin() {
    let book = kicker_book();
    with_session(&book, |sess, o| {
        sess.kick.on = true;
        let d = advance_to(sess, o, |s, d| {
            if d.kind != DecisionKind::Priority {
                return false;
            }
            let mut buf = [0u32; 1024];
            let n = s.list_codes(d, &mut buf);
            (0..n).any(|i| {
                matches!(decode(buf[i]), Action::Cast { slot, face, .. }
                    if s.single_kicker(slot, face))
                    && s.kick_offered(d, i as u16)
            })
        });
        let mut buf = [0u32; 1024];
        let n = sess.list_codes(&d, &mut buf);
        let slot = (0..n)
            .find_map(|i| match decode(buf[i]) {
                Action::Cast { slot, face, .. } if sess.single_kicker(slot, face) => Some(slot),
                _ => None,
            })
            .expect("a kicker card");
        assert!(sess.cast_from_hand(slot), "a card in hand");
        let n_seats = EmitStore::regions(sess.g).n;
        EmitStore::regions(sess.g).slots[usize::from(slot)].zone = zone::exile(n_seats);
        assert!(!sess.cast_from_hand(slot), "the same card in exile");
    });
}

/// `#3437` (CR 601.2b, 118.8): a required additional cost paid one way of several
/// ("sacrifice a creature or pay {3}{B}") is answered by the adapter and posed
/// to nobody, as the reference engine settles it from its payment: the
/// leader takes the sacrifice, `CHOOSE 0`. It is no unencodable cast announce.
/// The fixture's mana way costs nothing, so both ways are payable and asked.
#[test]
fn a_cost_paid_one_way_of_two_is_answered_unposed_by_the_sacrifice() {
    let mut book = DivBook::build(0, false);
    let way = Casting {
        flags: flag::CHOICE,
        ..Default::default()
    };
    let sacrifice = gx_prog::spell::Leg {
        kind: gx_prog::spell::leg::SACRIFICE,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    };
    book.castings = vec![
        Casting {
            alt: sacrifice,
            ..way
        },
        way,
    ];
    with_session(&book, |sess, o| {
        // A cast of card 4 whose cost choice is asked: both ways are payable.
        let mut o = o;
        let ask = loop {
            let d = advance_to(sess, o, |s, d| {
                if d.kind != DecisionKind::Priority {
                    return false;
                }
                let mut buf = [0u32; 1024];
                let n = s.list_codes(d, &mut buf);
                (0..n).any(|i| cast_of_card4(s, buf[i]))
            });
            let mut buf = [0u32; 1024];
            let n = sess.list_codes(&d, &mut buf);
            let i = (0..n)
                .find(|&i| cast_of_card4(sess, buf[i]))
                .expect("a cast of card 4") as u16;
            o = sess.apply_native(&d, i).expect("begin the cast");
            if let Outcome::Decision(a) = o
                && a.topic == Topic::Announce
            {
                break a;
            }
        };
        let mut codes = [0u32; 1024];
        let n = sess.list_codes(&ask, &mut codes);
        let purpose = sess.purpose_of(&ask);
        let pos = sess
            .cost_choice_answer(&ask, &codes[..n], purpose)
            .expect("the cost choice is answered by the adapter");
        assert!(
            matches!(decode(codes[usize::from(pos)]), Action::Choose { n: 0 }),
            "the sacrifice: {:?}",
            decode(codes[usize::from(pos)])
        );
        let posed = sess
            .out
            .trace
            .lines()
            .filter(|l| l.starts_with("D\t"))
            .count();
        sess.handle_choose(ask).expect("cost choice");
        assert!(!sess.stopped, "no stop: {}", sess.out.trace);
        let after = sess
            .out
            .trace
            .lines()
            .filter(|l| l.starts_with("D\t"))
            .count();
        assert_eq!(after, posed, "nothing is posed: {}", sess.out.trace);
    });
}

/// `Part of #6020` (CR 601.2b, 107.3a, 118.3): "as an additional cost, pay X
/// life" names an X no mana symbol shows. The engine announces it with the
/// other choices, so the cast's announce is one `NUMBER` over the amounts the
/// engine offers (0 to the caster's life), purpose the cast, and no stop.
#[test]
fn an_x_only_the_additional_cost_names_is_one_number_row() {
    let mut book = DivBook::build(0, false);
    book.castings = vec![Casting {
        flags: flag::ADDITIONAL,
        pips: [0; 8],
        alt: gx_prog::spell::Leg {
            kind: gx_prog::spell_legs::LIFE_X,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        },
        ..Default::default()
    }];
    with_session(&book, |sess, o| {
        let d = advance_to(sess, o, |s, d| {
            if d.kind != DecisionKind::Priority {
                return false;
            }
            let mut buf = [0u32; 1024];
            let n = s.list_codes(d, &mut buf);
            (0..n).any(|i| cast_of_card4(s, buf[i]))
        });
        let mut buf = [0u32; 1024];
        let n = sess.list_codes(&d, &mut buf);
        let i = (0..n)
            .find(|&i| cast_of_card4(sess, buf[i]))
            .expect("a cast of card 4") as u16;
        let Outcome::Decision(ask) = sess.apply_native(&d, i).expect("begin the cast") else {
            panic!("no announce ask")
        };
        assert_eq!(ask.topic, Topic::Announce);
        let mut codes = [0u32; 1024];
        let n = sess.list_codes(&ask, &mut codes);
        let amounts: Vec<u16> = codes[..n]
            .iter()
            .map(|&c| match decode(c) {
                Action::Choose { n } => n as u16,
                other => panic!("not a choose: {other:?}"),
            })
            .collect();
        let life = EmitStore::regions(sess.g).seats[usize::from(ask.answerer)].life;
        assert_eq!(
            amounts,
            (0..=life as u16).collect::<Vec<_>>(),
            "0 to the life the caster has"
        );
        sess.handle_choose(ask).expect("announce ask");
        assert!(!sess.stopped, "no stop: {}", sess.out.trace);
        assert!(
            !sess.out.trace.contains("unsupported cast announce"),
            "{}",
            sess.out.trace
        );
        let last = sess
            .out
            .trace
            .lines()
            .filter_map(|l| match parse_line(l) {
                Ok(Record::Decision(r)) => Some(r),
                _ => None,
            })
            .next_back()
            .expect("a decision is posed");
        assert_eq!(last.kind, kind::CHOOSE);
        let mut buf = [0u64; 256];
        let opts = sess
            .out
            .trace
            .lines()
            .find_map(|l| match parse_line(l) {
                Ok(Record::OptionsRaw { k, raw, .. }) if k == last.k => {
                    let n = parse_options_into(raw, &mut buf).expect("options");
                    Some(buf[..n].to_vec())
                }
                _ => None,
            })
            .expect("the options of the X ask");
        let mut want: Vec<u64> = amounts
            .iter()
            .map(|&v| pack(act::NUMBER, 0, 0, v, 0))
            .collect();
        want.sort_unstable();
        assert_eq!(opts, want, "one NUMBER per amount");
    });
}
