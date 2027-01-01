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

/// A source of damage that has ceased to exist is picked by the ref and the owner it had
/// (CR 609.7a, 111.7), though the option carries the slot of the ability on the stack that
/// refers to it.
#[test]
fn a_token_that_is_gone_is_picked_by_the_ref_it_had() {
    use gx_core::control::{FrameKind, choose};
    use gx_state::event::emit::frame;
    use gx_state::store::d04_control_stack::FrameChoose;
    use std::mem::offset_of;

    const TOKEN: u16 = 5;
    const ABILITY: u16 = 6;
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    {
        let r = EmitStore::regions(&mut *g);
        let s = &mut r.slots[usize::from(TOKEN)];
        (s.card, s.incarnation, s.zone) = (7, 3, zone::battlefield(r.n));
        s.status |= zone::status::TOKEN;
        s.set_owner(1);
    }
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let had = sess.refs.ref_of(sess.g, TOKEN).expect("a ref");
    {
        let r = EmitStore::regions(sess.g);
        let old = gx_state::store::ObjRef {
            slot: TOKEN,
            incarnation: 3,
        };
        r.slots[usize::from(TOKEN)].zone = zone::NONE;
        let a = &mut r.slots[usize::from(ABILITY)];
        (a.zone, a.stack_source) = (zone::stack(r.n), old.to_u32());
        a.cast_flags |= 1; // Its source's last known information is row 0.
        r.lki[0].old = old.to_u32();
        r.lki_free[0] &= !1;
        // A choice of a source of damage: the record, two slot sets, the seat bytes.
        let tail = FrameChoose::SIZE + 2 * r.slots.len().div_ceil(8).next_multiple_of(8);
        let f = &mut r.frames[..tail + 8];
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(tail as u16 + 8).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameChoose, ckind)] = choose::kind::OBJECT | choose::MIXED;
        f[tail + 2] = 1;
        (r.control.depth, r.control.top, r.control.used) = (1, 0, tail as u16 + 8);
    }
    let pick = code(class::CHOOSE, OBJECT_BASE + u32::from(ABILITY));
    sess.encode_picks(&[pick], OBJECT_BASE).expect("encodable");
    let want = pack(act::PICK, had, 0, 0, owner_flag(Some(1)));
    assert_eq!(sess.cands[0].code, want);
    assert_eq!(sess.cands[0].native_code, pick);
}

