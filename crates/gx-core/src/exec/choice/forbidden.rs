//! `gx-core::exec::choice::forbidden`: what an instruction can't do is no choice (CR 608.2d, 614.17b).
//!
//! An instruction that sacrifices, discards or exiles what a player picks names the move only after the pick, so the
//! op that asks reads on from its own place to the move of the picks, by a `MOVE_SET` of their register or by a loop
//! over it: [`leave_out`] takes the objects that can't make that move off the pick list, the same test
//! ([`object::leave_out_forbidden`]) that devour's list and each cost ask. "You may sacrifice this" and "you may exile it" are a yes or no
//! (`CHOOSE_MAY`) with the move below it: [`only_a_forbidden_move`] says that a yes could do nothing.
//!
//! One of each of two kinds given up at once is not read ahead: which one may be picked for the first kind depends on
//! what is there of the second, so its routine narrows each set itself, by `SET_OP` with `set_op::GIVES` ([`sift`]),
//! right before the pick from it, and [`leave_out`] leaves such a pick alone. Both ask [`object::cant_move`].
//!
//! Cost: one load for each such choice in a program without a card that forbids a move (`Program::has_cant_move`),
//! and, for a pick the compiler marked as a battlefield put (or a "may" whose body is one), one face read for each
//! card: only an Aura card, or a program with a card that keeps one out, is asked further (CR 303.4g).

use gx_prog::enter::DESIGNATE_EXPLOITED;
use gx_prog::op::{
    Arg, Ctx as Slot, FOLLOW_SOURCE_EXILE, FOLLOW_SOURCE_GRAVE, FOLLOW_SUBJECT, Instr, OpGroup,
    Opcode, choose_hand, choose_objs, search_look,
};
use gx_state::event::EventKind;
use gx_state::event::emit::set_tail;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::Cause;
use gx_view::derive::ViewId;

use super::super::effect::{LIVE_SCOPE, SET_SHIFT};
use super::super::sets::{cast_flag, set_op};
use super::super::{Exec, Onto, Regs};
use super::library::{posed_filter, posed_instr};
use crate::control::choose::object;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};

/// Takes the objects that can't make the move off the pick list of the choice at `frame`: a move of set register
/// `reg` that follows at `pc` in the routine of `f` ([`leave_out_move`]), or a battlefield put that the compiler marked
/// as one instruction with the pick at `last` (`choose_hand::ENTER`, `choose_objs::ENTER`, `search_look::ENTER`;
/// CR 608.2d, 101.2, 614.17). A pick without that mark stays whole for a put: "choose ... then put" may still pick a
/// card that can't enter (CR 608.2c).
pub(super) fn leave_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    (last, pc): (u16, u16),
    reg: u8,
    regs: &Regs,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if prog.has_cant_move() {
        leave_out_move(cx, f, frame, pc, reg)?;
    }
    leave_out_enter(cx, f, frame, (last, pc), regs)?;
    leave_out_counters(cx, f, frame, pc, reg)
}

/// [`leave_out`] for a sacrifice, a discard or an exile, when `Program::has_cant_move` holds: the `MOVE_SET` of set
/// register `reg`, or the loop over it that moves each one, that follows at `pc`. Before it only ops may stand that
/// change nothing ([`reads_on`]). After any other op the list stays whole: "choose a creature, put a counter on it, then
/// sacrifice it" is a legal pick for the counter alone. After the move the register holds what moved, so nothing there
/// reads the pick.
fn leave_out_move<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    pc: u16,
    reg: u8,
) -> Result<(), StepError> {
    if sifted(cx, f, pc, reg) {
        return Ok(());
    }
    if let Some(all) = joined(cx, f, pc, reg) {
        if let Some(cause) = moved_later(cx, f, pc, all) {
            object::leave_out_forbidden(cx, frame, cause)?;
        }
        return Ok(());
    }
    // The loop register that holds each pick in turn.
    let mut each = None;
    for at in pc.. {
        let Some(ins) = posed_instr(cx, f, at) else {
            break;
        };
        let moves = match ins.op {
            Opcode::MoveSet => Exec::imm(ins.args[0]) == u16::from(reg),
            Opcode::Move => each == Some(ins.args[0]),
            _ => false,
        };
        if moves {
            if let Some(cause) = cause(&ins) {
                object::leave_out_forbidden(cx, frame, cause)?;
            }
            break;
        }
        if ins.op == Opcode::ForEachIn && Exec::imm(ins.args[1]) == u16::from(reg) {
            each = Some(ins.args[0]);
        }
        if !reads_on(&ins) && !gx_state::mutant::on("pick-reads-past-an-effect") {
            break;
        }
    }
    Ok(())
}

/// Whether the op before the pick into `reg`, whose next op is at `pc`, took out of `reg` what can't be sacrificed.
fn sifted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> bool {
    pc.checked_sub(2)
        .and_then(|at| posed_instr(cx, f, at))
        .is_some_and(|i| {
            i.op == Opcode::SetOp
                && Exec::imm(i.args[0]) == u16::from(reg)
                && Exec::imm(i.args[2]) == set_op::GIVES
        })
}

/// Takes the objects that can't be sacrificed out of set register `reg` of frame `f` (`set_op::GIVES`;
/// CR 608.2d, 614.17b).
#[cold]
#[inline(never)]
pub(super) fn sift<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    reg: u8,
) -> Result<Flow, StepError> {
    // Engine point (CR 614.17b): wrong, what can't be sacrificed is offered, and spares another when it is picked.
    if gx_state::mutant::on("barred-given-up") || cx.pull(ViewId::Chars).is_err() {
        return Ok(Flow::Continue);
    }
    let len = cx.g.regions().slots.len() / 8;
    let held = usize::from(f.at) + FrameResolve::SIZE + set_tail::SETS + usize::from(reg) * len;
    for w in (0..len).step_by(8) {
        let word = cx.read(held + w, 8);
        let (mut left, mut kept) = (word, word);
        while left != 0 {
            let bit = left.isolate_lowest_one();
            left ^= bit;
            if object::cant_move(cx, Cause::Sacrifice, 8 * w + bit.trailing_zeros() as usize) {
                kept ^= bit;
            }
        }
        if kept != word {
            cx.set(held + w, 8, kept)?;
        }
    }
    Ok(Flow::Continue)
}

