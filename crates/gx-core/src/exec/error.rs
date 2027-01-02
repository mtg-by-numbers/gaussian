//! `gx-core::exec::error`: why an interpreter run stopped ([`ExecError`]),
//! re-exported as `exec::ExecError`.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_prog::op::{DecodeError, Opcode};
use gx_state::event::EmitError;
use gx_state::rng::ChanceError;

/// Why a run stopped early. Batches emitted before the error stay emitted;
/// a caller that needs all or nothing runs under an undo mark (D6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExecError {
    /// An op this interpreter does not run yet.
    Unsupported(Opcode),
    /// The op at `pc` does not decode.
    Decode {
        /// Op index.
        pc: u16,
        /// The reason.
        err: DecodeError,
    },
    /// The pc left the routine.
    Pc(u16),
    /// More ops than the run's budget.
    Budget,
    /// An operand value out of range for its op (a seat past the game's
    /// seats, a counter id past 255, a cause that op cannot use, a constant
    /// past the pool).
    Operand {
        /// Op index.
        pc: u16,
        /// The op.
        op: Opcode,
    },
    /// `DIV` or `DIV_UP` by zero.
    DivideByZero(u16),
    /// `PAY_LIFE` of more life than the seat has (CR 119.4).
    CannotPay(u16),
    /// The staged batch or payload is full: a capacity stall (D6).
    Staging(u16),
    /// A created object has no free slot: the store's object table is full,
    /// a capacity stall of its own (01).
    Slots(u16),
    /// Every tag of an extra turn that a delayed trigger waits for is taken (`trigger::its_turn`): a
    /// capacity stall of its own.
    TurnTags(u16),
    /// A `CHOICE_NUMBER` question for more than the routine can keep (a word of more than 16 bits): a
    /// capacity stall of its own, never a smaller number.
    Number(u16),
    /// `BATCH_OPEN` inside an open batch: batches do not nest (03).
    BatchNested(u16),
    /// `BATCH_CLOSE` with no open batch.
    BatchNotOpen(u16),
    /// The routine ended inside an open batch.
    BatchOpenAtEnd,
    /// An op that needs its events written before it can continue
    /// (`DRAW`, a shuffle-in) inside an open batch.
    NeedsFlush(u16),
    /// `emit` refused a row of the batch ending at `pc`.
    Emit {
        /// Op index.
        pc: u16,
        /// Row index within the batch.
        row: u16,
        /// The reason.
        err: EmitError,
    },
    /// The chance source could not supply a result (tape out, wrong kind).
    Chance {
        /// Op index.
        pc: u16,
        /// The reason.
        err: ChanceError,
    },
    /// A random result from `Rng` while the store's generator is all zero.
    Unseeded(u16),
    /// The batch ending at `pc` met a replacement choice: it waits in the
    /// `Replace` frame at `frame` (07). The op restarts at its pc once the
    /// frame finishes; that restart is the `Resolve` frame's (04).
    Suspended {
        /// Op index.
        pc: u16,
        /// The frame's byte offset.
        frame: u16,
    },
    /// `CAST` at `pc` casts `card` during the resolution (CR 608.2g): the
    /// `Resolve` frame keeps its registers and pc and pushes a `Cast` frame
    /// above itself with `flags` (`exec::cast_flag`). The op runs again when
    /// that frame pops, and at once when the cast cannot begin and no frame
    /// is pushed (CR 601.2c), so the op that raises this must not raise it
    /// for the same card on that re-run: `CAST`'s card has already left its
    /// candidate set; `COPY_STACK_OBJECT` asks after its copy's batch and
    /// `HIDDEN` counts the request as a batch (`Exec::iter`), so they
    /// restart as done.
    Cast {
        /// Op index.
        pc: u16,
        /// The card, an ObjRef.
        card: u32,
        /// The op's flags operand.
        flags: u16,
        /// The face to cast (CR 709.3, 716.3, 712.8b); 0 for a normal card.
        face: u8,
        /// The cast mode (`cast_as`) of that face.
        mode: u8,
    },
    /// `COPY_STACK_OBJECT_TO` at `pc` asks the `Resolve` frame whether `cand` is a
    /// legal target of the copy of `spell` for each of its targets (CR 707.10d,
    /// 707.10e). Legal: the frame comes back to the op, which makes the copy;
    /// else it goes on past the op with register `dst` dead.
    Legal {
        /// Op index.
        pc: u16,
        /// The spell, an ObjRef.
        spell: u32,
        /// The object the copy would target.
        cand: u32,
        /// The seat that would control the copy.
        by: u8,
        /// The op's destination register.
        dst: u8,
    },
    /// `ORDER_COPIES` at `pc` asks the `Resolve` frame to have the controller order
    /// the `n` copies on top of the stack (CR 707.10d); the frame comes back to
    /// the op once they are ordered.
    Order {
        /// Op index.
        pc: u16,
        /// How many copies.
        n: u32,
    },
    /// `act` failed for the batch ending at `pc` (07: staging, depth, frame).
    Act {
        /// Op index.
        pc: u16,
        /// The reason.
        err: crate::act::ActError,
    },
    /// A choice inside a resolution (CR 608.2d): the `Resolve` frame
    /// suspends at `pc` and pushes a `Choose` frame; the answer goes into
    /// register `reg` of the resolving routine. No op returns it yet. The
    /// `Resolve` frame and a mana ability's activation hand it to its
    /// kind's family handler in `exec::choice`, each today's refusal.
    Choose {
        /// The op to continue at once the choice is made.
        pc: u16,
        /// The choice's kind: one family's `control::choose::kind`
        /// (`FLOW`, `LIBRARY`, `MODAL`).
        kind: u8,
        /// The seat that chooses.
        seat: u8,
        /// The fewest picks; of one pick among options, a bit for each that can't be done
        /// (`choice::option::one`).
        min: u8,
        /// The most picks.
        max: u8,
        /// The register the answer goes into.
        reg: u8,
    },
    /// `SET_OP` with `set_op::GIVES`, in a program with a card that forbids a move: the `Resolve` frame
    /// takes what can't be sacrificed out of set register `reg` and goes on at `pc`
    /// (`choice::forbidden::sift`; CR 614.17b).
    Sift {
        /// The op to go on at.
        pc: u16,
        /// The set register.
        reg: u8,
    },
    /// The op at `pc` asked the `Resolve` frame for the cast of `card`
    /// ([`ExecError::Cast`]) more than `control::CAST_REPEAT_LIMIT` times
    /// in a row in one transition, with no decision posed between: an op
    /// that asks again for a cast that made no progress, which would spin
    /// inside one `step` for ever (05 "Cast during resolution"). The frame
    /// refuses it instead of asking again; the step fails with
    /// `StepError::Exec(pc)`.
    CastRepeat {
        /// Op index.
        pc: u16,
        /// The card, an ObjRef.
        card: u32,
    },
}

/// Maps a view pull failure at `pc` to an [`ExecError::Act`] stall path so
/// `control::exec_error` counts view-pool capacity stalls (04-control-stack.md).
pub(super) fn derive_err(pc: u16) -> impl Fn(gx_view::derive::DeriveError) -> ExecError {
    move |e| ExecError::Act {
        pc,
        err: crate::act::ActError::Trigger(crate::trigger::TrigError::Derive(e)),
    }
}
