//! Which set registers (`s0..s5`) each instruction reads and writes.
//!
//! One source of truth for every pass that tracks set registers (`gx-core::exec::choice::forbidden`,
//! `gx-compile`'s routine checks). Every [`Opcode`] variant is matched without a wildcard in
//! [`SET_KIND`] so adding a new opcode fails to compile until its set-register access is declared
//! here, and the same compile-time loop checks that every op with a [`Slot::Set`] operand is not
//! `SetKind::None`.

use super::{Arg, Instr, OpInfo, Opcode, ROWS, Slot};
use crate::delayed;
use crate::filter::values;
use crate::spell::impulse_bits::window;

/// Number of set registers a `Resolve` frame can hold (`s0..s5`).
const MAX_SETS: u16 = 6;
/// `ADD_EFFECT` `a` bit for a live scope (no locked set register).
const LIVE_SCOPE: u16 = 1 << 12;
/// `ADD_EFFECT` `a` shift for the 1-based locked set register nibble.
const SET_SHIFT: u16 = 8;
/// `DELAY` key bit for an engine routine's held set register (bits 12..14).
const HELD_ENGINE: u16 = 1 << 15;
/// `COLLECT_NEXT` operand bit for splitting extra tokens into `s + 1`.
const COLLECT_SPLIT_EXTRA: u16 = 0x40;
/// `CAST` flag bit for "any number" (uses `s` and `s + 1`).
const CAST_ANY: u16 = 8;

/// Bitmask of set registers (`s0..s5`, bit `i` = `1 << i`) read and written by one instruction.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SetAccess {
    /// Set registers whose prior contents the instruction may read.
    pub reads: u8,
    /// Set registers whose contents the instruction overwrites or modifies.
    pub writes: u8,
}

impl SetAccess {
    /// Touches no set registers.
    pub const NONE: Self = Self {
        reads: 0,
        writes: 0,
    };
}

/// How an opcode names the set registers it reads and writes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SetKind {
    None,
    ReadA,
    ReadB,
    ReadAB,
    WriteA,
    ReadWriteA,
    SetOp,
    CollectNext,
    Cast,
    WriteRegA,
    ReadWriteRegA,
    WriteS0,
    Surveil,
    ChooseRandom,
    Search,
    AddEffect,
    Delay,
    Reflex,
    ImpulseExile,
    CountDistinct,
    ForEachIn,
}