/// Whether `ins`, between a pick and its move, changes nothing in the game and goes on to the next op: it writes a
/// scalar register ("its toughness", "if it was a snow land"), walks a set or opens the batch of the move. The mark
/// of exploit is part of the sacrifice it stands beside (CR 702.110a): nothing is exploited that isn't sacrificed.
fn reads_on(ins: &Instr) -> bool {
    // Engine points (CR 614.17b): a pick whose instruction marks, tests or measures it first is not followed to its move.
    let stops = match ins.op {
        Opcode::Designate => gx_state::mutant::on("exploit-offers-a-barred-sacrifice"),
        Opcode::Test => gx_state::mutant::on("tested-pick-offers-a-barred-sacrifice"),
        Opcode::Max => gx_state::mutant::on("measured-pick-offers-a-barred-sacrifice"),
        _ => false,
    };
    if stops {
        return false;
    }
    let info = ins.op.info();
    match ins.op {
        Opcode::Designate => Exec::imm(ins.args[1]) == u16::from(DESIGNATE_EXPLOITED),
        Opcode::Ret
        | Opcode::Return
        | Opcode::Jump
        | Opcode::JumpIf
        | Opcode::JumpIfNot
        | Opcode::Call
        | Opcode::SetOp
        | Opcode::SetAdd => false,
        _ => {
            quiet(ins)
                && matches!(
                    info.group,
                    OpGroup::Control | OpGroup::Register | OpGroup::Query
                )
        }
    }
}

/// Whether `ins` writes nothing but registers.
fn quiet(ins: &Instr) -> bool {
    ins.op.info().emits & !EventKind::FrameSet.mask() == 0
}

/// What one op does to set register `all` during [`set_use_later`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SetStep {
    /// Routine ends, `all` is overwritten, or another game-changing op consumes `all`.
    Stop,
    /// `MOVE_SET` of `all`: its cause is the set's next use.
    MoveSet,
    /// `FOR_EACH_IN` over `all`: inspect the loop body.
    ForEachIn,
    /// Does not end the routine, overwrite `all`, or perform a game-changing act on `all`.
    Pass,
}

/// The locked set register an `ADD_EFFECT` reads, if any (`exec::effect::guard::set_reg`).
fn add_effect_set(ins: &Instr) -> Option<u16> {
    let a = Exec::imm(ins.args[0]);
    if a & LIVE_SCOPE != 0 {
        return None;
    }
    ((a >> SET_SHIFT) & 0xF).checked_sub(1)
}

/// Whether `ins` overwrites or non-quietly consumes set register `all` (stopping [`set_use_later`]).
fn stops_set_scan(ins: &Instr, all: u16) -> bool {
    let s0 = || Exec::imm(ins.args[0]) == all;
    match ins.op {
        Opcode::SetOp if s0() => !matches!(
            Exec::imm(ins.args[2]),
            set_op::UNION | set_op::DIFFERENCE | set_op::INTERSECTION
        ),
        Opcode::ChooseObj | Opcode::ChooseHand => {
            u8::try_from(all).is_ok_and(|r| ins.args[0] == Arg::Reg(r))
        }
        Opcode::ChooseObjs | Opcode::Search | Opcode::Scry | Opcode::Surveil | Opcode::Manifest => {
            all == 0
        }
        Opcode::TakeTop
        | Opcode::CollectNext
        | Opcode::LinkedSet
        | Opcode::RunWord
        | Opcode::CopyCard
        | Opcode::CopyOfCard
        | Opcode::Hideaway
        | Opcode::LookArrange
        | Opcode::DieExile
        | Opcode::ReturnEndStep => s0(),
        Opcode::Cast => {
            s0() || (Exec::imm(ins.args[1]) & cast_flag::ANY != 0
                && Exec::imm(ins.args[0]).checked_add(1) == Some(all))
        }
        Opcode::FightEach => s0() || Exec::imm(ins.args[1]) == all,
        Opcode::AddEffect => add_effect_set(ins) == Some(all),
        _ => false,
    }
}

/// Classifies how `ins` interacts with set register `all` during [`set_use_later`].
/// Every `Opcode` variant is audited in the compile-time exhaustive check below so a new op
/// cannot be forgotten silently.
fn set_step(ins: &Instr, all: u16) -> SetStep {
    match ins.op {
        // Engine point (CR 101.4, 608.2c): wrong, scanning past `RET` matches a later branch's sacrifice.
        Opcode::Ret if !gx_state::mutant::on("set-use-reads-past-ret") => SetStep::Stop,
        Opcode::Return => SetStep::Stop,
        Opcode::MoveSet if Exec::imm(ins.args[0]) == all => SetStep::MoveSet,
        Opcode::ForEachIn if Exec::imm(ins.args[1]) == all => SetStep::ForEachIn,
        _ if stops_set_scan(ins, all) => SetStep::Stop,
        _ => SetStep::Pass,
    }
}

