//! Encode, decode, the op table and op text allocate nothing
//! (docs/hld/14-speed-alloc.md; gx-prog is a core crate). Checked under the
//! armed allocator of gx-alloc.

gx_alloc::install!();

use core::fmt::{self, Write};
use std::hint::black_box;

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx, Instr, Opcode, TABLE, assemble, disassemble, parse_line};

/// A fixed buffer that implements `fmt::Write` without allocating.
struct Buf {
    bytes: [u8; 8192],
    len: usize,
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[test]
fn encode_decode_table_and_text_allocate_nothing() {
    let mut buf = Buf {
        bytes: [0; 8192],
        len: 0,
    };
    let mut ops = [Op::ZERO; 4];
    let mut back = [Op::ZERO; 4];
    let armed = gx_alloc::check::arm();

    let mut sum = 0u128;
    for info in TABLE.iter() {
        sum ^= info.emits ^ u128::from(info.reads) ^ u128::from(info.chars_reads);
        black_box(Opcode::from_name(info.name));
    }
    for v in 0..1024u16 {
        black_box(Opcode::from_code(v).map(Opcode::info));
    }
    let instrs = [
        Instr::new(
            Opcode::DealDamage,
            Arg::Ctx(Ctx::Source),
            Arg::Reg(1),
            Arg::Imm(3),
        ),
        Instr::new(Opcode::Ne, Arg::Reg(2), Arg::Reg(0), Arg::Ctx(Ctx::Source)),
        Instr::new(Opcode::Return, Arg::Reg(2), Arg::None, Arg::None),
        Instr::new(
            Opcode::AddMana,
            Arg::Ctx(Ctx::Controller),
            Arg::Const(4),
            Arg::None,
        ),
    ];
    for (slot, i) in ops.iter_mut().zip(instrs.iter()) {
        *slot = i.encode().expect("encodes");
        assert_eq!(Instr::decode(*slot), Ok(*i));
    }
    let n = disassemble(&ops, &mut buf).expect("writes");
    let text = core::str::from_utf8(&buf.bytes[..buf.len]).expect("utf-8");
    let first = text.lines().next().expect("a line");
    black_box(parse_line(first).expect("parses"));
    assert_eq!(assemble(text, &mut back), Ok(n));

    assert_eq!(armed.disarm(), 0);
    assert_eq!(back, ops);
    black_box(sum);
}
