//! Opcode numbers are frozen (docs/hld/02-ir-program-filters.md, "Op catalogue";
//! D24): this golden list pins every opcode and name. A new op appends a line;
//! a changed or removed line is a format break, never an edit to make this pass.

gx_alloc::install!();

use gx_prog::op::{DEFERRED, FREE, Opcode, Slot, TABLE, is_deferred};

const GOLDEN: &str = "\
0x00 RET
0x01 RETURN
0x02 JUMP
0x03 JUMP_IF
0x04 JUMP_IF_NOT
0x05 CALL
0x06 TEST
0x07 FOR_EACH_OBJ
0x08 FOR_EACH_SEAT
0x09 NEXT
0x0A BATCH_OPEN
0x0B BATCH_CLOSE
0x0C FOR_EACH_IN
0x10 LOAD
0x11 EVENT_LOAD
0x12 EVENT_STORE
0x13 ADD
0x14 SUB
0x15 MUL
0x16 DIV
0x17 DIV_UP
0x18 MIN
0x19 MAX
0x1A EQ
0x1B NE
0x1C LT
0x1D LE
0x1E SET_OP
0x1F SET_ADD
0x20 GET
0x21 COUNT
0x22 COUNT_COUNTERS
0x23 HAS_SUBTYPE
0x24 NAME_SHARES
0x25 NAME_DIFFERS
0x26 NAMES_DISTINCT
0x27 BASE_PT
0x28 WAS_SORCERY_TIMING
0x29 TARGET_COUNT
0x2A TARGETS_ANY
0x2B TARGETS_ONLY
0x2C FOLLOW
0x2D GET_TALLY
0x2E COUNT_SET
0x2F COUNT_DISTINCT
0x30 TARGET
0x31 CHOOSE_MAY
0x32 CHOOSE_OBJ
0x33 CHOOSE_SEAT
0x34 CHOOSE_NUMBER
0x35 CHOOSE_VALUE
0x36 CHOOSE_RANDOM
0x37 CHOOSE_OBJS
0x3A MODE
0x3B CHOOSE_HAND
0x40 MOVE
0x41 PUT_ONTO_BATTLEFIELD
0x42 DESTROY
0x43 SACRIFICE
0x44 DISCARD
0x45 MILL
0x46 EXILE
0x47 COUNTER
0x48 DRAW
0x49 SHUFFLE
0x4A SEARCH
0x4B SCRY
0x4C SURVEIL
0x4D REVEAL
0x4E LOOK_AT
0x4F TAKE_TOP
0x50 CREATE_TOKEN
0x51 CREATE_TOKEN_COPY
0x52 CREATE_EMBLEM
0x53 COPY_STACK_OBJECT
0x54 MELD
0x55 MANIFEST
0x56 MOVE_SET
0x57 PUT_ATTACHED
0x58 CAST
0x59 DRAWN
0x5A CREATE_TOKEN_COPY_TAPPED
0x5B CHANGE_TARGETS
0x5C CREATE_TOKEN_COPY_EXCEPT
0x5D CREATE_TOKEN_SIZED
0x5E COPY_STACK_OBJECT_SAME
0x5F COPY_STACK_OBJECT_TO
0x60 TAP
0x61 UNTAP
0x62 PHASE_OUT
0x63 PHASE_ALL
0x64 TURN_FACE_UP
0x65 SET_FACE
0x66 ATTACH_TO
0x67 UNATTACH
0x68 EXCHANGE_CONTROL
0x69 DESIGNATE
0x6A UNDESIGNATE
0x6B PHASE_IN
0x70 ADD_COUNTERS
0x71 REMOVE_COUNTERS
0x72 MOVE_COUNTERS
0x73 GAIN_LIFE
0x74 LOSE_LIFE
0x75 SET_LIFE
0x76 EXCHANGE_LIFE
0x77 PAY_LIFE
0x78 DEAL_DAMAGE
0x79 REMOVE_DAMAGE
0x7A ADD_MANA
0x7B PAY_COST
0x7C POOL_COUNT
0x7D DEAL_DAMAGE_UNPREVENTABLE
0x80 ADD_EFFECT
0x81 DELAY
0x82 REFLEX
0x83 LINK
0x84 NOTE
0x85 FLIP
0x86 ROLL
0x87 UNEARTH
0x88 SHIELD
0x89 DEAL_DAMAGE_EXCESS
0x8A COLLECT_NEXT
0x8B FIGHT_EACH
0x8C HIDEAWAY
0x8D HIDDEN
0x8F LINKED_SET
0x90 ADD_TURN
0x91 ADD_STEP
0x92 SKIP_NEXT
0x93 END_TURN
0x94 END_COMBAT
0x95 ENTER_ATTACKING
0x96 REMOVE_FROM_COMBAT
0x97 LOSE_GAME
0x98 WIN_GAME
0x99 DRAW_GAME
0x9A RESTART
0x9B ENTER_BLOCKING
0x9C RESELECT
0x9D BECOME_BLOCKED
0xA0 IN_SET
0xA1 TARGET_SHARE
0xA3 COPY_VALUE
0xA4 REGENERATE
0xA5 DESTROY_NO_REGEN
0xA6 IMPULSE_EXILE
0xA7 LOOK_ARRANGE
0xA9 ADD_COMBAT
0xAA FIGHT
0xAB DIE_EXILE
0xAC RETURN_END_STEP
0xAD CHOOSE_FROM_HAND
0xAE FORETELL
0xAF PLOT
0xB0 VENTURE
0xB1 GRANT_RULE
0xB2 ONCE_TAKEN
0xB3 ONCE_MARK
0xB4 AIRBEND
0xB5 ORDER_COPIES
0xB6 MAY_PLAY
0xB7 SOLE_TARGET
0xB8 COPY_STACK_OBJECT_FOR
0xB9 RESOLVED
0xBA ATTACK_NEXT_TURN
0xBB RUN_WORD
0xBC RUN_SHARE
0xBD MUST_CHANGE_TARGET
0xBE HIDE_ANSWER
0xBF REVEAL_ANSWERS
0xC0 PERMIT
0xC1 KEYWORDS_OF
0xDC COPY_STACK_OBJECT_EXCEPT
0xDD COPY_CARD
0xDE COPY_OF_CARD
0xDF OPEN_ATTRACTION
0xE0 CHOOSE_STICKER
0xE1 PUT_STICKER
0xE2 COUNT_STICKERS
";