/// `#7878` (CR 113, 115.1): stack abilities targeted via `encode_targets` carry
/// `b = REF_NONE` and `x` equal to their 0-based position from the bottom over
/// all abilities on the stack (spells do not increment `x`).
#[test]
fn stack_ability_targets_encode_bottom_to_top_positions() {
    use gx_oracle::canon::target_ability_action;
    use gx_state::event::{Event, EventKind as K, emit::emit};
    use gx_state::journal::NoJournal;
    use gx_state::zone::{Cause, Pos, pack_dest};

    fn setup_stack(items: &[(u8, u16)]) -> (Box<St>, Box<Dv>, Box<Scratch>, Vec<u16>) {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let x = Box::new(Scratch::ZERO);
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GameSetup, 0).with_seat(0).with_c(4),
            &[],
        )
        .expect("setup");
        let stack = zone::stack(4);
        let mut slots = Vec::with_capacity(items.len());
        for (i, &(owner, card)) in items.iter().enumerate() {
            let ev = Event::zone_move(0, i as u32 + 1, pack_dest(stack, Pos::Top), Cause::Create)
                .with_b(u32::from(card) | (u32::from(owner) << 24));
            let obj = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("push");
            slots.push(obj.slot);
        }
        (g, d, x, slots)
    }

    let tgt = |sl: u16| code(class::CHOOSE, OBJECT_BASE + u32::from(sl));
    let book = StandInBook::new();

    // 1. Two abilities of one player on the stack: bottom is x=0, top is x=1.
    let (mut g, mut d, mut x, slots) = setup_stack(&[(0, 0), (0, 0)]);
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    sess.encode_targets(&[tgt(slots[0]), tgt(slots[1])])
        .expect("encodable");
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(0)));
    assert_eq!(sess.cands[1].code, target_ability_action(1, Some(0)));
    assert_ne!(sess.cands[0].code, sess.cands[1].code);

    // 2. One ability of each player on the stack: x counts over all abilities.
    let (mut g, mut d, mut x, slots) = setup_stack(&[(0, 0), (1, 0)]);
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    sess.encode_targets(&[tgt(slots[0]), tgt(slots[1])])
        .expect("encodable");
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(0)));
    assert_eq!(sess.cands[1].code, target_ability_action(1, Some(1)));

    // 3. One ability and one spell: spell keeps its created ref and x=0;
    //    ability gets REF_NONE and x=0.
    let (mut g, mut d, mut x, slots) = setup_stack(&[(0, 7), (0, 0)]);
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let spell_ref = sess.refs.ref_of(sess.g, slots[0]).expect("spell ref");
    sess.encode_targets(&[tgt(slots[0]), tgt(slots[1])])
        .expect("encodable");
    assert_eq!(
        sess.cands[0].code,
        pack(act::TARGET, 0, spell_ref, 0, owner_flag(Some(0)))
    );
    assert_eq!(sess.cands[1].code, target_ability_action(0, Some(0)));

    // 4. Two abilities separated by a spell: spell is skipped when counting x.
    let (mut g, mut d, mut x, slots) = setup_stack(&[(0, 0), (1, 9), (0, 0)]);
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let spell_ref = sess.refs.ref_of(sess.g, slots[1]).expect("spell ref");
    sess.encode_targets(&[tgt(slots[0]), tgt(slots[1]), tgt(slots[2])])
        .expect("encodable");
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(0)));
    assert_eq!(
        sess.cands[1].code,
        pack(act::TARGET, 0, spell_ref, 0, owner_flag(Some(1)))
    );
    assert_eq!(sess.cands[2].code, target_ability_action(1, Some(0)));

    // 5. A ceased ability of a departed seat (CR 608.2m, 800.4a) is skipped.
    let (mut g, mut d, mut x, slots) = setup_stack(&[(2, 0), (0, 0)]);
    EmitStore::regions(&mut *g).header.seat_fields
        [std::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left)] = 1 << 2;
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    sess.encode_targets(&[tgt(slots[1])]).expect("encodable");
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(0)));
}

/// `#7878` (CR 113, 707.10): a copied ability on the stack has a created ref of
/// its own, so `encode_targets` encodes it with that ref (`x = 0`) and
/// `stack_ability_pos` skips it when numbering uncopied abilities above/below.
#[test]
fn copied_ability_on_stack_keeps_its_ref_and_is_not_counted() {
    use crate::canon_state::stack_ability_pos;
    use gx_oracle::canon::{is_created_ref, target_ability_action};
    use gx_state::event::{Event, EventKind as K, emit::emit};
    use gx_state::journal::NoJournal;
    use gx_state::store::ObjRef;
    use gx_state::zone::{Cause, Pos, pack_dest};

    let tgt = |sl: u16| code(class::CHOOSE, OBJECT_BASE + u32::from(sl));
    let book = StandInBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GameSetup, 0).with_seat(0).with_c(4),
        &[],
    )
    .expect("setup");
    let stack = zone::stack(4);

    // Push bottom uncopied ability (seat 0), copy it onto the stack via real
    // `CopyStack` (CR 707.10: `card == 0`, `status::COPY` set), then push a
    // second uncopied ability (seat 0) above the copy.
    let ab0 = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 1, pack_dest(stack, Pos::Top), Cause::Create),
        &[],
    )
    .expect("ab0");
    let copy_slot = ab0.slot + 4;
    let copy = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::CopyStack, 2)
            .with_seat(0)
            .with_a(
                ObjRef {
                    slot: copy_slot,
                    incarnation: 0,
                }
                .to_u32(),
            )
            .with_b(ab0.to_u32()),
        &[],
    )
    .expect("copy");
    let ab1 = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 3, pack_dest(stack, Pos::Top), Cause::Create),
        &[],
    )
    .expect("ab1");

    // Verify stack order bottom-to-top: [ab0, copy, ab1]; copy has card==0 and status::COPY.
    {
        let r = EmitStore::regions(&mut *g);
        let cslot = &r.slots[usize::from(copy.slot)];
        assert_eq!(cslot.card, 0);
        assert_ne!(cslot.status & zone::status::COPY, 0);
    }

    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let copy_ref = sess
        .refs
        .ref_of(sess.g, copy.slot)
        .expect("copied ability takes a created ref");
    assert!(is_created_ref(copy_ref), "copy_ref={copy_ref:#x}");
    assert_eq!(stack_ability_pos(sess.g, ab0.slot), Some(0));
    assert_eq!(stack_ability_pos(sess.g, copy.slot), None);
    assert_eq!(stack_ability_pos(sess.g, ab1.slot), Some(1));

    sess.encode_targets(&[tgt(ab0.slot), tgt(copy.slot), tgt(ab1.slot)])
        .expect("encodable");
    assert!(!sess.stopped);
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(0)));
    assert_eq!(
        sess.cands[1].code,
        pack(act::TARGET, 0, copy_ref, 0, owner_flag(Some(0)))
    );
    assert_eq!(sess.cands[2].code, target_ability_action(1, Some(0)));
    assert_ne!(sess.cands[0].code, sess.cands[1].code);
    assert_ne!(sess.cands[0].code, sess.cands[2].code);
    assert_ne!(sess.cands[1].code, sess.cands[2].code);
}

