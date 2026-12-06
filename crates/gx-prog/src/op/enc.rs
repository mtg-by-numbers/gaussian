//! Typed operands and the 8-byte encoding of an op.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and the record `docs/hld/layouts/02-op.toml`: `code_lo` u8, `modes` (2 bits per
//! operand) and `page` (2 bits) in the second byte, then operands a, b, c as u16. The
//! opcode is `code_lo | page << 8`, 10 bits (D27).

use super::code::{Mode, Opcode, Slot};
use super::d02_ir_program_filters::Op;

/// Registers a routine may name: the `Resolve` frame's 8 (04-control-stack).
pub const REGS: u16 = 8;

/// Context slots a routine may name.
pub const CTX_SLOTS: u16 = 8;

/// A context slot: a value a routine reads from its context, not its registers.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctx {
    /// The source object of the ability (`ctx.self`).
    Source = 0,
    /// The seat that controls the ability.
    Controller = 1,
    /// The seat that owns the source.
    Owner = 2,
    /// The active seat.
    Active = 3,
    /// The trigger event's `a` field.
    EventA = 4,
    /// The trigger event's `b` field.
    EventB = 5,
    /// The trigger event's amount.
    EventN = 6,
    /// The value of X (CR 107.3).
    X = 7,
}

impl Ctx {
    /// Every context slot, by number.
    pub const ALL: [Ctx; CTX_SLOTS as usize] = [
        Ctx::Source,
        Ctx::Controller,
        Ctx::Owner,
        Ctx::Active,
        Ctx::EventA,
        Ctx::EventB,
        Ctx::EventN,
        Ctx::X,
    ];

    /// The slot for its number.
    pub const fn from_u16(v: u16) -> Option<Ctx> {
        match Ctx::ALL.split_at_checked(v as usize) {
            Some((_, [c, ..])) => Some(*c),
            _ => None,
        }
    }

    /// Its name in op text, after `ctx.`.
    pub const fn name(self) -> &'static str {
        match self {
            Ctx::Source => "self",
            Ctx::Controller => "controller",
            Ctx::Owner => "owner",
            Ctx::Active => "active",
            Ctx::EventA => "event_a",
            Ctx::EventB => "event_b",
            Ctx::EventN => "event_n",
            Ctx::X => "x",
        }
    }
}

/// One typed operand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arg {
    /// An unused operand.
    None,
    /// A register, below [`REGS`].
    Reg(u8),
    /// An immediate: a number or a table id.
    Imm(u16),
    /// An index into the routine's constant pool.
    Const(u16),
    /// A context slot.
    Ctx(Ctx),
}

impl Arg {
    /// Its mode, or `None` for an unused operand.
    pub const fn mode(self) -> Option<Mode> {
        match self {
            Arg::None => None,
            Arg::Reg(_) => Some(Mode::Reg),
            Arg::Imm(_) => Some(Mode::Imm),
            Arg::Const(_) => Some(Mode::Const),
            Arg::Ctx(_) => Some(Mode::Ctx),
        }
    }

    const fn raw(self) -> (u8, u16) {
        match self {
            Arg::None => (0, 0),
            Arg::Reg(r) => (Mode::Reg as u8, r as u16),
            Arg::Imm(v) => (Mode::Imm as u8, v),
            Arg::Const(v) => (Mode::Const as u8, v),
            Arg::Ctx(c) => (Mode::Ctx as u8, c as u16),
        }
    }
}

/// An op with typed operands: what [`Instr::encode`] packs and [`Instr::decode`] unpacks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Instr {
    /// The opcode.
    pub op: Opcode,
    /// Operands a, b and c.
    pub args: [Arg; 3],
}

/// Why typed operands do not fit an opcode's slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EncodeError {
    /// Operand `operand` (0 a, 1 b, 2 c) has a mode its slot does not accept,
    /// is missing from a used slot, or is present in an unused one.
    Slot {
        /// Operand position.
        operand: u8,
        /// The slot it had to fit.
        slot: Slot,
    },
    /// A register at or above [`REGS`].
    Register(u8),
}

/// Why eight bytes are not an op.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodeError {
    /// A free or reserved opcode: its 10-bit code.
    Opcode(u16),
    /// Operand `operand`'s mode does not fit its slot, or an unused operand is not zero.
    Slot {
        /// Operand position.
        operand: u8,
        /// The slot it had to fit.
        slot: Slot,
    },
    /// A register at or above [`REGS`].
    Register(u16),
    /// A context slot at or above [`CTX_SLOTS`].
    Context(u16),
}

