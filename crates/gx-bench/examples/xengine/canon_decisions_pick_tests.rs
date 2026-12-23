use gx_bench::transition::n4::{Dv, St};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_oracle::canon::{REF_NONE, StartGame, act, owner_flag, pack, seat_ref, unpack};
use gx_state::event::EmitStore;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;

use super::super::{CanonKind, CanonSession};
use crate::canon_state::RefTable;
use crate::self_check::StandInBook;

use super::tests::test_session;

fn empty_session<'a>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a StandInBook,
) -> CanonSession<'a, StandInBook> {
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    test_session(
        g,
        d,
        x,
        book,
        CanonKind::Fixed,
        false,
        None,
        start,
        RefTable::new(16),
    )
}

/// An "up to N targets" listing holds the stop action beside the targets; it
/// encodes as DONE, the code gorge's pick list poses (CR 601.2c).
#[test]
fn an_up_to_target_listing_encodes_its_stop_action_as_done() {
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let codes = [
        code(class::DONE, 0),
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
    ];
    sess.encode_targets(&codes).expect("encodable");
    let acts: Vec<u8> = sess.cands.iter().map(|c| unpack(c.code).act).collect();
    assert_eq!(acts, [act::DONE, act::TARGET, act::TARGET]);
    assert_eq!(sess.cands[0].native_idx, 0, "DONE answers the native DONE");
    assert!(!sess.stopped);
}

/// A colour choice is one MODE per colour ordinal, as gorge poses its
/// "color" options; a modal trigger's mode choice is the same encoding.
#[test]
fn a_colour_choice_and_a_trigger_mode_encode_as_mode_ordinals() {
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let codes: Vec<u32> = (0..5).map(|i| code(class::CHOOSE, i)).collect();
    sess.encode_numbers(&codes, act::MODE).expect("encodable");
    let got: Vec<(u8, u16)> = sess
        .cands
        .iter()
        .map(|c| {
            let u = unpack(c.code);
            (u.act, u.x)
        })
        .collect();
    assert_eq!(
        got,
        (0..5).map(|i| (act::MODE, i)).collect::<Vec<_>>(),
        "W U B R G are MODE 0..4"
    );
}

/// After the first colour of "the colour or colours of your choice" the pick list is the
/// unchosen colours beside DONE: each colour keeps its ordinal as MODE and DONE is DONE, the
/// shape partner B's glue poses (CR 105.1, 608.2d).
#[test]
fn a_colours_pick_list_encodes_the_unchosen_colours_and_done() {
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 3),
        code(class::CHOOSE, 4),
        code(class::DONE, 0),
    ];
    sess.encode_modes(&codes).expect("encodable");
    let got: Vec<(u8, u16)> = sess
        .cands
        .iter()
        .map(|c| {
            let u = unpack(c.code);
            (u.act, u.x)
        })
        .collect();
    assert_eq!(
        got,
        [
            (act::MODE, 0),
            (act::MODE, 1),
            (act::MODE, 3),
            (act::MODE, 4),
            (act::DONE, 0)
        ],
        "the chosen colour (2) is gone; DONE closes the list"
    );
    assert_eq!(sess.cands[4].native_idx, 4, "DONE answers the native DONE");
}

/// A mixed pick list (proliferate or `CHOOSE_SEAT`) carries live seat codes
/// below `OBJECT_BASE`; each encodes as `PICK` of its `seat_ref`.
#[test]
fn a_mixed_pick_list_encodes_live_seat_codes_as_pick_of_seat_ref() {
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]},{"deck":"s1.txt","commanders":[0],"hand":[],"library":[]},{"deck":"s2.txt","commanders":[0],"hand":[],"library":[]},{"deck":"s3.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        start,
        RefTable::new(16),
    );
    let codes = [
        code(class::CHOOSE, 2),
        code(class::CHOOSE, 3),
        code(class::DONE, 0),
    ];
    sess.encode_picks(&codes, OBJECT_BASE).expect("encodable");
    assert_eq!(sess.cands.len(), 3);
    assert_eq!(sess.cands[0].code, pack(act::PICK, seat_ref(2), 0, 0, 0));
    assert_eq!(sess.cands[1].code, pack(act::PICK, seat_ref(3), 0, 0, 0));
    assert_eq!(sess.cands[2].code, pack(act::DONE, 0, 0, 0, 0));
    assert!(!sess.stopped);

    // An eliminated seat (bit 2 in `left`) is not a live seat pick.
    sess.g.header.seat_fields[4] |= 1 << 2;
    assert!(
        sess.encode_picks(&[code(class::CHOOSE, 2)], OBJECT_BASE)
            .is_none()
    );
    assert!(sess.stopped);
}

