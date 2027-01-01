//! Typed operands and the 8-byte encoding of an op.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and the record `docs/hld/layouts/02-op.toml`: `opcode` u8, `modes` (2 bits per
//! operand, bits 6 and 7 zero), then operands a, b, c as u16.

use super::code::{Mode, Opcode, Slot};
use super::d02_ir_program_filters::Op;

/// Registers a routine may name: the `Resolve` frame's 8 (04-control-stack).
pub const REGS: u16 = 8;

/// Context slots a routine may name.
pub const CTX_SLOTS: u16 = 8;

/// `FOLLOW`'s operand that names the subject of the trigger that is resolving:
/// the object its event's subject became (CR 400.7, 400.7e). A trigger's
/// subject is held in no register or context slot, so this immediate stands for
/// it; no program holds an object as a number this large (slot references stay
/// far below it), and `FOLLOW` refuses any other operand.
pub const FOLLOW_SUBJECT: Arg = Arg::Imm(0xFFFF);

/// `FOLLOW`'s operand that names what the resolving ability's source became in
/// a graveyard (CR 400.7, 400.7e, 713.8c).
pub const FOLLOW_SOURCE_GRAVE: Arg = Arg::Imm(0xFFFE);

/// `FOLLOW`'s operand that names what the resolving ability's source became in
/// exile (CR 400.7, 400.7e, 713.8c).
pub const FOLLOW_SOURCE_EXILE: Arg = Arg::Imm(0xFFFD);