// Compile-time exhaustive audit of every `Opcode` variant against `set_step`: adding a new
// opcode fails to compile until it is classified here, and any op with a `Slot::Set` operand
// must be in the explicit set-handling arms rather than the non-set `Pass` arm.
const _: () = {
    use gx_prog::op::{OpInfo, Slot as OpSlot};
    let mut rest: &[OpInfo] = &gx_prog::op::ROWS;
    while let [row, tail @ ..] = rest {
        let handles_set = match row.code {
            // Routine exits.
            Opcode::Ret | Opcode::Return => false,
            // Recognized uses / overwrites / non-quiet consumers of a set register (`set_step`).
            Opcode::MoveSet
            | Opcode::ForEachIn
            | Opcode::SetOp
            | Opcode::ChooseObj
            | Opcode::ChooseHand
            | Opcode::ChooseObjs
            | Opcode::Search
            | Opcode::Scry
            | Opcode::Surveil
            | Opcode::Manifest
            | Opcode::TakeTop
            | Opcode::CollectNext
            | Opcode::LinkedSet
            | Opcode::RunWord
            | Opcode::CopyCard
            | Opcode::CopyOfCard
            | Opcode::Hideaway
            | Opcode::LookArrange
            | Opcode::DieExile
            | Opcode::ReturnEndStep
            | Opcode::Cast
            | Opcode::FightEach
            | Opcode::AddEffect => true,
            // Quiet readers / in-place updaters of a set register (intentionally `SetStep::Pass`).
            Opcode::SetAdd | Opcode::CountSet | Opcode::InSet | Opcode::KeywordsOf => true,
            // Ops that neither exit the routine nor touch any set register.
            Opcode::Jump
            | Opcode::JumpIf
            | Opcode::JumpIfNot
            | Opcode::Call
            | Opcode::Test
            | Opcode::ForEachObj
            | Opcode::ForEachSeat
            | Opcode::Next
            | Opcode::BatchOpen
            | Opcode::BatchClose
            | Opcode::Load
            | Opcode::EventLoad
            | Opcode::EventStore
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::DivUp
            | Opcode::Min
            | Opcode::Max
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Lt
            | Opcode::Le
            | Opcode::Get
            | Opcode::Count
            | Opcode::CountCounters
            | Opcode::HasSubtype
            | Opcode::NameShares
            | Opcode::NameDiffers
            | Opcode::NamesDistinct
            | Opcode::BasePt
            | Opcode::WasSorceryTiming
            | Opcode::TargetCount
            | Opcode::TargetsAny
            | Opcode::TargetsOnly
            | Opcode::Follow
            | Opcode::GetTally
            | Opcode::CountDistinct
            | Opcode::Target
            | Opcode::ChooseMay
            | Opcode::ChooseSeat
            | Opcode::ChooseNumber
            | Opcode::ChooseValue
            | Opcode::ChooseRandom
            | Opcode::Mode
            | Opcode::Move
            | Opcode::PutOntoBattlefield
            | Opcode::Destroy
            | Opcode::Sacrifice
            | Opcode::Discard
            | Opcode::Mill
            | Opcode::Exile
            | Opcode::Counter
            | Opcode::Draw
            | Opcode::Shuffle
            | Opcode::Reveal
            | Opcode::LookAt
            | Opcode::CreateToken
            | Opcode::CreateTokenCopy
            | Opcode::CreateEmblem
            | Opcode::CopyStackObject
            | Opcode::Meld
            | Opcode::PutAttached
            | Opcode::Drawn
            | Opcode::CreateTokenCopyTapped
            | Opcode::ChangeTargets
            | Opcode::CreateTokenCopyExcept
            | Opcode::CreateTokenSized
            | Opcode::CopyStackObjectSame
            | Opcode::CopyStackObjectTo
            | Opcode::Tap
            | Opcode::Untap
            | Opcode::PhaseOut
            | Opcode::PhaseAll
            | Opcode::TurnFaceUp
            | Opcode::SetFace
            | Opcode::AttachTo
            | Opcode::Unattach
            | Opcode::ExchangeControl
            | Opcode::Designate
            | Opcode::Undesignate
            | Opcode::PhaseIn
            | Opcode::AddCounters
            | Opcode::RemoveCounters
            | Opcode::MoveCounters
            | Opcode::GainLife
            | Opcode::LoseLife
            | Opcode::SetLife
            | Opcode::ExchangeLife
            | Opcode::PayLife
            | Opcode::DealDamage
            | Opcode::RemoveDamage
            | Opcode::AddMana
            | Opcode::PayCost
            | Opcode::PoolCount
            | Opcode::DealDamageUnpreventable
            | Opcode::Delay
            | Opcode::Reflex
            | Opcode::Link
            | Opcode::Note
            | Opcode::Flip
            | Opcode::Roll
            | Opcode::Unearth
            | Opcode::Shield
            | Opcode::DealDamageExcess
            | Opcode::Hidden
            | Opcode::AddTurn
            | Opcode::AddStep
            | Opcode::SkipNext
            | Opcode::EndTurn
            | Opcode::EndCombat
            | Opcode::EnterAttacking
            | Opcode::RemoveFromCombat
            | Opcode::LoseGame
            | Opcode::WinGame
            | Opcode::DrawGame
            | Opcode::Restart
            | Opcode::EnterBlocking
            | Opcode::Reselect
            | Opcode::BecomeBlocked
            | Opcode::TargetShare
            | Opcode::CopyValue
            | Opcode::Regenerate
            | Opcode::DestroyNoRegen
            | Opcode::ImpulseExile
            | Opcode::AddCombat
            | Opcode::Fight
            | Opcode::ChooseFromHand
            | Opcode::Foretell
            | Opcode::Plot
            | Opcode::Venture
            | Opcode::GrantRule
            | Opcode::OnceTaken
            | Opcode::OnceMark
            | Opcode::Airbend
            | Opcode::OrderCopies
            | Opcode::MayPlay
            | Opcode::SoleTarget
            | Opcode::CopyStackObjectFor
            | Opcode::Resolved
            | Opcode::AttackNextTurn
            | Opcode::RunShare
            | Opcode::MustChangeTarget
            | Opcode::HideAnswer
            | Opcode::RevealAnswers
            | Opcode::Permit
            | Opcode::CopyStackObjectExcept
            | Opcode::OpenAttraction
            | Opcode::ChooseSticker
            | Opcode::PutSticker
            | Opcode::CountStickers => false,
        };
        assert!(
            !row.has(OpSlot::Set) || handles_set,
            "Slot::Set opcode must be classified in set_step"
        );
        rest = tail;
    }
};

/// The set register that the op at `pc` adds the picks in set register `reg` to: each player picks in turn, and what
/// all of them picked goes at once (CR 101.4).
fn joined<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> Option<u16> {
    // Engine point (CR 614.17b): the picks that join a set are not followed to its move.
    if gx_state::mutant::on("joined-picks-unread") {
        return None;
    }
    let i = posed_instr(cx, f, pc).filter(|i| i.op == Opcode::SetOp)?;
    let [all, own, how] = i.args.map(Exec::imm);
    (own == u16::from(reg) && how == set_op::UNION).then_some(all)
}

/// Whether what set register `reg` of the `Resolve` frame `f` holds, or what is being picked for it, is sacrificed
/// (CR 701.21a) or tapped by its own controller as an offer (CR 118.3, 118.12, 701.26a) later in its routine before
/// being overwritten or used another way.
pub(crate) fn own_pick_later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    reg: u8,
) -> bool {
    let all = joined(cx, f, f.pc, reg).unwrap_or(reg.into());
    matches!(
        set_use_later(cx, f, f.pc, all),
        Some(SetUse::Move(Cause::Sacrifice) | SetUse::TapOwn)
    )
}

/// The first game-changing use of set register `all` along the current path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SetUse {
    Move(Cause),
    TapOwn,
}

