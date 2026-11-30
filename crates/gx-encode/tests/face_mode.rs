//! A land's or spell's face and a cast's mode reach the option rows: two
//! legal actions that differ only in face or mode encode to different rows
//! (CR 305.1, 712.9 for a land's face; CR 601.2a, 712.8b for a cast's face
//! and mode). Hand-built store, no card data.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic, cast, land};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// Cells of one option row, and where `rows/1` writes each column.
const W: usize = OPTION_W as usize;
const SUBJECT_VALUE: usize = 2;
const FACE: usize = 6;
const MODE: usize = 7;

/// Seat 0's hand: slot 5 a land with a playable back, slot 6 a card with
/// an alternate face and cast-as modes.
fn hand() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, card) in [(5u32, 300u32), (6, 301)] {
        let ev = Event::zone_move(
            0,
            slot,
            pack_dest(zone::hand(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    (g, d)
}

fn priority(codes: &[u32]) -> Decision {
    Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: codes.len() as u16,
        tag: 0,
    }
}

/// Encodes `codes` for seat 0 and returns the rows.
fn rows(g: &mut St, codes: &[u32]) -> Vec<[i32; W]> {
    let d = priority(codes);
    let p = Pending::of(&d, codes);
    let v = SeatView::new(Board::new(g, None), 0);
    let mut out = vec![0i32; W * codes.len()];
    assert_eq!(Rows1.encode_options(&v, &p, &mut out), Ok(codes.len()));
    out.as_chunks::<W>().0.to_vec()
}

/// A land playable as either face, and a spell cast as either face and in
/// a second mode: every option row is its own, and the face and mode cells
/// hold what the action carries.
#[test]
fn face_and_mode_reach_the_option_rows() {
    let (mut g, _d) = hand();
    let codes = [
        code(class::SPECIAL, land::operand(5, 0)),
        code(class::SPECIAL, land::operand(5, 1)),
        code(class::CAST, cast::operand(6, 0, 0)),
        code(class::CAST, cast::operand(6, 1, 0)),
        code(class::CAST, cast::operand(6, 0, 2)),
        code(class::PASS, 0),
    ];
    let rows = rows(&mut g, &codes);
    for (i, a) in rows.iter().enumerate() {
        for b in rows.iter().skip(i + 1) {
            assert_ne!(a, b, "two legal actions share one row");
        }
    }
    let cells: Vec<[i32; 2]> = rows.iter().map(|r| [r[FACE], r[MODE]]).collect();
    assert_eq!(cells, [[0, 0], [1, 0], [0, 0], [1, 0], [0, 2], [0, 0]]);
    assert_eq!(rows[0][SUBJECT_VALUE], rows[1][SUBJECT_VALUE], "one land");
    assert_eq!(rows[2][SUBJECT_VALUE], rows[4][SUBJECT_VALUE], "one card");
}

/// The view decodes the same face and mode the row carries; an action with
/// neither reads 0 and 0.
#[test]
fn the_view_decodes_face_and_mode() {
    let (mut g, _d) = hand();
    let codes = [
        code(class::CAST, cast::operand(6, 1, 3)),
        code(class::SPECIAL, land::operand(5, 1)),
        code(class::PASS, 0),
    ];
    let d = priority(&codes);
    let p = Pending::of(&d, &codes);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let o = v.options(&p).expect("seat 0 answers");
    let got: Vec<(u8, u8)> = o.iter().map(|a| (a.face, a.mode)).collect();
    assert_eq!(got, [(1, 3), (1, 0), (0, 0)]);
    assert!(matches!(
        o.get(0).map(|a| a.subject),
        Some(Named::Object(_))
    ));
}
