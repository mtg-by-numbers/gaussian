use gx_bench::transition::n4::{Dv, St};
use gx_core::legal::{class, code};
use gx_oracle::canon::{StartGame, act, unpack};
use gx_state::scratch::n4::Scratch;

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