/// The third operand of `ENTER_ATTACKING`, and of `ENTER_BLOCKING` ([`next_attack::NEXT`] alone): the op
/// speaks of what the ops after it put onto the battlefield (CR 508.4, 509.4), and its first operand is not read.
pub mod next_attack {
    /// They attack the target, or block the attacker, as they enter.
    pub const NEXT: u16 = 1;
    /// With no target to attack they attack the first opponent, until their controller chooses.
    pub const ANY: u16 = 2;
    /// Nothing more enters attacking.
    pub const OFF: u16 = 4;
}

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
    #[inline(always)]
    pub const fn from_u16(v: u16) -> Option<Ctx> {
        match v {
            0 => Some(Ctx::Source),
            1 => Some(Ctx::Controller),
            2 => Some(Ctx::Owner),
            3 => Some(Ctx::Active),
            4 => Some(Ctx::EventA),
            5 => Some(Ctx::EventB),
            6 => Some(Ctx::EventN),
            7 => Some(Ctx::X),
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
    /// A free or reserved opcode.
    Opcode(u8),
    /// Bits 6 and 7 of `modes` are not zero.
    ModeHigh(u8),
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

/// What [`Instr::decode`] needs to know of an opcode, worked out from its
/// slots at compile time.
#[derive(Clone, Copy)]
struct Fits {
    /// Bit `m` is set when mode bits `m` fit every slot; none at a free number.
    modes: u64,
    /// Bit `i` is set when operand `i` is unused.
    unused: u8,
    code: Opcode,
}

impl Fits {
    const fn of(code: u8) -> Fits {
        let mut f = Fits {
            modes: 0,
            unused: 0,
            code: Opcode::Ret,
        };
        let Some((op, [a, b, c])) = Opcode::slots_of(code) else {
            return f;
        };
        f.code = op;
        let slots = [(0, a), (1, b), (2, c)];
        let mut rest = slots.as_slice();
        f.modes = u64::MAX;
        while let [(i, slot), tail @ ..] = rest {
            let none = matches!(slot, Slot::None);
            f.unused |= (none as u8) << *i;
            let mut m = 0;
            while m < 64 {
                let mode = Mode::from_bits(m >> (2 * *i));
                if !(slot.accepts(mode) || none && matches!(mode, Mode::Reg)) {
                    f.modes &= !(1 << m);
                }
                m += 1;
            }
            rest = tail;
        }
        f
    }
}

/// [`Fits`] by opcode byte.
static FITS: [Fits; 256] = {
    let mut all = [Fits::of(0); 256];
    let mut rest = all.as_mut_slice();
    let mut code = 0u16;
    while let Some((f, tail)) = rest.split_first_mut() {
        *f = Fits::of(code as u8);
        rest = tail;
        code += 1;
    }
    all
};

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
                None => matches!(slot, Slot::None) || slot.optional(),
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
        Ok(Op {
            opcode: self.op as u8,
            modes,
            a,
            b,
            c,
        })
    }

    /// Unpacks an op, checking the opcode, the mode bits and every operand against its slot.
    ///
    /// The checks of the mode bits are one test of a bit worked out at compile
    /// time ([`FITS`]); an op that fails any check goes through
    /// [`Instr::decode_slots`], which names what is wrong, or reads an operand left out ([`Slot::optional`]).
    #[inline]
    pub fn decode(op: Op) -> Result<Instr, DecodeError> {
        match Instr::decode_fit(op) {
            Some(i) => Ok(i),
            None => Instr::decode_slots(op),
        }
    }

    /// [`Instr::decode`] of an op with nothing wrong, or `None`.
    #[inline]
    fn decode_fit(op: Op) -> Option<Instr> {
        let fits = *FITS.get(usize::from(op.opcode))?;
        if op.modes >= 64 || (fits.modes >> op.modes) & 1 == 0 {
            return None;
        }
        #[inline(always)]
        fn arg(unused: bool, mode_bits: u8, v: u16) -> Option<Arg> {
            if unused {
                return (v == 0).then_some(Arg::None);
            }
            match Mode::from_bits(mode_bits) {
                Mode::Reg => (v < REGS).then_some(Arg::Reg(v as u8)),
                Mode::Imm => Some(Arg::Imm(v)),
                Mode::Const => Some(Arg::Const(v)),
                Mode::Ctx => Ctx::from_u16(v).map(Arg::Ctx),
            }
        }
        let u = fits.unused;
        let m = op.modes;
        Some(Instr {
            op: fits.code,
            args: [
                arg(u & 1 != 0, m, op.a)?,
                arg(u & 2 != 0, m >> 2, op.b)?,
                arg(u & 4 != 0, m >> 4, op.c)?,
            ],
        })
    }

    /// [`Instr::decode`], one operand after the other against its slot.
    #[cold]
    #[inline(never)]
    fn decode_slots(op: Op) -> Result<Instr, DecodeError> {
        let info = Opcode::row_from_u8(op.opcode).ok_or(DecodeError::Opcode(op.opcode))?;
        if op.modes >> 6 != 0 {
            return Err(DecodeError::ModeHigh(op.modes));
        }
        let slots = info.slots;
        let vals = [op.a, op.b, op.c];
        let mut args = [Arg::None; 3];
        for (i, ((&slot, v), dst)) in slots.iter().zip(vals).zip(args.iter_mut()).enumerate() {
            let mode = Mode::from_bits(op.modes >> (2 * i));
            let operand = i as u8;
            if matches!(slot, Slot::None) {
                if mode != Mode::Reg || v != 0 {
                    return Err(DecodeError::Slot { operand, slot });
                }
                continue;
            }
            if slot.optional() && matches!((mode, v), (Mode::Reg, 0)) {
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
    /// An op from its opcode, operand modes and operands.
    pub const fn new(op: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
        Op {
            opcode: op as u8,
            modes,
            a,
            b,
            c,
        }
    }

    /// The op's full code: its opcode byte, widened (page 0).
    pub const fn code(&self) -> u16 {
        self.opcode as u16
    }

    /// Whether the op is `op`.
    pub const fn is(&self, op: Opcode) -> bool {
        self.code() == op as u16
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

#[cfg(test)]
mod tests {
    use super::{Arg, Instr, Op};

    fn left_out(i: &Instr) -> bool {
        let mut at = i.args.iter().zip(i.op.info().slots);
        at.any(|(a, s)| *a == Arg::None && s.optional())
    }

    /// The quick way takes exactly the ops the slot by slot way accepts, with
    /// the same answer: no well-formed op is checked twice but one with an operand left out.
    #[test]
    fn the_quick_way_takes_every_well_formed_op() {
        let vals = [0u16, 1, 7, 8, u16::MAX];
        let mut taken = 0;
        for k in 0..=u16::MAX {
            let [opcode, modes] = k.to_le_bytes();
            for a in vals {
                for b in vals {
                    for c in vals {
                        let op = Op {
                            opcode,
                            modes,
                            a,
                            b,
                            c,
                        };
                        let quick = Instr::decode_fit(op);
                        let slow = Instr::decode_slots(op).ok();
                        assert_eq!(quick, slow.filter(|i| !left_out(i)), "{op:?}");
                        taken += u32::from(quick.is_some());
                    }
                }
            }
        }
        assert_ne!(taken, 0);
    }
}
