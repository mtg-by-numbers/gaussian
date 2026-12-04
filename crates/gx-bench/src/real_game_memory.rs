// The fixed policy's memory of what the engine rolled back, included by
// `real_game.rs` (same module, same layout). The engine is right to undo a
// cast whose payment fails or an attack declaration whose cost cannot be paid
// (CR 601.2h, 508.1d, 734.1); a memoryless deterministic policy then picks
// the same action in the same state for ever. This remembers, for the rest of
// the turn, each cast it saw rolled back and that its attack declaration was
// answered, with fixed arrays only (the game runs under the armed allocator).

/// Decisions one Commander game may take: a livelock guard, not a rule. A game
/// that stops making turns is a failed game, counted as a capacity stall
/// (games here take 1,300 to 2,400 decisions).
pub const MAX_DECISIONS: u64 = 200_000;

/// Cast slots remembered per turn.
const ROLLED: usize = 8;

/// What the policy saw the engine roll back this turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// The turn `slots` and `declared` belong to.
    turn: u32,
    /// Slots whose cast was rolled back this turn.
    slots: [u16; ROLLED],
    /// How many of `slots` are set.
    n: u8,
    /// The cast just picked: (seat, slot, turn), until the next priority decision.
    pending: Option<(u8, u16, u32)>,
    /// The seat whose attack declaration the policy has answered, and the turn.
    declared: Option<(u8, u32)>,
}

impl Memory {
    fn roll(&mut self, turn: u32) {
        if self.turn != turn {
            self.turn = turn;
            self.n = 0;
        }
    }

    fn rolled(&self, turn: u32, slot: u16) -> bool {
        self.turn == turn && self.slots.iter().take(usize::from(self.n)).any(|&s| s == slot)
    }
}

impl RealWorld {
    /// The first listed `CAST` whose slot was not rolled back this turn.
    fn cast_pos(&self, codes: &[u32]) -> Option<usize> {
        codes.iter().position(|&x| {
            class_of(x) == class::CAST
                && !matches!(legal::operand::decode(x), legal::operand::Action::Cast { slot, .. }
                    if self.cmdr.memo.rolled(self.turn, slot))
        })
    }

    /// Records the cast the policy just picked at `codes[i]` for `seat`.
    fn picked_cast(&mut self, seat: u8, codes: &[u32], i: usize) {
        if let Some(&x) = codes.get(i)
            && let legal::operand::Action::Cast { slot, .. } = legal::operand::decode(x)
        {
            self.cmdr.memo.pending = Some((seat, slot, self.turn));
        }
    }

    /// At a priority decision: a cast picked last time that is listed again on
    /// an empty stack for the same seat, in the same turn, was rolled back (a
    /// cast that stood would leave its spell on the stack, CR 117.3c).
    fn note_priority(&mut self, d: &Decision, codes: &[u32]) {
        let Some((seat, slot, turn)) = self.cmdr.memo.pending.take() else {
            return;
        };
        if seat != d.seat || turn != self.turn || World::stack_of(&mut self.g) != 0 {
            return;
        }
        let listed = codes.iter().any(|&x| {
            class_of(x) == class::CAST
                && matches!(legal::operand::decode(x), legal::operand::Action::Cast { slot: s, .. } if s == slot)
        });
        if !listed {
            return;
        }
        self.cmdr.memo.roll(self.turn);
        if usize::from(self.cmdr.memo.n) < ROLLED {
            self.cmdr.memo.slots[usize::from(self.cmdr.memo.n)] = slot;
            self.cmdr.memo.n += 1;
        }
        self.stats.abandons += 1;
    }

    /// An attack declaration answered once this turn is not made again: the
    /// engine rolled it back (an attack cost it could not pay), so the rest of
    /// the turn declares no attackers.
    fn declared_before(&self, seat: u8) -> bool {
        self.cmdr.memo.declared == Some((seat, self.turn))
    }

    /// The colours (bit per [`gx_prog::spell::Pips`] index 0..6) the cast frame
    /// `d.frame` still needs paid.
    fn plan_colours(&mut self, d: &Decision) -> u8 {
        use gx_state::store::d05_cast_resolve::CastFrame;
        let r = EmitStore::regions(&mut *self.g);
        let Some(f) = gx_core::control::frame_at(r.frames, r.control.used, d.frame) else {
            return 0;
        };
        let at = f.at as usize + core::mem::offset_of!(CastFrame, plan);
        let Some(plan) = r.frames.get(at..at + 8) else {
            return 0;
        };
        plan.iter()
            .take(6)
            .enumerate()
            .fold(0, |m, (i, &n)| if n > 0 { m | (1 << i) } else { m })
    }

    /// The mana type (WUBRG C as 0 to 5) a mana ability adds.
    fn yield_ty(&mut self, slot: u16, ability: u8) -> Option<u8> {
        let s = EmitStore::regions(&mut *self.g).slots.get(usize::from(slot))?;
        let ab = self.real.book.row(s.card)?.abilities.get(usize::from(ability))?;
        ab.adds.first().map(|&(ty, _)| ty)
    }
}
