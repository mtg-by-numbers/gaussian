//! Op text: a disassembler that writes one line per op and an assembler that
//! parses those lines back. Both run on `core::fmt` and `&str` only, so they
//! allocate nothing and stay in the core crate.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue).
//! A line is `NAME a, b, c` with operands `r3` (register), `#12` (immediate),
//! `k4` (constant) and `ctx.self` (context slot); unused operands are left out.
//! Blank lines and text after `;` are ignored by the assembler.

use core::fmt;

use super::code::Opcode;
use super::d02_ir_program_filters::Op;
use super::enc::{Arg, CTX_SLOTS, Ctx, DecodeError, EncodeError, Instr};

impl fmt::Display for Arg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Arg::None => Ok(()),
            Arg::Reg(r) => write!(f, "r{r}"),
            Arg::Imm(v) => write!(f, "#{v}"),
            Arg::Const(v) => write!(f, "k{v}"),
            Arg::Ctx(c) => write!(f, "ctx.{}", c.name()),
        }
    }
}

impl fmt::Display for Instr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.op.name())?;
        for (i, arg) in self
            .args
            .iter()
            .filter(|a| !matches!(a, Arg::None))
            .enumerate()
        {
            f.write_str(if i == 0 { " " } else { ", " })?;
            fmt::Display::fmt(arg, f)?;
        }
        Ok(())
    }
}

/// A code written as 02 writes it: `0xA0` on page 0, `0x1A0` on page 1 (low byte, then page).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CodeText(pub u16);

impl fmt::Display for CodeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#04X}", self.0)
    }
}

/// Why a routine could not be written as text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DisError {
    /// The op at `pc` does not decode.
    Decode {
        /// Op index.
        pc: usize,
        /// The reason.
        err: DecodeError,
    },
    /// The writer failed.
    Write,
}

/// Writes one line per op, each ending in `\n`; returns the op count.
pub fn disassemble<W: fmt::Write>(ops: &[Op], w: &mut W) -> Result<usize, DisError> {
    for (pc, &op) in ops.iter().enumerate() {
        let instr = Instr::decode(op).map_err(|err| DisError::Decode { pc, err })?;
        writeln!(w, "{instr}").map_err(|_| DisError::Write)?;
    }
    Ok(ops.len())
}

/// What is wrong with one line of op text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AsmErrorKind {
    /// The first word names no op.
    UnknownOp,
    /// Operand `n` is not `rN`, `#N`, `kN` or `ctx.NAME`.
    BadOperand(u8),
    /// More than three operands.
    TooManyOperands,
    /// The operands do not fit the op's slots.
    Encode(EncodeError),
    /// The output buffer is full.
    Full,
    /// The line holds no op.
    Empty,
}

/// An assembler error and the 1-based line it is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AsmError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong.
    pub kind: AsmErrorKind,
}

fn parse_arg(s: &str) -> Option<Arg> {
    if let Some(name) = s.strip_prefix("ctx.") {
        return (0..CTX_SLOTS)
            .filter_map(Ctx::from_u16)
            .find(|c| c.name() == name)
            .map(Arg::Ctx);
    }
    let (tag, num) = s.split_at_checked(1)?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: u16 = num.parse().ok()?;
    match tag {
        "r" => u8::try_from(v).ok().map(Arg::Reg),
        "#" => Some(Arg::Imm(v)),
        "k" => Some(Arg::Const(v)),
        // A set register (02 "Set registers"): an immediate below 6.
        "s" if v < 6 => Some(Arg::Imm(v)),
        _ => None,
    }
}

/// Parses one line of op text into an instruction; the line holds exactly one op.
pub fn parse_line(line: &str) -> Result<Instr, AsmErrorKind> {
    let text = line.split(';').next().unwrap_or("").trim();
    if text.is_empty() {
        return Err(AsmErrorKind::Empty);
    }
    let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let op = Opcode::from_name(name).ok_or(AsmErrorKind::UnknownOp)?;
    let mut args = [Arg::None; 3];
    let rest = rest.trim();
    if !rest.is_empty() {
        let mut parts = rest.split(',');
        for (i, (dst, part)) in args.iter_mut().zip(&mut parts).enumerate() {
            *dst = parse_arg(part.trim()).ok_or(AsmErrorKind::BadOperand(i as u8))?;
        }
        if parts.next().is_some() {
            return Err(AsmErrorKind::TooManyOperands);
        }
    }
    let instr = Instr { op, args };
    instr.encode().map_err(AsmErrorKind::Encode)?;
    Ok(instr)
}

/// Assembles op text into `out`, one op per non-blank line; returns the op count.
pub fn assemble(text: &str, out: &mut [Op]) -> Result<usize, AsmError> {
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        let at = |kind| AsmError { line: i + 1, kind };
        let instr = match parse_line(line) {
            Ok(instr) => instr,
            Err(AsmErrorKind::Empty) => continue,
            Err(kind) => return Err(at(kind)),
        };
        let op = instr.encode().map_err(|e| at(AsmErrorKind::Encode(e)))?;
        *out.get_mut(n).ok_or(at(AsmErrorKind::Full))? = op;
        n += 1;
    }
    Ok(n)
}
