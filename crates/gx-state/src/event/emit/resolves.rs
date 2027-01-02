//! Whether a staged row's operands are still there: the one predicate per
//! event kind that a `Replace` frame asks after a seat left (13 "Leave",
//! CR 800.4a). It sits next to the folds because it names the same operands
//! each fold resolves, so a fold that learns a new operand changes it too.
//!
//! A fold fails with `Stale` or `BadOperand` when an object or a pool row it
//! names is gone. A row staged before a departure may name one the
//! departure freed; the frame drops that row instead of committing it. A
//! `DamageDealt` row names its source though its fold reads it only for
//! combat damage to a seat: damage from a creature that ceased is not dealt
//! (CR 800.4a, 510.2), so the source is an operand of every such row. A
//! source that left before the departure is read as last-known information
//! (CR 608.2h): the caller compares the answer before and after.

use super::triggers::put;
use super::*;

/// Values below this are seats or nothing, never objects (an `ObjRef` has
/// a non-zero incarnation in its high half).
const NOT_AN_OBJECT: u32 = 0x1_0000;

/// Whether row `k` is free (its bit set in `words`) or past the end.
fn free(words: &[u32], k: usize) -> bool {
    words.get(k / 32).is_none_or(|w| w & (1 << (k % 32)) != 0)
}

/// Whether pool row `ev.c()` is in bounds and in use (bit clear in `words`).
fn used_row(len: usize, words: &[u32], ev: &Event) -> bool {
    let k = ev.c() as usize;
    k < len && !free(words, k)
}

/// Whether pool row `ev.c()` is in bounds and free (bit set in `words`).
fn free_row(len: usize, words: &[u32], ev: &Event) -> bool {
    let k = ev.c() as usize;
    k < len && free(words, k)
}