/// Lookup table built from [`ROWS`] with an exhaustive wildcard-free match on [`Opcode`], plus
/// a compile-time check that every op with a [`Slot::Set`] operand is not `SetKind::None`.
const SET_KIND: [SetKind; 256] = {
    use Opcode as O;
    use SetKind as K;
    let mut table = [K::None; 256];
    let mut rest: &[OpInfo] = &ROWS;
    while let [row, tail @ ..] = rest {
        let kind = match row.code {
            O::ForEachIn => K::ForEachIn,
            O::CountSet | O::InSet | O::KeywordsOf => K::ReadB,
            O::FightEach => K::ReadAB,
            O::Hideaway | O::LookArrange | O::DieExile | O::ReturnEndStep => K::ReadA,
            O::SetOp => K::SetOp,
            O::SetAdd | O::MoveSet | O::CopyCard | O::CopyOfCard => K::ReadWriteA,
            O::TakeTop | O::LinkedSet | O::RunWord => K::WriteA,
            O::CollectNext => K::CollectNext,
            O::Cast => K::Cast,
            O::ChooseObj => K::WriteRegA,
            O::ChooseHand => K::ReadWriteRegA,
            O::ChooseObjs | O::Scry | O::Manifest => K::WriteS0,
            O::Surveil => K::Surveil,
            O::ChooseRandom => K::ChooseRandom,
            O::Search => K::Search,
            O::AddEffect => K::AddEffect,
            O::Delay => K::Delay,
            O::Reflex => K::Reflex,
            O::ImpulseExile => K::ImpulseExile,
            O::CountDistinct => K::CountDistinct,
            // Exhaustive list of ops that touch no set register (no wildcard).
            O::Ret
            | O::Return
            | O::Jump
            | O::JumpIf
            | O::JumpIfNot
            | O::Call
            | O::Test
            | O::ForEachObj
            | O::ForEachSeat
            | O::Next
            | O::BatchOpen
            | O::BatchClose
            | O::Load
            | O::EventLoad
            | O::EventStore
            | O::Add
            | O::Sub
            | O::Mul
            | O::Div
            | O::DivUp
            | O::Min
            | O::Max
            | O::Eq
            | O::Ne
            | O::Lt
            | O::Le
            | O::Get
            | O::Count
            | O::CountCounters
            | O::HasSubtype
            | O::NameShares
            | O::NameDiffers
            | O::NamesDistinct
            | O::BasePt
            | O::WasSorceryTiming
            | O::TargetCount
            | O::TargetsAny
            | O::TargetsOnly
            | O::Follow
            | O::GetTally
            | O::Target
            | O::ChooseMay
            | O::ChooseSeat
            | O::ChooseNumber
            | O::ChooseValue
            | O::Mode
            | O::Move
            | O::PutOntoBattlefield
            | O::Destroy
            | O::Sacrifice
            | O::Discard
            | O::Mill
            | O::Exile
            | O::Counter
            | O::Draw
            | O::Shuffle
            | O::Reveal
            | O::LookAt
            | O::CreateToken
            | O::CreateTokenCopy
            | O::CreateEmblem
            | O::CopyStackObject
            | O::Meld
            | O::PutAttached
            | O::Drawn
            | O::CreateTokenCopyTapped
            | O::ChangeTargets
            | O::CreateTokenCopyExcept
            | O::CreateTokenSized
            | O::CopyStackObjectSame
            | O::CopyStackObjectTo
            | O::Tap
            | O::Untap
            | O::PhaseOut
            | O::PhaseAll
            | O::TurnFaceUp
            | O::SetFace
            | O::AttachTo
            | O::Unattach
            | O::ExchangeControl
            | O::Designate
            | O::Undesignate
            | O::PhaseIn
            | O::AddCounters
            | O::RemoveCounters
            | O::MoveCounters
            | O::GainLife
            | O::LoseLife
            | O::SetLife
            | O::ExchangeLife
            | O::PayLife
            | O::DealDamage
            | O::RemoveDamage
            | O::AddMana
            | O::PayCost
            | O::PoolCount
            | O::DealDamageUnpreventable
            | O::Link
            | O::Note
            | O::Flip
            | O::Roll
            | O::Unearth
            | O::Shield
            | O::DealDamageExcess
            | O::Hidden
            | O::AddTurn
            | O::AddStep
            | O::SkipNext
            | O::EndTurn
            | O::EndCombat
            | O::EnterAttacking
            | O::RemoveFromCombat
            | O::LoseGame
            | O::WinGame
            | O::DrawGame
            | O::Restart
            | O::EnterBlocking
            | O::Reselect
            | O::BecomeBlocked
            | O::TargetShare
            | O::CopyValue
            | O::Regenerate
            | O::DestroyNoRegen
            | O::AddCombat
            | O::Fight
            | O::ChooseFromHand
            | O::Foretell
            | O::Plot
            | O::Venture
            | O::GrantRule
            | O::OnceTaken
            | O::OnceMark
            | O::Airbend
            | O::OrderCopies
            | O::MayPlay
            | O::SoleTarget
            | O::CopyStackObjectFor
            | O::Resolved
            | O::AttackNextTurn
            | O::RunShare
            | O::MustChangeTarget
            | O::HideAnswer
            | O::RevealAnswers
            | O::Permit
            | O::CopyStackObjectExcept
            | O::OpenAttraction
            | O::ChooseSticker
            | O::PutSticker
            | O::CountStickers => K::None,
        };
        assert!(
            !row.has(Slot::Set) || !matches!(kind, K::None),
            "Slot::Set opcode missing from gx_prog::op::set_regs"
        );
        if let Some((_, [slot, ..])) = table.split_at_mut_checked(row.code as usize) {
            *slot = kind;
        }
        rest = tail;
    }
    table
};

const fn bit(s: u16) -> u8 {
    if s < MAX_SETS { 1u8 << s } else { 0 }
}