/// CR 107.14, 118.12: a payment of one or more energy lists the numbers from 1 and a decline. The decline is the number 0,
/// so the list is the contract's `0..=n`, and answers with the engine's own decline. An option list without the mark of
/// such a payment keeps DONE.
#[test]
fn declining_a_payment_of_one_or_more_is_the_number_zero() {
    use gx_core::control::{Ctx, Decision, DecisionKind, Env, Topic, choose};
    use gx_state::event::EmitStore;
    use gx_state::journal::NoJournal;
    use gx_state::store::d04_control_stack::FrameChoose;
    use std::mem::offset_of;

    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, _>::new(sess.g, sess.d, &mut log, &mut env);
    let spec = choose::Spec {
        kind: choose::kind::OPTION,
        seat: 0,
        min: 1,
        max: 1,
        apnap: false,
        dest: 0,
        reg: 0,
    };
    let at = choose::push(&mut cx, &spec).expect("push");
    let codes = [
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
        code(class::DONE, 0),
    ];
    let d = Decision {
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame: at,
        seat: 0,
        answerer: 0,
        count: 3,
        tag: 0,
    };
    // `SOME_FLAG` of `gx-core` `control::choose::option`, and its `MULTI_FLAG`.
    for (mark, declined) in [(0x04, (act::MODE, 0)), (0x01, (act::DONE, 0))] {
        let high = usize::from(at) + offset_of!(FrameChoose, filter) + 1;
        EmitStore::regions(sess.g).frames[high] = mark;
        sess.encode_plain_choose(&d, &codes).expect("encodable");
        let got: Vec<_> = sess
            .cands
            .iter()
            .map(|c| (unpack(c.code).act, unpack(c.code).x))
            .collect();
        assert_eq!(got, [(act::MODE, 1), (act::MODE, 2), declined]);
        assert_eq!(sess.cands[2].native_code, code(class::DONE, 0));
    }
}

/// An object of the command zone that is no card (an emblem) is picked by "no
/// ref" and its owner (`canon.rs` "Refs"; CR 114.1, 609.7a); one with no ref
/// anywhere else still stops the game, as do two of one owner.
#[test]
fn an_emblem_is_picked_by_its_owner() {
    let picked = |slots: &[(u16, bool, u8)]| {
        let book = StandInBook::new();
        let (mut g, mut d, mut x) = (
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
        );
        {
            let r = EmitStore::regions(&mut *g);
            for &(slot, command, owner) in slots {
                let s = &mut r.slots[usize::from(slot)];
                s.set_owner(owner);
                s.zone = if command {
                    zone::command(r.n)
                } else {
                    zone::battlefield(r.n)
                };
            }
        }
        let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
        let codes: Vec<u32> = slots
            .iter()
            .map(|s| code(class::CHOOSE, OBJECT_BASE + u32::from(s.0)))
            .collect();
        let ok = sess.encode_picks(&codes, OBJECT_BASE).is_some();
        ok.then(|| sess.cands.iter().map(|c| c.code).collect::<Vec<u64>>())
    };
    let emblem = |owner| pack(act::PICK, REF_NONE, 0, 0, owner_flag(Some(owner)));
    assert_eq!(
        picked(&[(5, true, 0), (6, true, 1)]),
        Some(vec![emblem(0), emblem(1)])
    );
    assert_eq!(
        picked(&[(5, true, 0), (6, true, 0)]),
        Some(vec![emblem(0), emblem(0)]),
        "equal codes: posing them stops the game"
    );
    assert_eq!(picked(&[(5, false, 0)]), None, "a permanent has a ref");
}