impl Instr {
    /// An instruction from its opcode and operands.
    pub const fn new(op: Opcode, a: Arg, b: Arg, c: Arg) -> Instr {
        Instr {
            op,
            args: [a, b, c],
        }
    }

    /// Packs the instruction into its 8-byte op, checking every operand against its slot.
    pub fn encode(&self) -> Result<Op, EncodeError> {
        let slots = self.op.info().slots;
        let mut modes = 0u8;
        let mut vals = [0u16; 3];
        for (i, ((&arg, &slot), val)) in self
            .args
            .iter()
            .zip(slots.iter())
            .zip(vals.iter_mut())
            .enumerate()
        {
            let fits = match arg.mode() {
                None => matches!(slot, Slot::None),
                Some(m) => slot.accepts(m),
            };
            if !fits {
                return Err(EncodeError::Slot {
                    operand: i as u8,
                    slot,
                });
            }
            if let Arg::Reg(r) = arg
                && u16::from(r) >= REGS
            {
                return Err(EncodeError::Register(r));
            }
            let (m, v) = arg.raw();
            modes |= m << (2 * i);
            *val = v;
        }
        let [a, b, c] = vals;
        Ok(Op::new(self.op, modes, a, b, c))
    }

    /// Unpacks an op, checking the opcode, the mode bits and every operand against its slot.
    pub fn decode(op: Op) -> Result<Instr, DecodeError> {
        let code = op.code();
        let info = Opcode::row_from_code(code).ok_or(DecodeError::Opcode(code))?;
        let slots = info.slots;
        let vals = [op.a, op.b, op.c];
        let modes = op.modes();
        let mut args = [Arg::None; 3];
        for (i, ((&slot, v), dst)) in slots.iter().zip(vals).zip(args.iter_mut()).enumerate() {
            let mode = Mode::from_bits(modes >> (2 * i));
            let operand = i as u8;
            if matches!(slot, Slot::None) {
                if mode != Mode::Reg || v != 0 {
                    return Err(DecodeError::Slot { operand, slot });
                }
                continue;
            }
            if !slot.accepts(mode) {
                return Err(DecodeError::Slot { operand, slot });
            }
            *dst = match mode {
                Mode::Reg if v < REGS => Arg::Reg(v as u8),
                Mode::Reg => return Err(DecodeError::Register(v)),
                Mode::Imm => Arg::Imm(v),
                Mode::Const => Arg::Const(v),
                Mode::Ctx => match Ctx::from_u16(v) {
                    Some(c) => Arg::Ctx(c),
                    None => return Err(DecodeError::Context(v)),
                },
            };
        }
        Ok(Instr {
            op: info.code,
            args,
        })
    }
}

impl Op {
    /// An op from its opcode, operand modes (6 bits) and operands.
    pub const fn new(op: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
        Op::from_raw(op as u16, modes, a, b, c)
    }

    /// An op from a raw 10-bit code, which need not name an op: for tests of the refusals.
    pub const fn from_raw(code: u16, modes: u8, a: u16, b: u16, c: u16) -> Op {
        Op {
            code_lo: code as u8,
            bits_modes: (modes & 0x3F) | ((code >> 8) as u8 & 3) << 6,
            a,
            b,
            c,
        }
    }

    /// The op's full 10-bit code: the low byte, then the page above it.
    pub const fn code(&self) -> u16 {
        self.code_lo as u16 | (self.page() as u16) << 8
    }

    /// Whether the op is `op`.
    pub const fn is(&self, op: Opcode) -> bool {
        // One 16-bit read and a masked compare: the low byte and the page bits (the top two
        // bits of the second byte), leaving the modes out, as the byte compare did.
        let w = self.code_lo as u16 | (self.bits_modes as u16) << 8;
        let c = op as u16;
        w & 0xC0FF == (c & 0xFF) | (c >> 8) << 14
    }
}

/// Packs a `zone` operand: zone number and position code (0 top, 1 bottom, 2 shuffled in).
pub const fn zone_operand(zone: u8, position: u8) -> u16 {
    zone as u16 | (position as u16) << 8
}

/// Packs a `key` operand: event kind (below 128), `once`, and qualifier row. An internal
/// kind (128 up, D5) has no key slot: it fails a const build and panics at run time.
pub const fn key_operand(kind: u8, once: bool, qualifier: u8) -> u16 {
    assert!(kind < 128, "an internal event kind cannot be a key (D5)");
    kind as u16 | (once as u16) << 7 | (qualifier as u16) << 8
}