const fn imm(a: Arg) -> Option<u16> {
    match a {
        Arg::Imm(n) => Some(n),
        _ => None,
    }
}

const fn imm_bit(a: Arg) -> u8 {
    match a {
        Arg::Imm(n) => bit(n),
        _ => 0,
    }
}

const fn reg_bit(a: Arg) -> u8 {
    match a {
        Arg::Reg(r) => bit(r as u16),
        _ => 0,
    }
}

fn delay_reads(b: Arg, c: Arg) -> u8 {
    let (Some(f), Some(k)) = (imm(b), imm(c)) else {
        return 0;
    };
    if delayed::is_program(f) {
        if k & delayed::HELD != 0 {
            bit((k >> delayed::HELD_SHIFT) & 7)
        } else {
            0
        }
    } else if k & HELD_ENGINE != 0 {
        bit((k >> 12) & 7)
    } else {
        0
    }
}

/// In `FOR_EACH_IN`'s set operand: each round takes one member at random out of the set (CR 701.24a), so the
/// loop closes with `JUMP` to its head and not with `NEXT`.
pub const RANDOM_ORDER: u16 = 0x8000;

/// Which set registers (`s0..s5`) `ins` may read and write.
///
/// Conservative toward reading when an op's mode depends on a runtime scalar register
/// (`CHOOSE_HAND`, `CHOOSE_RANDOM` with `#0`, `SEARCH`), so callers that prune based on "no other
/// read" fail safely toward keeping all options.
pub fn set_regs(ins: &Instr) -> SetAccess {
    use SetKind as K;
    let [a, b, c] = ins.args;
    let r = |reads| SetAccess { reads, writes: 0 };
    let w = |writes| SetAccess { reads: 0, writes };
    let rw = |reads, writes| SetAccess { reads, writes };
    match SET_KIND.get(ins.op as usize).copied().unwrap_or(K::None) {
        K::None => SetAccess::NONE,
        K::ReadA => r(imm_bit(a)),
        K::ReadB => r(imm_bit(b)),
        K::ForEachIn => match imm(b) {
            Some(s) if s & RANDOM_ORDER != 0 => {
                let m = bit(s & !RANDOM_ORDER);
                rw(m, m)
            }
            _ => r(imm_bit(b)),
        },
        K::ReadAB => r(imm_bit(a) | imm_bit(b)),
        K::WriteA => w(imm_bit(a)),
        K::ReadWriteA => rw(imm_bit(a), imm_bit(a)),
        K::SetOp => match imm(c) {
            Some(0) => w(imm_bit(a)),
            Some(2..=4) => rw(imm_bit(a) | imm_bit(b), imm_bit(a)),
            _ => rw(imm_bit(b), imm_bit(a)),
        },
        K::CollectNext => imm(a).map_or(SetAccess::NONE, |raw| {
            let s = raw & 7;
            w(bit(s)
                | if raw & COLLECT_SPLIT_EXTRA != 0 {
                    bit(s + 1)
                } else {
                    0
                })
        }),
        K::Cast => imm(a).map_or(SetAccess::NONE, |s| {
            let any = imm(b).is_some_and(|fl| fl & CAST_ANY != 0);
            let mask = bit(s) | if any { bit(s + 1) } else { 0 };
            rw(mask, mask)
        }),
        K::WriteRegA => w(reg_bit(a)),
        K::ReadWriteRegA => rw(reg_bit(a), reg_bit(a)),
        K::WriteS0 => w(bit(0)),
        K::Surveil => {
            let extra = imm(c).and_then(|r| (r >> 8).checked_sub(1)).map_or(0, bit);
            w(bit(0) | extra)
        }
        K::ChooseRandom => {
            if b == Arg::Imm(0) {
                rw(reg_bit(a), reg_bit(a))
            } else {
                SetAccess::NONE
            }
        }
        K::Search => rw(bit(1), bit(0)),
        K::AddEffect => r(imm(a)
            .filter(|&x| x & LIVE_SCOPE == 0)
            .and_then(|x| ((x >> SET_SHIFT) & 0xF).checked_sub(1))
            .map_or(0, bit)),
        K::Delay => r(delay_reads(b, c)),
        K::Reflex => r(imm(b).and_then(|s| s.checked_sub(1)).map_or(0, bit)),
        K::ImpulseExile => imm(c).map_or(SetAccess::NONE, |win| {
            let choose = if window::CHOOSE.get(win) != 0 {
                bit(0)
            } else {
                0
            };
            let res = window::RESULT.get(win).checked_sub(1).map_or(0, bit);
            rw(choose | res, res)
        }),
        K::CountDistinct => r(imm(c)
            .and_then(values::read)
            .and_then(|v| v.set)
            .map_or(0, |s| bit(u16::from(s)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(op: Opcode, args: [Arg; 3]) -> Instr {
        Instr { op, args }
    }

    #[test]
    fn set_regs_covers_delay_random_and_impulse() {
        let key_prog = delayed::HELD | (2 << delayed::HELD_SHIFT);
        assert_eq!(
            set_regs(&ins(
                Opcode::Delay,
                [Arg::Imm(0), Arg::Imm(delayed::PROGRAM), Arg::Imm(key_prog)]
            )),
            SetAccess {
                reads: 1 << 2,
                writes: 0
            }
        );
        let key_eng = HELD_ENGINE | (3 << 12);
        assert_eq!(
            set_regs(&ins(
                Opcode::Delay,
                [Arg::Imm(1), Arg::Imm(0), Arg::Imm(key_eng)]
            )),
            SetAccess {
                reads: 1 << 3,
                writes: 0
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::ChooseRandom,
                [Arg::Reg(1), Arg::Imm(0), Arg::Reg(2)]
            )),
            SetAccess {
                reads: 1 << 1,
                writes: 1 << 1
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::ChooseRandom,
                [Arg::Reg(1), Arg::Imm(5), Arg::Reg(2)]
            )),
            SetAccess::NONE
        );
        let win = window::CHOOSE.put(1) | window::RESULT.put(3);
        assert_eq!(
            set_regs(&ins(
                Opcode::ImpulseExile,
                [Arg::Reg(0), Arg::Imm(2), Arg::Imm(win)]
            )),
            SetAccess {
                reads: (1 << 0) | (1 << 2),
                writes: 1 << 2
            }
        );
        assert_eq!(
            set_regs(&ins(Opcode::Reflex, [Arg::Imm(0), Arg::Imm(3), Arg::None])),
            SetAccess {
                reads: 1 << 2,
                writes: 0
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::Surveil,
                [Arg::Reg(0), Arg::Imm(2), Arg::Imm(3 << 8)]
            )),
            SetAccess {
                reads: 0,
                writes: (1 << 0) | (1 << 2)
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::Search,
                [Arg::Reg(3), Arg::Imm(0), Arg::Reg(0)]
            )),
            SetAccess {
                reads: 1 << 1,
                writes: 1 << 0
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::CopyOfCard,
                [Arg::Imm(2), Arg::Imm(1), Arg::Reg(0)]
            )),
            SetAccess {
                reads: 1 << 2,
                writes: 1 << 2
            }
        );
    }

    #[test]
    fn set_regs_covers_collect_effect_and_distinct() {
        assert_eq!(
            set_regs(&ins(
                Opcode::CollectNext,
                [Arg::Imm(1 | COLLECT_SPLIT_EXTRA), Arg::None, Arg::None]
            )),
            SetAccess {
                reads: 0,
                writes: (1 << 1) | (1 << 2)
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::AddEffect,
                [Arg::Imm(2 << SET_SHIFT), Arg::Reg(0), Arg::Imm(0)]
            )),
            SetAccess {
                reads: 1 << 1,
                writes: 0
            }
        );
        assert_eq!(
            set_regs(&ins(
                Opcode::AddEffect,
                [
                    Arg::Imm(LIVE_SCOPE | (2 << SET_SHIFT)),
                    Arg::Reg(0),
                    Arg::Imm(0)
                ]
            )),
            SetAccess::NONE
        );
        let cd = values::over(values::CARD_TYPES, 2);
        assert_eq!(
            set_regs(&ins(
                Opcode::CountDistinct,
                [Arg::Reg(0), Arg::Imm(0), Arg::Imm(cd)]
            )),
            SetAccess {
                reads: 1 << 2,
                writes: 0
            }
        );
    }
}
