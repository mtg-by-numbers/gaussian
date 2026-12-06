//! Every op round-trips through its 8-byte encoding and through text
//! (docs/hld/02-ir-program-filters.md, "Op catalogue"); malformed bytes are
//! refused at decode.

gx_alloc::install!();

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{
    Arg, AsmErrorKind, CTX_SLOTS, CodeText, Ctx, DecodeError, EncodeError, Instr, Mode, Opcode,
    REGS, Slot, TABLE, assemble, disassemble, parse_line,
};

/// Sample operands for a slot: every mode it accepts, at edge values.
fn samples(slot: Slot) -> Vec<Arg> {
    let mut v = Vec::new();
    if slot == Slot::None {
        return vec![Arg::None];
    }
    if slot.accepts(Mode::Reg) {
        v.extend([Arg::Reg(0), Arg::Reg(REGS as u8 - 1)]);
    }
    if slot.accepts(Mode::Imm) {
        v.extend([Arg::Imm(0), Arg::Imm(7), Arg::Imm(u16::MAX)]);
    }
    if slot.accepts(Mode::Const) {
        v.extend([Arg::Const(0), Arg::Const(u16::MAX)]);
    }
    if slot.accepts(Mode::Ctx) {
        v.extend(Ctx::ALL.iter().copied().map(Arg::Ctx));
    }
    v
}

fn each_instr(mut f: impl FnMut(Instr)) {
    for info in TABLE.iter() {
        let [a, b, c] = info.slots.map(samples);
        for &x in &a {
            for &y in &b {
                for &z in &c {
                    f(Instr::new(info.code, x, y, z));
                }
            }
        }
    }
}

#[test]
fn every_op_round_trips_through_bytes() {
    let mut n = 0;
    each_instr(|i| {
        let op = i.encode().unwrap_or_else(|e| panic!("{i}: {e:?}"));
        assert_eq!(op.code(), i.op as u16);
        assert_eq!(op.page(), 0, "every op is on page 0 today");
        assert_eq!(Instr::decode(op), Ok(i), "{i}");
        n += 1;
    });
    assert!(n >= TABLE.len());
}

#[test]
fn every_op_round_trips_through_text() {
    each_instr(|i| {
        let line = format!("{i}");
        assert_eq!(parse_line(&line), Ok(i), "{line}");
        assert!(line.starts_with(i.op.name()));
    });
    // A whole routine: one line per op, assembled back to the same bytes.
    let mut ops = Vec::new();
    each_instr(|i| ops.push(i.encode().expect("encodes")));
    let mut text = String::new();
    assert_eq!(disassemble(&ops, &mut text), Ok(ops.len()));
    assert_eq!(text.lines().count(), ops.len());
    let mut back = vec![Op::ZERO; ops.len()];
    assert_eq!(assemble(&text, &mut back), Ok(ops.len()));
    assert_eq!(back, ops);
}

