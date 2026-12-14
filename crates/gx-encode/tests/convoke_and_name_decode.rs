//! Tests for convoke/improvise tap-pay option decoding (`Operand::TapPay`,
//! #1401 item 31), strict `Operand::Name` checking in `kit` (#1401 item 32),
//! and the tap-pay window's non-`CHOOSE` codes (#1461 item 46).

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::cast::{convoke, stage};
use gx_core::control::choose::kind;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, apply, frame_size, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_encode::SeatEncoder;
use gx_encode::kit;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_front::json;
use gx_front::lower::{self, Lowered};
use gx_front::ogram::FaceRec;
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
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

/// #1461 item 46: a `(Topic::Mana, FrameKind::Cast)` window's non-`CHOOSE`
/// codes (`MANA`, `DONE`, `ABANDON`) pass the kit. The tap-pay operand makes
/// each `CHOOSE` an object choice; only those name a listed object.
#[test]
fn tap_pay_conformance_accepts_mana_choose_done_and_abandon() {
    let mut w = World::new();
    for slot in [25u32, 37] {
        w.put(slot, zone::battlefield(N), 0, 100 + slot);
    }
    let at = w.pose_cast_mana();
    let mana = code(class::MANA, gx_core::control::activate::operand(25, 0));
    let convoke = code(class::CHOOSE, convoke::encode(37, 0));
    let done = code(class::DONE, 0);
    let abandon = code(class::DONE, gx_core::control::cast::ABANDON);
    // The pool pays (DONE), a stuck window (ABANDON), and a window with no
    // convoke option at all: none of them is an object choice.
    let windows: [&[u32]; 4] = [
        &[mana, convoke, done],
        &[convoke, done],
        &[convoke, abandon],
        &[mana, done],
    ];
    for codes in windows {
        assert!(
            codes.windows(2).all(|p| p[0] < p[1]),
            "a window lists its codes in canonical order: {codes:x?}"
        );
        let d = decision(Topic::Mana, 0, at, codes.len());
        let p = Pending::of(&d, codes);
        let rep = kit::check_seat(
            &Rows1,
            &mut *w.g,
            None::<&mut kit::Chars<'_, St, Dv>>,
            Some(&p),
            3,
        )
        .unwrap_or_else(|f| panic!("mana window {codes:x?} failed the kit: {f:?}"));
        assert_eq!(rep.actions, codes.len() as u32);
    }
}

/// A card of the IR: a Beast with convoke and a `{G}` mana cost.
fn convoke_bear() -> Lowered {
    let face = FaceRec {
        oracle_id: "00000000-0000-0000-0000-00000000beef".into(),
        name: "Stub Convoke Bear".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(
            br#"{
                "characteristics": {
                    "card_types": ["Creature"],
                    "supertypes": [],
                    "subtypes": ["Beast"],
                    "mana_cost": [{"Color": "Green"}],
                    "power_toughness": [2, 2]
                },
                "abilities": [
                    {"kind": "Mechanic", "args": {"mechanic": "Convoke", "cost": null,
                     "amount": null, "filter": null}}
                ]
            }"#,
        )
        .expect("the stub card's JSON"),
    };
    Lowered {
        oracle_id: face.oracle_id.clone(),
        name: face.name.clone(),
        card: lower::lower(&face).expect("the stub convoke creature lowers"),
        ..Default::default()
    }
}

/// The legal list of `d` as the engine enumerates it now.
fn codes_now(cx: &mut Ctx<'_, '_, NoJournal, (), St, StoreRng>, d: &Decision) -> Vec<u32> {
    let mut codes = vec![0u32; usize::from(d.count)];
    let f = cx.frame(d.frame).expect("the posing frame");
    let mut sink = legal::Sink::all(&mut codes);
    legal::enumerate(cx, f, d.kind, &mut sink);
    codes
}

/// #1461 item 46: a real `gx-core` game stepped into a `Cast` stage
/// `stage::MANA` window with the pool paying, a permanent to tap-pay and
/// `DONE` listed passes `kit::check_seat`. On main the listed `DONE` reads
/// as an object choice and the kit refuses it.
#[test]
fn real_cast_mana_window_passes_kit_check_seat() {
    let bear = convoke_bear();
    let book = RealBook::of(&[&bear]).expect("the stub program compiles");
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(11));
    let deck = [1u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let (window, codes) = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: 0,
        };
        game::start_with(&mut cx, &setup, game::Options::DEFAULT).expect("the game starts");
        // One untapped creature each seat controls: every caster has a
        // permanent to tap-pay with (CR 702.51a).
        for s in 0..4u32 {
            let b = cx.batch().expect("a batch");
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, 500 + s, to, Cause::Create).with_b(1 | s << 24);
            let o = cx.emit_with(&ev, &[]).expect("the creature enters");
            cx.g.slots[usize::from(o.slot)].set_controller(s as u8);
        }
        let mut o = step::<NoJournal, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env)
            .expect("the game steps");
        let mut found = None;
        for _ in 0..2000 {
            let Outcome::Decision(dec) = o else {
                panic!("the game ended before its first mana window")
            };
            if dec.kind == DecisionKind::Choose && dec.topic == Topic::Mana {
                found = Some((dec, codes_now(&mut cx, &dec)));
                break;
            }
            let mut pick = 0;
            if dec.kind == DecisionKind::Priority {
                // A `{G}` in the answerer's pool makes the window's pool pay,
                // so it lists `DONE` (CR 601.2h) beside the tap-pay options.
                let b = cx.batch().expect("a batch");
                let key = mana::key(0, 4, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(dec.seat)
                    .with_c(mana::word(key, 1));
                cx.emit_with(&ev, &[]).expect("the pool takes the mana");
                let list = codes_now(&mut cx, &dec);
                if let Some(i) = list.iter().position(|&c| class_of(c) == class::CAST) {
                    pick = i as u16;
                }
            }
            o = apply::<NoJournal, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env, dec.tag, pick)
                .expect("the game applies the answer");
        }
        found.expect("a cast reaches its mana window")
    };
    assert!(
        codes.iter().any(|&c| c == code(class::DONE, 0)),
        "the pool pays, so the window lists DONE: {codes:x?}"
    );
    assert!(
        codes.iter().any(|&c| class_of(c) == class::CHOOSE),
        "the window lists the tap-pay option: {codes:x?}"
    );
    let p = Pending::of(&window, &codes);
    let rep = kit::check_seat(
        &Rows1,
        &mut *g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        5,
    )
    .unwrap_or_else(|f| panic!("a real cast mana window failed the kit: {f:?}"));
    assert_eq!(rep.actions, codes.len() as u32);
}
