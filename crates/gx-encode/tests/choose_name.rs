//! A card-name choice (`Choose` kind `NAME`, gx-core `control/choose/name.rs`,
//! CR 201.4, 709.4a, 710.5, 712.16, 716.5) encodes as one option row per entry
//! of `Program::choosable_names()`, with the option's `value` column holding
//! the `u32` name id (never the raw index).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::kit;
use gx_encode::rows::{NAME_RANGE, OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
        }
    }

    /// Writes a `Choose` frame of `kind::NAME` on top of an empty frame stack.
    fn pose_name(&mut self) -> u16 {
        let r = self.g.regions();
        let size = gx_core::control::choose::size(r.slots.len());
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameChoose, ckind)] = kind::NAME;
        r.control.used = (at + size) as u16;
        at as u16
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

fn decision(frame: u16, answerer: u8, count: usize) -> Decision {
    Decision {
        seat: answerer,
        answerer,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame,
        count: count as u16,
        tag: 0,
    }
}

fn encode_rows(w: &mut World, seat: u8, p: &Pending<'_>) -> Vec<Vec<i32>> {
    let width = usize::from(OPTION_W);
    let mut out = vec![0i32; width * p.codes.len()];
    let v = w.view(seat);
    let armed = gx_alloc::check::arm();
    let res = Rows1.encode_options(&v, p, &mut out);
    assert_eq!(armed.disarm(), 0, "no allocation inside option encode");
    assert_eq!(res, Ok(p.codes.len()));
    out.chunks_exact(width).map(<[i32]>::to_vec).collect()
}

#[test]
fn name_choice_encodes_one_option_per_name() {
    let mut w = World::new();
    let at = w.pose_name();
    let names = [17u32, 42, 99];
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let d = decision(at, 1, codes.len());
    let p = Pending::of(&d, &codes).with_names(&names);

    let op = w.view(1).options(&p).map(|o| o.operand());
    assert_eq!(op, Ok(Operand::Name));

    let rows = encode_rows(&mut w, 1, &p);
    assert_eq!(rows.len(), names.len());
    assert_ne!(rows[0], rows[1]);
    assert_ne!(rows[1], rows[2]);
    assert_ne!(rows[0], rows[2]);

    // Other seats are refused the decision.
    for seat in [0u8, 2, 3] {
        assert!(w.view(seat).options(&p).is_err());
    }

    // Conformance kit: determinism, bounds, refusal, decode, zero allocs, redaction.
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        3,
    );
    assert_eq!(rep.map(|r| r.actions), Ok(3));
}

#[test]
fn name_option_value_is_the_name_id() {
    let mut w = World::new();
    let at = w.pose_name();
    let names = [301u32, 709, 1068];
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let d = decision(at, 0, codes.len());
    let p = Pending::of(&d, &codes).with_names(&names);

    {
        let v = w.view(0);
        let o = v.options(&p).expect("seat 0 answers");
        let got: Vec<(u8, Named, Named, i32)> = o
            .iter()
            .map(|a| (a.class, a.subject, a.target, a.value))
            .collect();
        let want: Vec<(u8, Named, Named, i32)> = names
            .iter()
            .map(|&id| (class::CHOOSE, Named::None, Named::None, id as i32))
            .collect();
        assert_eq!(got, want);
    }

    let rows = encode_rows(&mut w, 0, &p);
    for (row, &id) in rows.iter().zip(&names) {
        assert_eq!(row[0], i32::from(class::CHOOSE));
        assert_eq!((row[1], row[2]), (0, -1), "subject is Named::None");
        assert_eq!(row[8], id as i32, "value column holds the name id");
    }

    // An out-of-range index or missing name table never leaks the raw index.
    let bad_codes = [code(class::CHOOSE, 5)];
    let bad_d = decision(at, 0, 1);
    let bad_p = Pending::of(&bad_d, &bad_codes).with_names(&names);
    let bad_rows = encode_rows(&mut w, 0, &bad_p);
    assert_eq!(bad_rows[0][8], -1);
}