#[test]
fn every_decodable_byte_pattern_re_encodes_exactly() {
    let vals = [0u16, 1, 7, 8, 255, u16::MAX];
    for code in 0..1024u16 {
        for modes in 0..64u8 {
            for &a in &vals {
                for &b in &vals {
                    let op = Op::from_raw(code, modes, a, b, a ^ b);
                    if let Ok(i) = Instr::decode(op) {
                        assert_eq!(i.encode(), Ok(op), "{i}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_zero_op_is_ret() {
    assert_eq!(
        Instr::decode(Op::ZERO),
        Ok(Instr::new(Opcode::Ret, Arg::None, Arg::None, Arg::None))
    );
}

#[test]
fn the_filter_example_assembles() {
    // 02, "Filter test": "another creature you control" has a two-op residual.
    let text = "NE r2, r0, ctx.self\nRETURN r2 ; match when not the source\n\n";
    let mut out = [Op::ZERO; 2];
    assert_eq!(assemble(text, &mut out), Ok(2));
    assert_eq!(out[0], Op::new(Opcode::Ne, 0b11_00_00, 2, 0, 0));
    assert_eq!(out[1], Op::new(Opcode::Return, 0, 2, 0, 0));
}

#[test]
fn malformed_ops_are_refused() {
    let free = Op::from_raw(0xB0, 0, 0, 0, 0);
    assert_eq!(Instr::decode(free), Err(DecodeError::Opcode(0xB0)));
    // A reserved block on page 3 and a free code on page 1 are refused by their full code.
    let reserved = Op::from_raw(0x3C0, 0, 0, 0, 0);
    assert_eq!(Instr::decode(reserved), Err(DecodeError::Opcode(0x3C0)));
    let paged = Op::from_raw(0x100, 0, 0, 0, 0);
    assert_eq!(Instr::decode(paged), Err(DecodeError::Opcode(0x100)));
    // RET has no operands: a nonzero unused operand is refused.
    let junk = Op { a: 1, ..Op::ZERO };
    assert_eq!(
        Instr::decode(junk),
        Err(DecodeError::Slot {
            operand: 0,
            slot: Slot::None
        })
    );
    // An ObjRef never sits in an immediate.
    let tap = Op::new(Opcode::Tap, Mode::Imm as u8, 3, 0, 0);
    assert_eq!(
        Instr::decode(tap),
        Err(DecodeError::Slot {
            operand: 0,
            slot: Slot::Obj
        })
    );
    let reg = Op::new(Opcode::Tap, 0, REGS, 0, 0);
    assert_eq!(Instr::decode(reg), Err(DecodeError::Register(REGS)));
    let ctx = Op::new(Opcode::Tap, Mode::Ctx as u8, CTX_SLOTS, 0, 0);
    assert_eq!(Instr::decode(ctx), Err(DecodeError::Context(CTX_SLOTS)));

    let bad = Instr::new(Opcode::Tap, Arg::Imm(1), Arg::None, Arg::None);
    assert_eq!(
        bad.encode(),
        Err(EncodeError::Slot {
            operand: 0,
            slot: Slot::Obj
        })
    );
    let missing = Instr::new(Opcode::Tap, Arg::None, Arg::None, Arg::None);
    assert_eq!(
        missing.encode(),
        Err(EncodeError::Slot {
            operand: 0,
            slot: Slot::Obj
        })
    );
    let extra = Instr::new(Opcode::Tap, Arg::Reg(0), Arg::Reg(1), Arg::None);
    assert_eq!(
        extra.encode(),
        Err(EncodeError::Slot {
            operand: 1,
            slot: Slot::None
        })
    );
    let high_reg = Instr::new(Opcode::Tap, Arg::Reg(8), Arg::None, Arg::None);
    assert_eq!(high_reg.encode(), Err(EncodeError::Register(8)));

    assert_eq!(parse_line("FROB r0"), Err(AsmErrorKind::UnknownOp));
    assert_eq!(parse_line("TAP q1"), Err(AsmErrorKind::BadOperand(0)));
    assert_eq!(
        parse_line("TAP ctx.nobody"),
        Err(AsmErrorKind::BadOperand(0))
    );
    assert_eq!(
        parse_line("ADD r0, r1, r2, r3"),
        Err(AsmErrorKind::TooManyOperands)
    );
    assert_eq!(
        parse_line("ADD r0, r1, bad, r3"),
        Err(AsmErrorKind::BadOperand(2))
    );
    assert_eq!(
        parse_line("ADD r0, r1, r2, "),
        Err(AsmErrorKind::TooManyOperands)
    );
    for (i, &ctx) in Ctx::ALL.iter().enumerate() {
        assert_eq!(Ctx::from_u16(i as u16), Some(ctx));
    }
    assert_eq!(Ctx::from_u16(CTX_SLOTS), None);
    assert_eq!(Ctx::from_u16(u16::MAX), None);
    assert_eq!(parse_line("   ; nothing"), Err(AsmErrorKind::Empty));
    let mut one = [Op::ZERO; 1];
    let full = assemble("RET\nRET\n", &mut one).expect_err("buffer of one");
    assert_eq!((full.line, full.kind), (2, AsmErrorKind::Full));
}

/// The page is bits 14 and 15 of the op word, apart from the modes (D27): a paged code is
/// never read as its page-0 namesake, and the modes do not move it.
#[test]
fn the_page_is_the_op_words_high_bits() {
    let op = Op::from_raw(0x1A0, 0b11_10_01, 7, 8, 9);
    assert_eq!((op.code_lo, op.page(), op.modes()), (0xA0, 1, 0b11_10_01));
    assert_eq!(op.code(), 0x1A0);
    assert!(!op.is(Opcode::Plot), "page 1 is not page 0");
    let bytes = (u16::from(op.page()) << 14) | (u16::from(op.modes()) << 8) | u16::from(op.code_lo);
    assert_eq!(bytes, 0x79A0);
    let low = Op::new(Opcode::Plot, 0b11_10_01, 7, 8, 9);
    assert_eq!((low.code(), low.page()), (Opcode::Plot as u16, 0));
    assert_eq!(
        Op::from_raw(Opcode::Plot as u16, 0, 0, 0, 0).code_lo,
        Opcode::Plot as u8
    );
    assert_eq!(Opcode::from_code(0x1A0), None);
    assert_eq!(Opcode::from_code(Opcode::Plot as u16), Some(Opcode::Plot));
    assert_eq!(Opcode::from_code(0x400), None);
    assert_eq!(
        format!("{} {}", CodeText(0xA0), CodeText(0x1A0)),
        "0xA0 0x1A0"
    );
}