/// The cause of the move that everything in set register `all` makes later: the `MOVE_SET` of it, or the loop over it
/// that moves each one, whichever reads it first. A loop over it that changes nothing is passed; a return or an
/// overwrite of `all` ends the search so an unrelated earlier set is never matched to a later use of the register.
fn moved_later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    all: u16,
) -> Option<Cause> {
    match set_use_later(cx, f, pc, all) {
        Some(SetUse::Move(c)) => Some(c),
        _ => None,
    }
}

/// What a `ForEachIn` loop at `at` does to each member of its set: `Some(Some(u))` for a direct
/// move or controller tap, `Some(None)` when the loop is quiet and scanning may continue, or `None`
/// when the loop has another effect and scanning must stop.
fn loop_use<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: u16,
    ins: &Instr,
) -> Option<Option<SetUse>> {
    let next = posed_instr(cx, f, at.checked_add(1)?)?;
    if next.op == Opcode::Move && next.args[0] == ins.args[0] {
        return cause(&next).map(|c| Some(SetUse::Move(c)));
    }
    if next.op == Opcode::Tap
        && next.args[0] == ins.args[0]
        && next.args[1] == Arg::Imm(gx_prog::op::TAPPED_BY_ITS_CONTROLLER)
    {
        return Some(Some(SetUse::TapOwn));
    }
    // A loop that only looks at each, or takes some out, comes before the act.
    for q in at.checked_add(1)?..Exec::imm(ins.args[2]) {
        if !quiet(&posed_instr(cx, f, q)?) {
            return None;
        }
    }
    Some(None)
}

/// Finds the first [`SetUse`] of set register `all` from `pc`, stopping at `Ret`/`Return`, an overwrite or
/// non-quiet consumer of `all`, or any non-quiet loop over `all`.
fn set_use_later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    all: u16,
) -> Option<SetUse> {
    for at in pc.. {
        let ins = posed_instr(cx, f, at)?;
        match set_step(&ins, all) {
            SetStep::Stop => return None,
            SetStep::MoveSet => return cause(&ins).map(SetUse::Move),
            SetStep::ForEachIn => {
                if let Some(u) = loop_use(cx, f, at, &ins)? {
                    return Some(u);
                }
            }
            SetStep::Pass => {}
        }
    }
    None
}

/// Whether the pick op at `last` is marked by the compiler as a single-instruction battlefield put
/// (`Some(keep_if_empty)`), or `None` for any unmarked pick (CR 608.2c, 608.2d).
fn enter_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    regs: &Regs,
) -> Option<bool> {
    let ins = posed_instr(cx, f, last)?;
    let reg_val = |a: Arg| match a {
        Arg::Reg(r) => regs.r.get(usize::from(r)).copied(),
        _ => None,
    };
    // Engine point (CR 608.2c, 101.3, 609.3): wrong, unmarked separate-instruction picks are
    // narrowed as though choosing and putting were one instruction.
    let all = gx_state::mutant::on("unmarked-pick-narrowed");
    match ins.op {
        Opcode::ChooseHand => (all || choose_hand::enters(reg_val(ins.args[2])?)).then_some(false),
        Opcode::ChooseObjs => (all || choose_objs::enters(reg_val(ins.args[2])?)).then_some(false),
        Opcode::Search => {
            let counts = reg_val(ins.args[0])?;
            (all || counts & search_look::ENTER != 0)
                .then_some(counts & search_look::KEEP_IF_EMPTY != 0)
        }
        _ => None,
    }
}

/// Resolves the seat operand of a `PUT_ONTO_BATTLEFIELD` / `PUT_ATTACHED` op in `f`.
fn resolve_put_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: Arg,
    regs: &Regs,
) -> u8 {
    let ctl = cx.read(
        usize::from(f.at) + core::mem::offset_of!(FrameResolve, ctl),
        1,
    ) as u8;
    let seats = cx.seats();
    match seat {
        Arg::Reg(r) => regs
            .r
            .get(usize::from(r))
            .copied()
            .filter(|&s| (s as usize) < seats)
            .map_or(ctl, |s| s as u8),
        Arg::Imm(s) if usize::from(s) < seats => s as u8,
        Arg::Ctx(Slot::Active) => cx.g.regions().turn_plan.active,
        Arg::Ctx(Slot::Owner) => source_slot(cx, f)
            .and_then(|si| cx.g.regions().slots.get(si))
            .map_or(ctl, |sl| sl.owner()),
        _ => ctl,
    }
}

/// Narrowing for a compiler-marked single-instruction battlefield pick: a card that can't enter
/// (CR 608.2d, 101.2, 614.17) and an Aura with no host there (CR 303.4g, 303.4i) are no choice.
fn leave_out_enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    (last, pc): (u16, u16),
    regs: &Regs,
) -> Result<(), StepError> {
    let Some(keep_if_empty) = enter_mark(cx, f, last, regs) else {
        return Ok(());
    };
    let Some((at, put, (seat_arg, flags))) = (pc..)
        .map_while(|at| Some((at, posed_instr(cx, f, at)?)))
        .find_map(|(at, ins)| Some((at, ins, crate::exec::library::put_enter_spec(&ins)?)))
    else {
        return Ok(());
    };
    let seat = resolve_put_seat(cx, f, seat_arg, regs);
    let onto = match put.op {
        Opcode::PutAttached => host_of(cx, f, (pc, at), put.args[2], regs),
        _ => Onto::Any,
    };
    object::leave_out_cant_enter(cx, frame, seat, flags, (keep_if_empty, onto))
}

/// The host operand of the `PUT_ATTACHED` at `at`, as the pick before `pc` can read it: the source, or a
/// register that no op from `pc` to the put writes.
fn host_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (pc, at): (u16, u16),
    host: Arg,
    regs: &Regs,
) -> Onto {
    match host {
        Arg::Ctx(Slot::Source) => {
            let at = usize::from(f.at) + core::mem::offset_of!(FrameResolve, obj);
            let o = ObjRef::from_u32(cx.read(at, 4) as u32);
            let slots = cx.g.regions().slots;
            let source = resolve(slots, o).and_then(|si| slots.get(usize::from(si)));
            Onto::Host(source.map(|s| s.stack_source))
        }
        Arg::Reg(r)
            if !(pc..at)
                .filter_map(|q| posed_instr(cx, f, q))
                .any(|i| i.args[0] == host) =>
        {
            Onto::Host(regs.r.get(usize::from(r)).copied())
        }
        _ => Onto::Unknown,
    }
}