/// D-AP7 (CR 201.4): with a non-zero format name universe (`name_count = U`),
/// `Options` and `Rows1` emit the `S` shortlist entries followed by ONE
/// `NAME_RANGE` option record `{ first: S, count: U }` — never 30,000 rows —
/// and picking any `name_id in 0..U` round-trips through `CHOOSE | (S + id)`.
#[test]
fn name_range_option_carries_first_and_count_and_round_trips() {
    let mut w = World::new();
    let at = w.pose_name();
    let shortlist = [17u32, 42, 99];
    let s = shortlist.len() as u32;

    // Case 1: small universe S = 3, U = 5 with dense codes (8 legal actions -> 4 option rows).
    let dense_codes: Vec<u32> = (0..8).map(|i| code(class::CHOOSE, i)).collect();
    let d_small = decision(at, 1, dense_codes.len());
    let p_small = Pending::of(&d_small, &dense_codes)
        .with_names(&shortlist)
        .with_name_count(5);

    {
        let v = w.view(1);
        let o = v.options(&p_small).expect("seat 1 answers");
        assert_eq!(o.operand(), Operand::Name);
        assert_eq!(o.name_range(), Some((s, 5)));
        assert_eq!(o.len(), 4, "3 shortlist rows + 1 NAME_RANGE row");

        let range_act = o.get(3).expect("trailing NAME_RANGE option");
        assert_eq!(range_act.class, class::CHOOSE);
        assert_eq!(range_act.subject, Named::NameRange { first: s, count: 5 });
        assert_eq!(range_act.value, 5);

        // Round-trip a pick inside the range: name_id = 3 -> CHOOSE | (S + 3 - 1).
        let picked = range_act
            .subject
            .pick_name_code(3)
            .expect("name_id 3 is in 1..=5");
        assert_eq!(picked, code(class::CHOOSE, s + 2));
        let decoded = o.decode_code(picked);
        assert_eq!(decoded.class, class::CHOOSE);
        assert_eq!(decoded.value, 3);
        assert_eq!(
            range_act.subject.pick_name_code(0),
            None,
            "0 is the no-name sentinel"
        );
        assert_eq!(
            range_act
                .subject
                .pick_name_code(5)
                .map(|c| c - code(class::CHOOSE, s)),
            Some(4),
            "the last card is nameable"
        );
        assert_eq!(range_act.subject.pick_name_code(6), None);

        let width = usize::from(OPTION_W);
        let mut buf = vec![0i32; width * o.len()];
        let armed = gx_alloc::check::arm();
        let written = Rows1.encode_options(&v, &p_small, &mut buf);
        assert_eq!(armed.disarm(), 0, "no allocation inside option encode");
        assert_eq!(written, Ok(4));
        let rows: Vec<&[i32]> = buf.chunks_exact(width).collect();
        for (i, &id) in shortlist.iter().enumerate() {
            assert_eq!((rows[i][1], rows[i][2], rows[i][8]), (0, -1, id as i32));
        }
        assert_eq!(rows[3][0], i32::from(class::CHOOSE));
        assert_eq!(rows[3][1], NAME_RANGE);
        assert_eq!(rows[3][2], s as i32, "subject holds first = S");
        assert_eq!(rows[3][8], 5, "value holds count = U");
    }

    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p_small),
        11,
    )
    .unwrap_or_else(|f| panic!("NAME_RANGE kit check failed: {f:?}"));
    assert_eq!(rep.actions, 4);

    // Case 2: release-scale universe S = 3, U = 30_000 (far above legal::LIST = 1024).
    // Only S + 1 = 4 option rows are emitted (no 30,000-row blowup).
    let shortlist_codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let d_large = decision(at, 0, (s + 30_000) as usize);
    let p_large = Pending::of(&d_large, &shortlist_codes)
        .with_names(&shortlist)
        .with_name_count(30_000);
    {
        let v = w.view(0);
        let o = v.options(&p_large).expect("seat 0 answers");
        assert_eq!(o.len(), 4);
        assert_eq!(o.name_range(), Some((s, 30_000)));
        let range_act = o.get(3).expect("NAME_RANGE option");
        let picked = range_act
            .subject
            .pick_name_code(24_997)
            .expect("name_id 24_997 is in 1..=30_000");
        assert_eq!(picked, code(class::CHOOSE, s + 24_996));
        assert_eq!(o.decode_code(picked).value, 24_997);

        let width = usize::from(OPTION_W);
        let mut buf = vec![0i32; width * o.len()];
        let armed = gx_alloc::check::arm();
        let written = Rows1.encode_options(&v, &p_large, &mut buf);
        assert_eq!(armed.disarm(), 0);
        assert_eq!(written, Ok(4));
        assert_eq!(buf[3 * width + 1], NAME_RANGE);
        assert_eq!(buf[3 * width + 2], s as i32);
        assert_eq!(buf[3 * width + 8], 30_000);
    }

    let rep_large = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p_large),
        13,
    )
    .unwrap_or_else(|f| panic!("release-scale NAME_RANGE kit check failed: {f:?}"));
    assert_eq!(rep_large.actions, 4);
}
