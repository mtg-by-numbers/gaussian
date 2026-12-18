//! Tests for `rows/3` `posing_obj`, `seat_ids`, and `EdgesV3` relation edge indices
//! (`encode_obs_v3_edges` and `encode_view_v3_edges`) with zero-alloc verification.

use core::mem::offset_of;

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::class;
use gx_encode::facts::CardFacts;
use gx_encode::rows::{
    EdgesV3, GAME3_DIM, KeysV3, MAX_TARGETS, NO_OBJ, NO_SEAT, OBJ3_DIM, OBJECT, OBJECT2_W,
    OPT3_DIM, OPTION2_W, OutV3, ROWS_2, Rows2, SEAT, SEAT2_W, SEAT3_DIM, TARGET_W,
    encode_obs_v3_edges, encode_view_v3_edges, encode_view_v3_with_edges_keys,
    write_view_card_keys,
};
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{Out, SeatEncoder};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore as _, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

#[test]
fn encode_obs_v3_edges_extracts_all_relation_edges_zero_alloc() {
    let mut cells = vec![0i32; ROWS_2.cells()];
    let rows = [1u16, 4, 4, 2]; // 4 seats, 4 objects, 2 target edges
    cells[4] = 4;

    let seats_off = ROWS_2.offset(1);
    let sw = usize::from(SEAT2_W);
    for r in 0..4usize {
        cells[seats_off + r * sw] = r as i32;
        cells[seats_off + r * sw + 2] = 40;
    }

    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    for i in 0..4usize {
        let base = objs_off + i * ow;
        cells[base] = if i == 3 { 2 } else { 1 }; // obj 3 on stack, others on BF
        cells[base + 5] = (i % 4) as i32;
        cells[base + 20] = -1; // unattached
        cells[base + 24] = 0; // not attacking
        cells[base + 25] = -1;
        cells[base + 26] = -1; // not blocking
    }
    // Obj 0 attacks seat 2; Obj 1 blocks Obj 0; Obj 2 is attached to Obj 0.
    cells[objs_off + 24] = SEAT;
    cells[objs_off + 25] = 2;
    cells[objs_off + ow + 26] = 0;
    cells[objs_off + 2 * ow + 20] = 0;

    // Target edges: stack obj 3 targets obj 0 and seat 1.
    let tgts_off = ROWS_2.offset(3);
    let tw = usize::from(TARGET_W);
    cells[tgts_off..tgts_off + 4].copy_from_slice(&[3, 0, OBJECT, 0]);
    cells[tgts_off + tw..tgts_off + tw + 4].copy_from_slice(&[3, 1, SEAT, 1]);

    let mut game = [0u8; GAME3_DIM];
    let mut seats_out = [0u8; 4 * SEAT3_DIM];
    let mut objs_out = [0u8; 4 * OBJ3_DIM];
    let mut groups_out = [0u8; 4];
    let mut opts_out = [0u8; OPT3_DIM];
    let mut opt_refs = [[NO_OBJ; 3]; 1];
    let mut opt_seats = [[NO_SEAT; 2]; 1];
    let mut obj_attached = [0u16; 4];
    let mut obj_blocking = [0u16; 4];
    let mut obj_attack_seat = [0u8; 4];
    let mut targets = [(0u16, 0u16); 8];
    let mut target_seats = [(0u16, 0u8); 8];

    let enc = {
        let _guard = gx_alloc::check::arm();
        let mut out = OutV3 {
            game: &mut game,
            seats: &mut seats_out,
            objects: &mut objs_out,
            groups: &mut groups_out,
            options: &mut opts_out,
            opt_refs: &mut opt_refs,
            opt_seats: &mut opt_seats,
        };
        let mut edges = EdgesV3 {
            obj_attached: &mut obj_attached,
            obj_blocking: &mut obj_blocking,
            obj_attack_seat: &mut obj_attack_seat,
            targets: &mut targets,
            target_seats: &mut target_seats,
        };
        encode_obs_v3_edges(&cells, &rows, &[], 0, None, &mut out, Some(&mut edges))
            .expect("encodes edges")
    };

    assert_eq!(enc.seats, 4);
    assert_eq!(enc.objects, 4);
    assert_eq!(enc.posing_obj, NO_OBJ);
    assert_eq!(&enc.seat_ids[..4], &[0, 1, 2, 3]);
    assert_eq!(obj_attached, [NO_OBJ, NO_OBJ, 0, NO_OBJ]);
    assert_eq!(obj_blocking, [NO_OBJ, 0, NO_OBJ, NO_OBJ]);
    assert_eq!(obj_attack_seat, [2, NO_SEAT, NO_SEAT, NO_SEAT]);
    assert_eq!(enc.n_targets, 1);
    assert_eq!(targets[0], (3, 0));
    assert_eq!(enc.n_target_seats, 1);
    assert_eq!(target_seats[0], (3, 1));
}