/// `#7878`: if a target has no ref (`ref_of == None`) and is not a live
/// uncopied ability on the stack (`stack_ability_pos == None`), `encode_targets`
/// stops the game as unencodable instead of silently emitting `x = 0`.
#[test]
fn target_without_ref_outside_stack_stops_as_unencodable() {
    use gx_state::event::{Event, EventKind as K, emit::emit};
    use gx_state::journal::NoJournal;
    use gx_state::zone::{Cause, Pos, pack_dest};

    let tgt = |sl: u16| code(class::CHOOSE, OBJECT_BASE + u32::from(sl));
    let book = StandInBook::new();

    // Case 1: command-zone emblem (no ref, not on stack).
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    {
        let r = EmitStore::regions(&mut *g);
        let s = &mut r.slots[5];
        s.set_owner(0);
        s.zone = zone::command(r.n);
    }
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    assert!(sess.encode_targets(&[tgt(5)]).is_none());
    assert!(sess.stopped);

    // Case 2: ceased ability of a departed seat on the stack (`stack_ability_pos == None`).
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GameSetup, 0).with_seat(0).with_c(4),
        &[],
    )
    .expect("setup");
    let ab = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 1, pack_dest(zone::stack(4), Pos::Top), Cause::Create)
            .with_b(2u32 << 24),
        &[],
    )
    .expect("push");
    EmitStore::regions(&mut *g).header.seat_fields
        [std::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left)] = 1 << 2;
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    assert!(sess.encode_targets(&[tgt(ab.slot)]).is_none());
    assert!(sess.stopped);
}

/// `#7878` (CR 113.8): an ability has no owner, so the flags of a `TARGET` that
/// names one carry its controller, the seat that put it on the stack.
#[test]
fn stack_ability_target_carries_its_controller() {
    use gx_oracle::canon::target_ability_action;
    use gx_state::event::{Event, EventKind as K, emit::emit};
    use gx_state::journal::NoJournal;
    use gx_state::store::ObjRef;

    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let setup = Event::new(K::GameSetup, 0).with_seat(0).with_c(4);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &setup, &[]).expect("setup");
    let slots: Vec<u16> = [1u8, 0]
        .iter()
        .enumerate()
        .map(|(i, &seat)| {
            let free = ObjRef {
                slot: 100 + i as u16,
                incarnation: 0,
            };
            let mut ev = Event::new(K::PushAbility, i as u16 + 1).with_seat(seat);
            ev.a = free.to_u32();
            let obj = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]);
            obj.expect("push").slot
        })
        .collect();

    let book = StandInBook::new();
    let mut sess = empty_session(&mut g, &mut d, &mut x, &book);
    let tgt = |sl: u16| code(class::CHOOSE, OBJECT_BASE + u32::from(sl));
    sess.encode_targets(&[tgt(slots[0]), tgt(slots[1])])
        .expect("encodable");
    assert_eq!(sess.cands[0].code, target_ability_action(0, Some(1)));
    assert_eq!(sess.cands[1].code, target_ability_action(1, Some(0)));
}