#[test]
fn opcodes_match_the_golden_list() {
    let mut n = 0;
    for (line, row) in GOLDEN.lines().zip(TABLE.iter()) {
        let (code, name) = line.split_once(' ').expect("golden line is CODE NAME");
        let code = u8::from_str_radix(code.trim_start_matches("0x"), 16).expect("hex opcode");
        assert_eq!(
            (row.code as u8, row.name),
            (code, name),
            "golden line {}",
            n + 1
        );
        n += 1;
    }
    assert_eq!(
        n,
        GOLDEN.lines().count(),
        "the op table is shorter than the golden list"
    );
    assert_eq!(n, TABLE.len(), "an op was added without a golden line");
}

#[test]
fn every_byte_is_an_op_free_or_reserved() {
    for v in 0..=255u8 {
        match Opcode::from_u8(v) {
            Some(op) => {
                assert_eq!(op as u8, v);
                assert_eq!(Opcode::from_name(op.name()), Some(op));
                assert!(v < FREE.0, "op {} outside the used range", op.name());
            }
            None => assert!(!is_deferred(v)),
        }
    }
    // The deferred blocks are released: past the last row all is free, none reserved.
    assert!(DEFERRED.is_empty());
    assert_eq!(FREE, (0xE3, 0xFF));
    assert!((FREE.0..=0xFF).all(|v| Opcode::from_u8(v).is_none()));
}

#[test]
fn table_order_uniqueness_info_and_slots() {
    let mut prev: Option<u8> = None;
    for row in TABLE.iter() {
        let code = row.code as u8;
        if let Some(p) = prev {
            assert!(p < code, "op table is not strictly ordered at {code:#x}");
        }
        prev = Some(code);

        // Every Opcode maps to its exact TABLE entry, never the fallback row.
        assert_eq!(Opcode::from_u8(code), Some(row.code));
        assert!(
            core::ptr::eq(row.code.info(), row),
            "Opcode::info did not return TABLE row for {}",
            row.name
        );
        assert!(!row.name.is_empty());

        let (lo, hi) = row.group.range();
        assert!(
            (lo..=hi).contains(&code),
            "{} outside group range",
            row.name
        );

        let expected_arity = row
            .slots
            .iter()
            .take_while(|s| !matches!(s, Slot::None))
            .count();
        assert_eq!(row.arity(), expected_arity, "arity for {}", row.name);
        assert!(
            row.slots[expected_arity..]
                .iter()
                .all(|s| matches!(s, Slot::None)),
            "used slot after unused slot in {}",
            row.name
        );
        for slot in Slot::ALL {
            assert_eq!(
                row.has(slot),
                row.slots.contains(&slot),
                "has({slot:?}) for {}",
                row.name
            );
        }
    }
}
