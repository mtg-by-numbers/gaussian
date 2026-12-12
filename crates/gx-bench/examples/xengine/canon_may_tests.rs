//! `forced_pick` over a tap-N-untapped cost (CR 602.2b, 601.2h): the pick whose
//! candidates must all be taken is elided. Split out of `canon_encoding_tests.rs`,
//! whose book it uses.

use super::*;

pub(super) const TAP_THREE: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 3,
    filter: Filter::ANY,
}];
pub(super) const TAP_TWO: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 2,
    filter: Filter::ANY,
}];
/// The cost of an instruction: give up two other permanents.
const SAC_TWO: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 2,
    filter: Filter::ANY,
}];

/// Drives one activation of `card` under seat 0 with `others` more untapped
/// permanents beside the source, and returns the number of candidates of its
/// first tap pick and whether `forced_pick` elides it.
fn tap_pick(card: u16, others: u32) -> (usize, Option<u16>) {
    let mut book = EncBook::new();
    book.paid = &SAC_TWO;
    let filler = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&filler, &empty_cmd, &filler, &filler, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, false);
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        sg,
        refs,
    );
    let src = create_permanent(&mut sess, card, 0, 300);
    for i in 0..others {
        create_permanent(&mut sess, CARD_FILLER, 0, 301 + i);
    }
    sess.refs.sync_created(sess.g);

    let mut buf = [0u32; 1024];
    let mut o = sess.keep_all_mulligans(o).expect("mulligans");
    let activate_code = code(class::ACTIVATE, activate::operand(src, 0));
    for _ in 0..400 {
        let Outcome::Decision(dec) = o else {
            panic!("the game ended before the ability was activated: {o:?}")
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority && dec.seat == 0 {
            if let Some(i) = buf[..n].iter().position(|&c| c == activate_code) {
                o = sess.apply_native(&dec, i as u16).expect("activate");
                break;
            }
            let pass = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Pass))
                .expect("a priority decision offers a pass");
            o = sess.apply_native(&dec, pass as u16).expect("pass");
            continue;
        }
        o = sess.handle_decision(dec).expect("handle decision");
        assert!(!sess.stopped, "the session stopped before the activation");
    }
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("the game ended before the tap pick: {o:?}")
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Choose && dec.topic == Topic::Permanent {
            return (n, sess.forced_pick(&dec, &buf[..n]));
        }
        let i = if dec.topic == Topic::YesNo {
            buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Choose { n: 1 }))
                .expect("the payment asks yes or no")
        } else {
            0
        };
        o = sess.apply_native(&dec, i as u16).expect("answer");
    }
    panic!("no tap pick was posed");
}

/// "Tap three untapped permanents" with exactly three (the source counts, CR
/// 602.2b) has one outcome: the first pick is elided, as gorge asks nothing.
#[test]
fn a_tap_cost_with_as_many_candidates_as_picks_is_elided() {
    let (n, forced) = tap_pick(CARD_TAP3, 2);
    assert_eq!(n, 3, "three candidates for three picks");
    assert_eq!(forced, Some(0), "every candidate must be tapped");
}

/// Two picks over three candidates are a real choice and still pose.
#[test]
fn a_tap_cost_with_spare_candidates_still_poses() {
    let (n, forced) = tap_pick(CARD_TAP2, 2);
    assert_eq!(n, 3, "three candidates for two picks");
    assert_eq!(forced, None, "a choice of two of three is posed");
}

/// The same for a cost that an instruction makes (CR 118.12): two to give up and two there is no choice, three is.
#[test]
fn a_resolving_effects_cost_is_elided_when_it_takes_every_candidate() {
    assert_eq!(tap_pick(CARD_PAYER, 2), (2, Some(0)));
    assert_eq!(tap_pick(CARD_PAYER, 3), (3, None));
}
