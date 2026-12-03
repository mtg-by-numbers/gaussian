//! Tests for convoke/improvise tap-pay option decoding (`Operand::TapPay`,
//! #1401 item 31) and strict `Operand::Name` checking in `kit` (#1401 item 32).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::cast::{convoke, stage};
use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, frame_size};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::kit;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }

    fn put(&mut self, slot: u32, z: u8, owner: u8, card: u32) {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).is_ok());
    }

    fn pose_cast_mana(&mut self) -> u16 {
        let r = self.g.regions();
        let size = frame_size(FrameKind::Cast, r.slots.len(), 0);
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Cast as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::PC..frame::PC + 2].copy_from_slice(&stage::MANA.to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        r.control.depth = 1;
        r.control.top = at as u16;
        r.control.used = (at + size) as u16;
        at as u16
    }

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
        r.control.depth = 1;
        r.control.top = at as u16;
        r.control.used = (at + size) as u16;
        at as u16
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }

    fn position_of(&mut self, seat: u8, card: u16) -> u16 {
        self.view(seat)
            .objects()
            .position(|o| o.card == card)
            .expect("listed object") as u16
    }
}

fn decision(topic: Topic, answerer: u8, frame: u16, count: usize) -> Decision {
    Decision {
        seat: answerer,
        answerer,
        kind: DecisionKind::Choose,
        topic,
        frame,
        count: count as u16,
        tag: 0,
    }
}

/// #1401 item 31: convoke/improvise `CHOOSE` options in `(Topic::Mana, FrameKind::Cast)`
/// decode `(slot, pip)` into `subject = Named::Object(pos)` and `value = pip`
/// (never raw packed `(slot << 3) | pip` and never `Named::Unlisted`).
#[test]
fn convoke_mana_choose_decodes_subject_and_pip() {
    let mut w = World::new();
    // Populate battlefield permanents and hidden library/hand cards for permutation checks.
    for i in 0..40u32 {
        w.put(i, zone::battlefield(N), (i % N as u32) as u8, 100 + i);
    }
    for s in 0..N as u32 {
        for j in 0..4u32 {
            let slot = 40 + s * 4 + j;
            w.put(slot, zone::library(s as usize), s as u8, 200 + slot);
        }
    }
    let at = w.pose_cast_mana();
    let codes = [
        code(class::CHOOSE, convoke::encode(25, 0)),
        code(class::CHOOSE, convoke::encode(37, 7)),
    ];
    let d = decision(Topic::Mana, 0, at, codes.len());
    let p = Pending::of(&d, &codes);
    let pos_25 = w.position_of(0, 125);
    let pos_37 = w.position_of(0, 137);

    {
        let v = w.view(0);
        let o = v.options(&p).expect("seat 0 answers");
        assert_eq!(o.operand(), gx_encode::Operand::TapPay);
        let got: Vec<(u8, Named, Named, i32)> = o
            .iter()
            .map(|a| (a.class, a.subject, a.target, a.value))
            .collect();
        assert_eq!(
            got,
            [
                (class::CHOOSE, Named::Object(pos_25), Named::None, 0),
                (class::CHOOSE, Named::Object(pos_37), Named::None, 7),
            ],
            "convoke options must decode subject position and pip index"
        );
        let width = usize::from(OPTION_W);
        let mut rows = vec![0i32; width * codes.len()];
        assert_eq!(Rows1.encode_options(&v, &p, &mut rows), Ok(2));
        assert_eq!(rows[1..3], [2, i32::from(pos_25)]);
        assert_eq!(rows[8], 0);
        assert_eq!(rows[width + 1..width + 3], [2, i32::from(pos_37)]);
        assert_eq!(rows[width + 8], 7);
    }

    // Conformance kit checks decode consistency, zero allocs, refusals, and
    // hidden-card permutation invariance.
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        7,
    )
    .unwrap_or_else(|f| panic!("convoke kit check failed: {f:?}"));
    assert_eq!(rep.actions, 2);
    assert!(rep.cards_moved > 0, "hidden cards were permuted: {rep:?}");
}

/// #1401 item 32: `kit::check_seat` must reject `Operand::Name` when `names`
/// is empty or the option index is out of range, and pass when `names` covers
/// every listed option.
#[test]
fn name_choice_kit_rejects_empty_or_out_of_range_names() {
    let mut w = World::new();
    let at = w.pose_name();
    let codes = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
    let d = decision(Topic::Plain, 0, at, codes.len());

    // Missing names table (empty slice) must fail conformance check.
    let p_empty = Pending::of(&d, &codes);
    let err_empty = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p_empty),
        1,
    );
    assert!(
        err_empty.is_err(),
        "empty names table must fail kit check, got {err_empty:?}"
    );

    // Out-of-range index against a non-empty table must also fail.
    let names = [301u32, 709];
    let bad_codes = [code(class::CHOOSE, 5)];
    let bad_d = decision(Topic::Plain, 0, at, bad_codes.len());
    let p_oob = Pending::of(&bad_d, &bad_codes).with_names(&names);
    let err_oob = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p_oob),
        1,
    );
    assert!(
        err_oob.is_err(),
        "out-of-range name index must fail kit check, got {err_oob:?}"
    );

    // Complete names table passes and delivers stable name ids.
    let p_ok = Pending::of(&d, &codes).with_names(&names);
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p_ok),
        1,
    )
    .unwrap_or_else(|f| panic!("valid name choice should pass: {f:?}"));
    assert_eq!(rep.actions, 2);
}