/// Narrowing for a pick whose picked objects only receive counters (`ADD_COUNTERS`), directly or
/// through a joined simultaneous set (`together::gather`, CR 608.2d, 101.2, 614.17b). Any other
/// later instruction that uses the chosen set or object in any branch keeps all candidates on offer.
fn leave_out_counters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    pc: u16,
    reg: u8,
) -> Result<(), StepError> {
    cx.pull(ViewId::ReplIndex)?;
    if !gx_view::repl_index::read(&*cx.d)
        .map_err(|_| StepError::Derive)?
        .has_cant(EventKind::AddCounters)
    {
        return Ok(());
    }
    if let Some(id) = counters_only_kind(cx, f, pc, reg) {
        object::leave_out_cant_counters(cx, frame, id)?;
    }
    Ok(())
}

/// Returns `Some(counter_id)` iff every later use of set register `reg` (and any set it joins via
/// `SET_OP UNION` or scalar register loaded from it via `FOR_EACH_IN`) across the rest of `f`
/// solely puts fixed `counter_id` counters via `ADD_COUNTERS` (CR 608.2c, 608.2d, 614.17b).
fn counters_only_kind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> Option<u8> {
    let mut state = CounterScan {
        sets: 1u8.checked_shl(u32::from(reg))?,
        obj_regs: 0,
        found: None,
        cleared_at: None,
        counted: false,
    };
    // Engine point (CR 118.3, 701.68b): wrong, what a blight's later words read of the creature puts
    // the creatures that can't have the counters back on offer.
    let on_past = gx_state::mutant::on("counted-pick-scans-past-its-counters");
    for at in pc.. {
        let Some(ins) = posed_instr(cx, f, at) else {
            break;
        };
        // CR 118.3, 701.68a, 701.68b: a pick counted before counters go on it is paid by those
        // counters, so they alone say who may be picked, whatever reads the pick after them.
        if state.counted && state.found.is_some() && ins.op == Opcode::BatchClose && !on_past {
            break;
        }
        let next = posed_instr(cx, f, at + 1);
        if !state.step(&ins, next, at) {
            return None;
        }
    }
    state.found
}

struct CounterScan {
    sets: u8,
    obj_regs: u64,
    found: Option<u8>,
    cleared_at: Option<u16>,
    /// Whether the pick was counted before any counter went on it (`routine::pay_chosen`).
    counted: bool,
}

/// Target pc of a backward jump (`target <= at`), if `ins` is one.
fn backward_jump_target(ins: &Instr, at: u16) -> Option<u16> {
    let target = match ins.op {
        Opcode::Jump | Opcode::Next => Exec::imm(ins.args[0]),
        Opcode::JumpIf | Opcode::JumpIfNot => Exec::imm(ins.args[1]),
        _ => return None,
    };
    (target <= at).then_some(target)
}

impl CounterScan {
    fn has_set(&self, s: u16) -> bool {
        self.sets & 1u8.checked_shl(u32::from(s)).unwrap_or(0) != 0
    }

    fn has_obj(&self, r: u8) -> bool {
        self.obj_regs & 1u64.checked_shl(u32::from(r)).unwrap_or(0) != 0
    }

    fn drop_set(&mut self, s: u16, at: u16) {
        if self.has_set(s) {
            self.sets &= !1u8.checked_shl(u32::from(s)).unwrap_or(0);
            if self.cleared_at.is_none() {
                self.cleared_at = Some(at);
            }
        }
    }

    fn clear_dst(&mut self, ins: &Instr) {
        if ins.op.info().slots[0] == gx_prog::op::Slot::Dst
            && let Arg::Reg(dst) = ins.args[0]
        {
            self.obj_regs &= !1u64.checked_shl(u32::from(dst)).unwrap_or(0);
        }
    }

    fn step(&mut self, ins: &Instr, next: Option<Instr>, at: u16) -> bool {
        use gx_prog::op::Slot as OpSlot;
        // If code jumps back to or before a cleared set, the set could come alive again: offer all.
        if let Some(cleared) = self.cleared_at
            && backward_jump_target(ins, at).is_some_and(|dst| dst <= cleared)
        {
            return false;
        }
        if self.sets == 0 && self.obj_regs == 0 {
            return true;
        }
        match ins.op {
            Opcode::SetOp => return self.step_set_op(ins, at),
            Opcode::ForEachIn => return self.step_for_each_in(ins),
            Opcode::CountSet => {
                if let [_, Arg::Imm(s), _] = ins.args {
                    self.counted |= self.has_set(s) && self.found.is_none();
                }
                self.clear_dst(ins);
                return true;
            }
            _ => {}
        }
        // Engine point (CR 608.2c, 608.2d, 614.17b): wrong, ignores non-counter uses of the
        // picked set or object and prunes candidates even when another effect uses them.
        let ignore_other = gx_state::mutant::on("counters-scan-ignores-other-uses");
        let access = gx_prog::op::set_regs(ins);
        if !ignore_other && access.reads & self.sets != 0 {
            return false;
        }
        let slots = ins.op.info().slots;
        let uses_obj = slots
            .iter()
            .zip(ins.args)
            .any(|(s, a)| *s != OpSlot::Dst && matches!(a, Arg::Reg(r) if self.has_obj(r)));
        if uses_obj && !self.step_obj_use(ins, next) && !ignore_other {
            return false;
        }
        let mut written = access.writes & self.sets;
        while written != 0 {
            let s = written.trailing_zeros() as u16;
            written &= written - 1;
            self.drop_set(s, at);
        }
        self.clear_dst(ins);
        true
    }

    fn step_set_op(&mut self, ins: &Instr, at: u16) -> bool {
        let [Arg::Imm(dst), Arg::Imm(src), Arg::Imm(how)] = ins.args else {
            return false;
        };
        match how {
            set_op::CLEAR => {
                self.drop_set(dst, at);
                true
            }
            set_op::COPY => {
                if self.has_set(src) {
                    let Some(bit) = 1u8.checked_shl(u32::from(dst)) else {
                        return false;
                    };
                    self.sets |= bit;
                } else {
                    self.drop_set(dst, at);
                }
                true
            }
            set_op::UNION => {
                if self.has_set(src) {
                    let Some(bit) = 1u8.checked_shl(u32::from(dst)) else {
                        return false;
                    };
                    self.sets |= bit;
                }
                true
            }
            _ => !self.has_set(src) && !self.has_set(dst),
        }
    }