/// The row of a `ShieldAdd`: a free one, but for the last-known row of its source, which one in use takes.
fn shield_row(len: usize, words: &[u32], ev: &Event) -> bool {
    match ev.cause & super::shields::shield_add::SOURCE {
        0 => free_row(len, words, ev),
        _ => used_row(len, words, ev),
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// `SetFace`'s operand: the object it turns, a meld's object made right
    /// before it, or none for the game's day and night (CR 732.1).
    fn set_face_resolves(&self, ev: &Event, prev: Option<&Event>) -> bool {
        ev.cause == faces::face_change::DAY_NIGHT
            || self.live(ev.a).is_ok()
            || (ev.cause == faces::face_change::MELD && self.makes(prev, ev.a))
    }

    /// `Attach`'s operands: the host is a live object or a seat still in the
    /// game (CR 701.3a, 800.4a), the attachment live or made by `prev`.
    fn attach_resolves(&self, ev: &Event, prev: Option<&Event>) -> bool {
        let host =
            host_seat(ev.b).map_or_else(|| self.live(ev.b).is_ok(), |s| self.seat_in_game(s));
        host && (self.live(ev.a).is_ok() || self.makes(prev, ev.a))
    }

    /// Whether every operand of `ev` that its fold or its meaning needs is
    /// live now: an object, a seat's source, a pool row (a continuous
    /// effect, a shield, a pending or delayed trigger row). `prev` is the
    /// row staged right before `ev`: an `Attach` names the object a
    /// `ZoneMove` right before it makes (an Aura spell entering attached,
    /// CR 608.3c), which does not exist yet.
    ///
    /// A kind with no object or pool operand is always true.
    pub fn operands_resolve(&self, ev: &Event, prev: Option<&Event>) -> bool {
        let live = |v: u32| self.live(v).is_ok();
        // A source: a seat, nothing, or an object that must be live.
        let source = |v: u32| v < NOT_AN_OBJECT || live(v);
        let Some(kind) = ev.event_kind() else {
            return true;
        };
        match kind {
            K::ZoneMove => ev.cause == Cause::Create as u8 || live(ev.a),
            K::Tap
            | K::Untap
            | K::ClearDamage
            | K::DeathtouchSeen
            | K::Unattach
            | K::ControlChange
            | K::TurnFaceUp
            | K::PhaseOut
            | K::PhaseIn
            | K::PushSpell
            | K::PopStack
            | K::CastCommitted
            | K::StackWord => live(ev.a),
            K::SetFace => self.set_face_resolves(ev, prev),
            K::Designate | K::Undesignate => ev.seat() != SEAT_NONE || live(ev.a),
            K::AddCounters | K::RemoveCounters | K::CombatSnap => ev.a == 0 || live(ev.a),
            K::RemoveFromCombat => live(ev.a) || ev.a == 0 && ev.flags() & super::COMBAT_ENDS != 0,
            K::MarkDamage => live(ev.a) && source(ev.b),
            K::DamageDealt => source(ev.a),
            K::Attach => self.attach_resolves(ev, prev),
            K::TurnFaceDown => live(ev.a) || self.makes(prev, ev.a),
            K::DeclareAttacker | K::ReselectAttack => {
                live(ev.a) && ((ev.b as usize) < self.n || live(ev.b))
            }
            K::BandJoin | K::StopBlock => live(ev.a),
            K::DeclareBlocker => live(ev.a) && live(ev.b),
            K::CopyStack => self.copy_resolves(ev),
            K::CeEnd => used_row(self.ce.len(), self.ce_free, ev),
            K::ShieldAdd => shield_row(self.shields.len(), self.shields_free, ev),
            K::ShieldUse | K::ShieldEnd => used_row(self.shields.len(), self.shields_free, ev),
            K::DelayedEnd => used_row(self.delayed.len(), self.delayed_free, ev),
            K::TriggerPut => {
                used_row(self.pending.len(), self.pending_free, ev)
                    && (ev.cause != put::PUT || ev.a == 0 || live(ev.a))
            }
            K::PendingLki => used_row(self.pending.len(), self.pending_free, ev),
            // The `Resolve` frame owns `b` (a self-exiling spell may have left
            // the stack), and `a` is a payload word offset (checked by
            // `fold_target_lki` against `payload.len()`, never an index into
            // `self.lki`), so a row resolves when the tail names `b` and `c`
            // is in range (CR 608.2h, 400.7).
            K::TargetLki => self
                .target_lki_tail()
                .is_some_and(|t| t.obj == ev.b && (ev.c() as usize) < t.n),
            K::GroupLki => self.group_lki_resolves(ev),
            // The holder is the innermost set tail; `a` is a payload offset.
            K::SetLki => self.set_tail().is_some(),
            // `b` is the stack ability that takes the source's row; `a` is a
            // payload word offset (checked by the fold against
            // `payload.len()`), never an index.
            K::SourceLki => self.live(ev.b).is_ok(),
            // Object refs inside these rows are read as last-known information
            // on purpose, so a ceased source or subject is harmless:
            // - `PushAbility`: `b` is the source read as LKI (sourceless keeps
            //   `SOURCELESS`, `moves.rs`); `a` is the new stack object made by
            //   this row. Emitted directly, never staged in a `Replace` frame.
            // - `TriggerPend`, `DelayedAdd`: payload records name objects only
            //   through LKI rows and sources read as LKI (CR 603.10a, 608.2h);
            //   emitted directly, never staged in a `Replace` frame.
            // - `CeAdd`: `rec.src` is read as LKI (CR 611.2a: the effect
            //   outlives its source) and its locked set holds slot bits, not
            //   `ObjRef`s; a `Replace` frame does not carry its payload.
            // - `PatchAdd`: internal (D5), no `ObjRef`, never staged in a `Replace` frame.
            K::PushAbility | K::TriggerPend | K::DelayedAdd | K::CeAdd | K::PatchAdd => true,
            // No object or pool operand: nothing to resolve. Listed by name so
            // a new kind does not compile until it is classified above or here.
            K::Draw
            | K::PatchRef
            | K::Shuffle
            | K::LibraryOrder
            | K::LibraryRandomBottom
            | K::Reveal
            | K::LookAt
            | K::Conceal
            | K::GainLife
            | K::LoseLife
            | K::AddMana
            | K::SpendMana
            | K::EmptyPool
            | K::ChoiceMade
            | K::SetDecision
            | K::FramePush
            | K::FramePop
            | K::FrameSet
            | K::TurnBegin
            | K::StepBegin
            | K::StepEnd
            | K::PriorityTo
            | K::AddTurn
            | K::AddStep
            | K::SkipNext
            | K::DropTurn
            | K::LinkSet
            | K::LinkClear
            | K::Chance
            | K::SeatLeaves
            | K::TailOwed
            | K::GameOver
            | K::Restart
            | K::Tally
            | K::Act
            | K::GameSetup
            | K::SbaChecked
            | K::EmptyBatch
            | K::MarkOpen
            | K::MarkClose
            | K::SaveLine
            | K::StickerPut
            | K::StickerRemove
            | K::OwnerChange
            | K::SeatSetup
            | K::SubgameBegin
            | K::SubgameEnd
            | K::MarkerPass
            | K::MarkerDrop => true,
        }
    }

    /// Whether a `GroupLki` row's holder (pending row or live stack ability)
    /// resolves now.
    fn group_lki_resolves(&self, ev: &Event) -> bool {
        match ev.cause & !triggers::group_lki_cause::KEEPS {
            triggers::group_lki_cause::PENDING => {
                ev.b == 0 && used_row(self.pending.len(), self.pending_free, ev)
            }
            triggers::group_lki_cause::STACK => ev.c() == 0 && self.live(ev.b).is_ok(),
            _ => false,
        }
    }

    /// Whether `prev` is a `ZoneMove` onto the battlefield whose moved slot,
    /// one incarnation later, is object `v` (CR 608.3c, 614.1c). For a
    /// `Cause::Create` move, `mv.a`'s high half carries the card id rather than
    /// the slot's pre-move incarnation, so the incarnation is read from the
    /// free slot before the fold runs. The one definition of an Aura spell
    /// entering attached or an entering permanent's `AddCounters`:
    /// `operands_resolve` and the replacement pass's `Attach` check both ask it.
    pub fn makes(&self, prev: Option<&Event>, v: u32) -> bool {
        self.made_in(prev, v) == Some(zone::battlefield(self.n))
    }

    /// The zone in which `prev`, a `ZoneMove`, makes the object `v` ([`Self::makes`]; CR 400.7).
    pub fn made_in(&self, prev: Option<&Event>, v: u32) -> Option<u8> {
        let mv = prev.filter(|m| m.event_kind() == Some(K::ZoneMove))?;
        let (from, me) = (ObjRef::from_u32(mv.a), ObjRef::from_u32(v));
        let prev_inc = if mv.cause == Cause::Create as u8 {
            self.slots.get(usize::from(from.slot))?.incarnation
        } else {
            from.incarnation
        };
        let makes = from.slot == me.slot && zone::next_incarnation(prev_inc) == me.incarnation;
        makes.then(|| zone::unpack_dest(mv.c()).0)
    }
}