#[test]
fn encode_view_v3_edges_matches_obs_edges_and_captures_posing_obj_zero_alloc() {
    let mut store = Box::new(n4::Store::EMPTY);
    let mut derived = Box::new(n4::Derived::ZERO);
    let bf = zone::battlefield(4);
    let stack = zone::stack(4);

    // Slot 0: BF creature (pos 0), Slot 1: BF aura attached to slot 0 (pos 1), Slot 2: stack spell (pos 2).
    for (slot, dest, card) in [
        (0u32, pack_dest(bf, Pos::Bottom), 10u32),
        (1, pack_dest(bf, Pos::Bottom), 11),
        (2, pack_dest(stack, Pos::Bottom), 12),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).is_ok()
        );
    }
    let host_ref = store.obj(0).expect("slot 0 live").to_u32();
    let spell_ref = store.obj(2).expect("slot 2 live").to_u32();
    store.slots[1].attached = host_ref;

    // Push a CastFrame posing object = slot 2 (listed pos 2).
    {
        let r = store.regions();
        let size = CastFrame::SIZE;
        let f = &mut r.frames[0..size];
        f.fill(0);
        f[frame::KIND] = FrameKind::Cast as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(CastFrame, obj)..offset_of!(CastFrame, obj) + 4]
            .copy_from_slice(&spell_ref.to_le_bytes());
        r.control.top = 0;
        r.control.used = size as u16;
        r.control.depth = 1;
    }

    let view = SeatView::new(Board::new(&mut *store, None), 0);
    let codes = [gx_core::legal::code(class::PASS, 0)];
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Target,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let pending = Pending::of(&dec, &codes);

    let mut r2_cells = vec![0i32; ROWS_2.cells()];
    let mut r2_rows = vec![0u16; ROWS_2.blocks.len()];
    let mut r2_opts = vec![0i32; usize::from(OPTION2_W)];
    let mut r2_out = Out {
        cells: &mut r2_cells,
        rows: &mut r2_rows,
    };
    Rows2.encode(&view, &mut r2_out).expect("rows2 state");
    let n_opts = Rows2
        .encode_options(&view, &pending, &mut r2_opts)
        .expect("rows2 opts");

    let mut game_a = [0u8; GAME3_DIM];
    let mut seats_a = [0u8; 4 * SEAT3_DIM];
    let mut objs_a = [0u8; 3 * OBJ3_DIM];
    let mut groups_a = [0u8; 3];
    let mut opts_a = [0u8; OPT3_DIM];
    let mut refs_a = [[NO_OBJ; 3]; 1];
    let mut oseats_a = [[NO_SEAT; 2]; 1];
    let mut att_a = [0u16; 3];
    let mut blk_a = [0u16; 3];
    let mut atk_a = [0u8; 3];
    let mut tgt_a = [(0u16, 0u16); MAX_TARGETS as usize];
    let mut tgts_a = [(0u16, 0u8); MAX_TARGETS as usize];

    let enc_a = {
        let mut out = OutV3 {
            game: &mut game_a,
            seats: &mut seats_a,
            objects: &mut objs_a,
            groups: &mut groups_a,
            options: &mut opts_a,
            opt_refs: &mut refs_a,
            opt_seats: &mut oseats_a,
        };
        let mut edges = EdgesV3 {
            obj_attached: &mut att_a,
            obj_blocking: &mut blk_a,
            obj_attack_seat: &mut atk_a,
            targets: &mut tgt_a,
            target_seats: &mut tgts_a,
        };
        encode_obs_v3_edges(
            &r2_cells,
            &r2_rows,
            &r2_opts,
            n_opts as u16,
            None,
            &mut out,
            Some(&mut edges),
        )
        .expect("obs edges")
    };

    let mut game_b = [0u8; GAME3_DIM];
    let mut seats_b = [0u8; 4 * SEAT3_DIM];
    let mut objs_b = [0u8; 3 * OBJ3_DIM];
    let mut groups_b = [0u8; 3];
    let mut opts_b = [0u8; OPT3_DIM];
    let mut refs_b = [[NO_OBJ; 3]; 1];
    let mut oseats_b = [[NO_SEAT; 2]; 1];
    let mut att_b = [0u16; 3];
    let mut blk_b = [0u16; 3];
    let mut atk_b = [0u8; 3];
    let mut tgt_b = [(0u16, 0u16); MAX_TARGETS as usize];
    let mut tgts_b = [(0u16, 0u8); MAX_TARGETS as usize];

    let enc_b = {
        let _guard = gx_alloc::check::arm();
        let mut out = OutV3 {
            game: &mut game_b,
            seats: &mut seats_b,
            objects: &mut objs_b,
            groups: &mut groups_b,
            options: &mut opts_b,
            opt_refs: &mut refs_b,
            opt_seats: &mut oseats_b,
        };
        let mut edges = EdgesV3 {
            obj_attached: &mut att_b,
            obj_blocking: &mut blk_b,
            obj_attack_seat: &mut atk_b,
            targets: &mut tgt_b,
            target_seats: &mut tgts_b,
        };
        encode_view_v3_edges(&view, Some(&pending), None, &mut out, Some(&mut edges))
            .expect("view edges")
    };

    assert_eq!(game_a, game_b);
    assert_eq!(seats_a, seats_b);
    assert_eq!(objs_a, objs_b);
    assert_eq!(groups_a, groups_b);
    assert_eq!(opts_a, opts_b);
    assert_eq!(refs_a, refs_b);
    assert_eq!(oseats_a, oseats_b);
    assert_eq!(att_a, att_b);
    assert_eq!(att_b, [NO_OBJ, 0, NO_OBJ]);
    assert_eq!(blk_a, blk_b);
    assert_eq!(atk_a, atk_b);
    assert_eq!(enc_a.n_targets, enc_b.n_targets);
    assert_eq!(enc_a.n_target_seats, enc_b.n_target_seats);
    assert_eq!(enc_a.seat_ids, enc_b.seat_ids);
    assert!(enc_a.has_obj_edges && enc_b.has_obj_edges);
    assert!(!enc_a.has_attack_edges && !enc_b.has_attack_edges);
    assert_eq!(enc_a.posing_obj, NO_OBJ);
    assert_eq!(
        enc_b.posing_obj, 2,
        "CastFrame source_object is listed pos 2"
    );

    store.slots[1].attached = 0;
    let keys: Vec<i32> = (1..=12).map(|c| c * 3_571).collect();
    let facts = CardFacts::build(&gx_view::ce::part::NoProgram, 12)
        .with_keys(&keys)
        .expect("keys");
    let view = SeatView::new(Board::new(&mut *store, None), 0).with_facts(&facts);
    let (mut ref_keys, mut obj_keys, mut opt_keys) = ([0i32; 3], [0i32; 3], [(0i32, [0u8; 4]); 1]);
    write_view_card_keys(&view, 3, &mut ref_keys);
    let mut out = OutV3 {
        game: &mut game_b,
        seats: &mut seats_b,
        objects: &mut objs_b,
        groups: &mut groups_b,
        options: &mut opts_b,
        opt_refs: &mut refs_b,
        opt_seats: &mut oseats_b,
    };
    let mut edges = EdgesV3 {
        obj_attached: &mut att_b,
        obj_blocking: &mut blk_b,
        obj_attack_seat: &mut atk_b,
        targets: &mut tgt_b,
        target_seats: &mut tgts_b,
    };
    for (p, want_opts) in [(Some(&pending), true), (None, false)] {
        obj_keys.fill(0);
        let armed = gx_alloc::check::arm();
        let mut kv = KeysV3 {
            obj_keys: &mut obj_keys,
            opt_keys: if want_opts {
                &mut opt_keys[..]
            } else {
                &mut []
            },
        };
        let enc = encode_view_v3_with_edges_keys(
            &view,
            p,
            None,
            &mut out,
            Some(&mut edges),
            Some(&mut kv),
        )
        .expect("fused");
        assert_eq!(
            (armed.disarm(), obj_keys, enc.has_obj_edges, enc.has_attack_edges),
            (0, ref_keys, false, false)
        );
        if want_opts {
            assert_eq!(opt_keys[0], (0, [class::PASS, 0, 0, 0]));
        } else {
            assert_eq!(enc.options, 0);
        }
    }
}