    fn step_for_each_in(&mut self, ins: &Instr) -> bool {
        if let [Arg::Reg(dst), Arg::Imm(src), _] = ins.args
            && self.has_set(src)
        {
            let Some(bit) = 1u64.checked_shl(u32::from(dst)) else {
                return false;
            };
            self.obj_regs |= bit;
            return true;
        }
        self.clear_dst(ins);
        true
    }

    fn step_obj_use(&mut self, ins: &Instr, next: Option<Instr>) -> bool {
        if matches!(ins.op, Opcode::JumpIf | Opcode::JumpIfNot) {
            return true;
        }
        if ins.op == Opcode::Get
            && let [Arg::Reg(dst), Arg::Reg(src), Arg::Imm(p)] = ins.args
            && self.has_obj(src)
            && p == u16::from(gx_prog::filter::prop::CONTROLLER)
            && next.is_some_and(|n| {
                n.op == Opcode::AddCounters
                    && matches!(n.args[0], Arg::Reg(r) if r == src)
                    && gx_prog::op::counter_putter(Exec::imm(n.args[1])) == Some(dst)
            })
        {
            return true;
        }
        if ins.op == Opcode::AddCounters
            && matches!(ins.args[0], Arg::Reg(r) if self.has_obj(r))
            && let Some(id) = counter_kind(ins)
            && self.found.is_none_or(|prev| prev == id)
        {
            self.found = Some(id);
            return true;
        }
        false
    }
}

/// The fixed counter kind id of an `ADD_COUNTERS` instruction, if not dynamic or zero.
fn counter_kind(ins: &Instr) -> Option<u8> {
    let raw = Exec::imm(ins.args[1]) & gx_prog::op::COUNTER_KIND_MASK;
    let id = (raw & 0xff) as u8;
    (gx_prog::op::counter_in(raw).is_none() && id != 0).then_some(id)
}

/// The cause a `MOVE` or `MOVE_SET` names.
fn cause(ins: &Instr) -> Option<Cause> {
    Cause::from_u8(Exec::imm(ins.args[2]) as u8)
}

/// How the guarded ops find the card(s) the source or event subject became.
#[derive(Clone, Copy)]
enum Became {
    /// A `FOR_EACH_OBJ` loop at op index `at`.
    Loop(u16),
    /// A `FOLLOW` op with subject sentinel `subject` and its destination register(s).
    Follow {
        subject: Arg,
        regs: [Option<Arg>; 2],
    },
}

/// Whether `subject` is a valid `FOLLOW` subject sentinel.
fn is_follow_subject(subject: Arg) -> bool {
    matches!(
        subject,
        FOLLOW_SOURCE_GRAVE | FOLLOW_SOURCE_EXILE | FOLLOW_SUBJECT
    )
}

/// Whether `ins` goes on with the further cards of a merged permanent (CR 731.3c).
fn next_card(ins: &Instr) -> bool {
    ins.op == Opcode::Follow && matches!(ins.args[1], Arg::Reg(_))
}

/// What the guarded ops of a yes or no were read to do so far.
#[derive(Default)]
struct Yes {
    /// The loop or `FOLLOW` that finds the card(s) the source or subject became.
    became: Option<Became>,
    /// The object(s) to move are in the set register.
    added: bool,
    /// The one move, by its cause.
    moved: Option<Cause>,
    /// What moved was counted, so what follows depends on it.
    counted: bool,
}

impl Yes {
    fn is_follow(&self) -> bool {
        matches!(self.became, Some(Became::Follow { .. }))
    }

    fn is_follow_reg(&self, a: Arg) -> bool {
        matches!(self.became, Some(Became::Follow { regs, .. }) if regs.contains(&Some(a)))
    }

    /// Reads the op at `at`: `None` when a yes does something else than the one move of the source.
    fn read(&mut self, at: u16, ins: &Instr) -> Option<()> {
        if matches!(ins.op, Opcode::Jump | Opcode::JumpIf) || next_card(ins) {
            return Some(());
        }
        if self.moved.is_some() {
            return self.read_after_move(ins);
        }
        self.read_before_move(at, ins)
    }

    fn read_after_move(&mut self, ins: &Instr) -> Option<()> {
        let first = ins.args[0];
        match ins.op {
            Opcode::CountSet if self.added => {
                self.counted = true;
                Some(())
            }
            Opcode::Reflex if self.counted => Some(()),
            Opcode::Move if !self.added && self.is_follow_reg(first) => {
                (self.moved == cause(ins)).then_some(())
            }
            Opcode::BatchClose if !self.added && self.is_follow() => Some(()),
            _ => None,
        }
    }

    fn read_follow(&mut self, ins: &Instr) -> Option<()> {
        let [first, second, third] = ins.args;
        if self.added || self.became.is_some() || !is_follow_subject(second) {
            return None;
        }
        let other = match third {
            r @ Arg::Reg(n) if n != 0 => Some(r),
            _ => None,
        };
        self.became = Some(Became::Follow {
            subject: second,
            regs: [Some(first), other],
        });
        Some(())
    }

    fn read_before_move(&mut self, at: u16, ins: &Instr) -> Option<()> {
        let [first, second, _] = ins.args;
        let this = Arg::Ctx(Slot::Source);
        match ins.op {
            Opcode::Get | Opcode::Eq | Opcode::SetOp | Opcode::Next => {}
            Opcode::BatchOpen if !self.added && self.is_follow() => {}
            Opcode::ForEachObj if !self.added && self.became.is_none() => {
                self.became = Some(Became::Loop(at));
            }
            Opcode::Follow => return self.read_follow(ins),
            Opcode::SetAdd if (second == this) == self.became.is_none() => self.added = true,
            Opcode::MoveSet if self.added => self.moved = Some(cause(ins)?),
            Opcode::Move if !self.added && (first == this || self.is_follow_reg(first)) => {
                self.moved = Some(cause(ins)?);
            }
            _ => return None,
        }
        Some(())
    }
}

/// Whether a yes to the `CHOOSE_MAY` into register `reg` whose next op is at `pc` only sacrifices or exiles one object
/// that can't make that move: the ability's own source, or the card it became ("when this dies, you may exile it").
/// The guarded ops then make that one move and count what moved, and what follows ("when you do") reads the count. Any
/// other op is something a yes does, so the question stands.
pub(super) fn only_a_forbidden_move<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> bool {
    cx.env.derive.prog.has_cant_move() && cant_say_yes(cx, f, pc, reg).unwrap_or(false)
}

/// [`only_a_forbidden_move`] in a game with a card that forbids a move; `None` when the ops say more than one move.
fn cant_say_yes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> Option<bool> {
    let skip = posed_instr(cx, f, pc).filter(|i| i.op == Opcode::JumpIfNot)?;
    let [Arg::Reg(r), Arg::Imm(end), _] = skip.args else {
        return None;
    };
    let mut yes = Yes::default();
    for at in pc.saturating_add(1)..end {
        let ins = posed_instr(cx, f, at)?;
        yes.read(at, &ins)?;
    }
    let cause = yes.moved.filter(|_| r == reg)?;
    match yes.became {
        Some(became) => {
            let set = became_set(cx, f, pc, became)?;
            set_all_cant_move(cx, f, set, cause)
        }
        None => {
            let slot = source_slot(cx, f)?;
            cx.pull(ViewId::Chars).ok()?;
            Some(object::cant_move(cx, cause, slot))
        }
    }
}

/// The slot of the source of the ability that frame `f` resolves, while that object exists (CR 113.7a, 400.7).
fn source_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<usize> {
    let at = usize::from(f.at) + core::mem::offset_of!(FrameResolve, obj);
    let o = ObjRef::from_u32(cx.read(at, 4) as u32);
    let slots = cx.g.regions().slots;
    let ability = slots.get(usize::from(resolve(slots, o)?))?;
    resolve(slots, ObjRef::from_u32(ability.stack_source)).map(usize::from)
}

/// The set register counted before `pc` that holds the card(s) `became` refers to (CR 400.7e, 713.8c).
fn became_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    became: Became,
) -> Option<usize> {
    match became {
        Became::Loop(at) => {
            let each = posed_filter(cx, f, at, Opcode::ForEachObj)?;
            (1..pc).rev().find_map(|q| {
                let count = posed_instr(cx, f, q).filter(|i| i.op == Opcode::CountSet)?;
                let next = posed_instr(cx, f, q - 1).filter(|i| i.op == Opcode::Next)?;
                let asked = posed_filter(cx, f, Exec::imm(next.args[0]), Opcode::ForEachObj)?;
                (asked == each).then_some(usize::from(Exec::imm(count.args[1])))
            })
        }
        Became::Follow { subject, .. } => follow_set(cx, f, pc, subject),
    }
}

/// The set register filled by `FOLLOW <subject>` + 1 or 2 `SET_ADD` ops and counted by `COUNT_SET`
/// before `pc`.
fn follow_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    subject: Arg,
) -> Option<usize> {
    (1..pc).rev().find_map(|q| {
        let count = posed_instr(cx, f, q).filter(|i| i.op == Opcode::CountSet)?;
        let set = Exec::imm(count.args[1]);
        let mut p = q.checked_sub(1)?;
        let mut adds = 0u8;
        while adds < 2 {
            let Some(i) = posed_instr(cx, f, p) else {
                break;
            };
            if next_card(&i) {
                p = p.checked_sub(1)?;
                continue;
            }
            if i.op != Opcode::SetAdd || i.args[0] != Arg::Imm(set) {
                break;
            }
            adds += 1;
            p = p.checked_sub(1)?;
        }
        let follow = posed_instr(cx, f, p).filter(|i| i.op == Opcode::Follow)?;
        (adds > 0 && follow.args[1] == subject).then_some(usize::from(set))
    })
}

/// Whether set register `set` in frame `f` is non-empty and none of its member slots can make a
/// move with `cause` (CR 608.2d, 614.17b, 713.8c).
fn set_all_cant_move<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    set: usize,
    cause: Cause,
) -> Option<bool> {
    let len = cx.g.regions().slots.len() / 8;
    let held = usize::from(f.at) + FrameResolve::SIZE + set_tail::SETS + set * len;
    cx.pull(ViewId::Chars).ok()?;
    let mut any = false;
    for w in (0..len).step_by(8) {
        let mut word = cx.read(held + w, 8);
        while word != 0 {
            let b = word.trailing_zeros() as usize;
            word &= word - 1;
            any = true;
            if !object::cant_move(cx, cause, 8 * w + b) {
                return Some(false);
            }
        }
    }
    any.then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instr(op: Opcode, args: [Arg; 3]) -> Instr {
        Instr { op, args }
    }

    #[test]
    fn set_step_handles_every_opcode_and_distinguishes_replace_from_update() {
        use gx_prog::op::Slot as OpSlot;
        let z = [Arg::Imm(0); 3];
        assert_eq!(set_step(&instr(Opcode::Ret, z), 0), SetStep::Stop);
        assert_eq!(set_step(&instr(Opcode::Return, z), 0), SetStep::Stop);
        for (how, want) in [
            (set_op::CLEAR, SetStep::Stop),
            (set_op::COPY, SetStep::Stop),
            (set_op::HOSTS, SetStep::Stop),
            (set_op::UNION, SetStep::Pass),
            (set_op::DIFFERENCE, SetStep::Pass),
            (set_op::INTERSECTION, SetStep::Pass),
        ] {
            let op = instr(Opcode::SetOp, [Arg::Imm(0), Arg::Imm(1), Arg::Imm(how)]);
            assert_eq!(set_step(&op, 0), want);
            assert_eq!(set_step(&op, 1), SetStep::Pass);
        }
        for op in [Opcode::ChooseObj, Opcode::ChooseHand] {
            let i = instr(op, [Arg::Reg(0), Arg::Imm(0), Arg::Reg(1)]);
            assert_eq!(set_step(&i, 0), SetStep::Stop);
            assert_eq!(set_step(&i, 1), SetStep::Pass);
        }
        for op in [
            Opcode::ChooseObjs,
            Opcode::Search,
            Opcode::Scry,
            Opcode::Surveil,
            Opcode::Manifest,
        ] {
            assert_eq!(set_step(&instr(op, z), 0), SetStep::Stop);
            assert_eq!(set_step(&instr(op, z), 1), SetStep::Pass);
        }
        for op in [
            Opcode::TakeTop,
            Opcode::CollectNext,
            Opcode::LinkedSet,
            Opcode::RunWord,
            Opcode::CopyCard,
            Opcode::CopyOfCard,
            Opcode::Hideaway,
            Opcode::LookArrange,
            Opcode::DieExile,
            Opcode::ReturnEndStep,
        ] {
            let i = instr(op, [Arg::Imm(2), Arg::Imm(0), Arg::Imm(0)]);
            assert_eq!(set_step(&i, 2), SetStep::Stop, "{op:?}");
            assert_eq!(set_step(&i, 0), SetStep::Pass, "{op:?}");
        }
        let cast_any = instr(
            Opcode::Cast,
            [Arg::Imm(1), Arg::Imm(cast_flag::ANY), Arg::Imm(0)],
        );
        assert_eq!(set_step(&cast_any, 1), SetStep::Stop);
        assert_eq!(set_step(&cast_any, 2), SetStep::Stop);
        assert_eq!(set_step(&cast_any, 0), SetStep::Pass);
        let fight = instr(Opcode::FightEach, [Arg::Imm(1), Arg::Imm(3), Arg::Imm(0)]);
        assert_eq!(set_step(&fight, 1), SetStep::Stop);
        assert_eq!(set_step(&fight, 3), SetStep::Stop);
        assert_eq!(set_step(&fight, 2), SetStep::Pass);
        let locked = instr(
            Opcode::AddEffect,
            [Arg::Imm(3u16 << SET_SHIFT), Arg::Imm(0), Arg::Imm(0)],
        );
        assert_eq!(set_step(&locked, 2), SetStep::Stop);
        assert_eq!(set_step(&locked, 0), SetStep::Pass);
        let live = instr(
            Opcode::AddEffect,
            [
                Arg::Imm(LIVE_SCOPE | (3u16 << SET_SHIFT)),
                Arg::Imm(0),
                Arg::Imm(0),
            ],
        );
        assert_eq!(set_step(&live, 2), SetStep::Pass);
        // Every Slot::Set opcode in TABLE is either explicitly stopped/recognized or a quiet reader/updater.
        for row in &gx_prog::op::TABLE {
            if !row.has(OpSlot::Set) {
                continue;
            }
            let args = row.slots.map(|s| {
                if s == OpSlot::Set {
                    Arg::Imm(2)
                } else {
                    Arg::Imm(0)
                }
            });
            let got = set_step(&instr(row.code, args), 2);
            let quiet_set = matches!(
                row.code,
                Opcode::SetAdd | Opcode::CountSet | Opcode::InSet | Opcode::KeywordsOf
            );
            if quiet_set {
                assert_eq!(got, SetStep::Pass, "{:?}", row.code);
            } else {
                assert_ne!(
                    got,
                    SetStep::Pass,
                    "{:?} must not be silently passed",
                    row.code
                );
            }
        }
    }
}

#[cfg(test)]
mod counter_scan_tests {
    use super::*;
    use gx_prog::delayed;
    use gx_prog::filter::values;
    use gx_prog::spell::impulse_bits::window;

    fn run(ops: &[Instr], reg: u8) -> Option<u8> {
        let mut s = CounterScan {
            sets: 1u8 << reg,
            obj_regs: 0,
            found: None,
            cleared_at: None,
            counted: false,
        };
        for (i, ins) in ops.iter().enumerate() {
            if !s.step(ins, ops.get(i + 1).copied(), i as u16) {
                return None;
            }
        }
        s.found
    }

    fn ins(op: Opcode, args: [Arg; 3]) -> Instr {
        Instr { op, args }
    }

    #[test]
    fn indirect_set_readers_fail_toward_offer_all() {
        let add = [
            ins(Opcode::ForEachIn, [Arg::Reg(1), Arg::Imm(0), Arg::Imm(3)]),
            ins(Opcode::AddCounters, [Arg::Reg(1), Arg::Imm(1), Arg::Imm(1)]),
            ins(Opcode::Next, [Arg::Imm(0), Arg::None, Arg::None]),
        ];
        // Pure counter loop narrows to counter kind 1.
        assert_eq!(run(&add, 0), Some(1));

        // DELAY (delayed::HELD on s0) reads s0 -> must offer all (None).
        let delay_held = ins(
            Opcode::Delay,
            [
                Arg::Imm(0),
                Arg::Imm(delayed::PROGRAM),
                Arg::Imm(delayed::HELD),
            ],
        );
        assert_eq!(run(&[add[0], add[1], add[2], delay_held], 0), None);

        // CHOOSE_RANDOM (AMONG on s0) reads s0 -> must offer all (None).
        let rand_among = ins(
            Opcode::ChooseRandom,
            [Arg::Reg(0), Arg::Imm(0), Arg::Reg(2)],
        );
        assert_eq!(run(&[add[0], add[1], add[2], rand_among], 0), None);

        // IMPULSE_EXILE (CHOOSE reads s0) -> must offer all (None).
        let impulse = ins(
            Opcode::ImpulseExile,
            [Arg::Reg(0), Arg::Imm(2), Arg::Imm(window::CHOOSE.put(1))],
        );
        assert_eq!(run(&[add[0], add[1], add[2], impulse], 0), None);

        // COUNT_DISTINCT over s0 -> must offer all (None).
        let count_d = ins(
            Opcode::CountDistinct,
            [
                Arg::Reg(2),
                Arg::Imm(0),
                Arg::Imm(values::over(values::CARD_TYPES, 0)),
            ],
        );
        assert_eq!(run(&[add[0], add[1], add[2], count_d], 0), None);

        // COLLECT_NEXT with COLLECT_SPLIT_EXTRA on s0 overwrites s0 and s1 (drops s1).
        let collect_split = ins(Opcode::CollectNext, [Arg::Imm(0x40), Arg::None, Arg::None]);
        let add_s1 = [
            ins(Opcode::ForEachIn, [Arg::Reg(1), Arg::Imm(1), Arg::Imm(3)]),
            ins(Opcode::AddCounters, [Arg::Reg(1), Arg::Imm(1), Arg::Imm(1)]),
            ins(Opcode::Next, [Arg::Imm(0), Arg::None, Arg::None]),
        ];
        // After COLLECT_NEXT #0x40 overwrites s1, a later MOVE_SET s1 is on the new set, not the pick.
        let move_s1 = ins(Opcode::MoveSet, [Arg::Imm(1), Arg::Imm(2), Arg::Imm(1)]);
        assert_eq!(
            run(
                &[add_s1[0], add_s1[1], add_s1[2], collect_split, move_s1],
                1
            ),
            Some(1)
        );
    }
}
