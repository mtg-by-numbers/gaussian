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
    /// The game seed: the key of the target draws ([`tie_word`]).
    seed: u64,
}

impl Memory {
    /// An empty memory for the game of `seed`.
    fn seeded(seed: u64) -> Self {
        Memory { seed, ..Memory::default() }
    }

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

/// The tie-break draw: the splitmix64 finalizer over the game `seed`, the
/// choosing `seat` and the `turn`. No random stream is read, so a replay
/// agrees and one combat (one turn) gets one word.
fn tie_word(seed: u64, seat: u8, turn: u32) -> u64 {
    let mut z = seed
        .wrapping_add(u64::from(turn).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(u64::from(seat).wrapping_mul(0xD1B5_4A32_D192_ED03));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Seats an attack can name (the table size of [`attack_target`]).
const SEATS: usize = 16;

/// The opponent a combat attacks (CR 508.1, 802.1): of the seats `lives` lists
/// (`None`: not attackable), one at the lowest life, the tie drawn by a hash of
/// the game `seed`, the attacker and the `turn`, so a combat names one seat
/// and no seat position is favoured. Always taking the first listed would aim
/// every attacker at the next seat in turn order and let the last seat in
/// the order win.
fn attack_target(lives: &[Option<i32>; SEATS], seed: u64, seat: u8, turn: u32) -> Option<u8> {
    let low = lives.iter().flatten().copied().min()?;
    let tied = lives.iter().filter(|l| **l == Some(low)).count() as u64;
    let mut k = tie_word(seed, seat, turn) % tied;
    for (i, l) in lives.iter().enumerate() {
        if *l == Some(low) {
            if k == 0 {
                return u8::try_from(i).ok();
            }
            k -= 1;
        }
    }
    None
}

impl RealWorld {
    /// The attack answer for `seat`. The Commander policy takes the first
    /// listed attack on the opponent [`attack_target`] names; the fixed policy
    /// keeps the first listed attack, the answer `gx-policy`'s fixed policy
    /// (the server's bot clients) gives. `None` when none is listed.
    fn attack_pick(&self, seat: u8, codes: &[u32]) -> Option<usize> {
        if self.policy != Policy::Commander {
            return codes.iter().position(|&x| class_of(x) == class::ATTACK);
        }
        let mut lives = [None; SEATS];
        for &x in codes {
            if let legal::operand::Action::Attack {
                target: legal::operand::Ref::Seat(t),
                ..
            } = legal::operand::decode(x)
                && let Some(cell) = lives.get_mut(usize::from(t))
                && let Some(s) = self.g.seats.get(usize::from(t))
            {
                *cell = Some(s.life);
            }
        }
        let t = attack_target(&lives, self.cmdr.memo.seed, seat, self.turn)?;
        codes.iter().position(|&x| {
            matches!(
                legal::operand::decode(x),
                legal::operand::Action::Attack { target: legal::operand::Ref::Seat(s), .. } if s == t
            )
        })
    }
}

impl RealWorld {
    /// The seats `d`'s legal list names as `Choose` operands (bit `s` for
    /// seat `s`), for a trace: a player target names only the seats it lists
    /// (CR 115.1, 702.11d: a player with hexproof is not listed for an
    /// opponent's spell).
    pub fn listed_seats(&mut self, d: &Decision) -> u16 {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        codes[..n]
            .iter()
            .filter(|&&x| class_of(x) == class::CHOOSE && arg_of(x) < 16)
            .fold(0, |m, &x| m | 1 << arg_of(x))
    }

    /// The legal list of `d` into `out`, its length: what the card ledger
    /// counts as offered.
    pub fn offered(&mut self, d: &Decision, out: &mut [u32; 512]) -> usize {
        self.list(d, out)
    }

    /// A `Choose` that is not a mana window: the first listed option, except
    /// a target (CR 601.2c, 115.1): an opponent seat if one is listed, else an
    /// object an opponent owns, else any listed option, one of them drawn by
    /// [`tie_word`]. The list runs seats, then slots, ascending, so the first
    /// would put every player target on seat 0 and most object targets on
    /// seat 0's permanents.
    fn choose_first(&mut self, d: &Decision, codes: &[u32]) -> u16 {
        if d.topic != Topic::Target {
            return 0;
        }
        let me = u32::from(d.seat);
        let mut opp_seats = 0u64;
        let mut opp_objects = 0u64;
        let mut any = 0u64;
        for &x in codes {
            if class_of(x) != class::CHOOSE {
                continue;
            }
            any += 1;
            let a = arg_of(x);
            if a < 16 {
                opp_seats += u64::from(a != me);
            } else if self.owner_of(a - 16) != d.seat {
                opp_objects += 1;
            }
        }
        let word = tie_word(self.cmdr.memo.seed, d.seat, self.turn);
        let (tier, n) = match (opp_seats, opp_objects) {
            (0, 0) => (2u8, any),
            (0, n) => (1, n),
            (n, _) => (0, n),
        };
        if n == 0 {
            return 0;
        }
        let mut k = word % n;
        for (i, &x) in codes.iter().enumerate() {
            if class_of(x) != class::CHOOSE {
                continue;
            }
            let a = arg_of(x);
            let hit = match tier {
                0 => a < 16 && a != me,
                1 => a >= 16 && self.owner_of(a - 16) != d.seat,
                _ => true,
            };
            if hit {
                if k == 0 {
                    return i as u16;
                }
                k -= 1;
            }
        }
        0
    }
}

#[cfg(test)]
mod attack_target_tests {
    use super::{SEATS, attack_target};

    fn lives(l: [Option<i32>; 4]) -> [Option<i32>; SEATS] {
        let mut a = [None; SEATS];
        a[..4].copy_from_slice(&l);
        a
    }

    /// CR 802.1, 508.1: at equal life the opponent is drawn, so over many games
    /// every seat is attacked about as often (the old first-listed answer
    /// aimed everyone at the next seat and 0, 4, 30 and 66 percent won).
    #[test]
    fn equal_life_spreads_the_attacks_over_every_opponent() {
        let l = lives([None, Some(40), Some(40), Some(40)]);
        let mut hits = [0u32; 4];
        for seed in 0..900 {
            let t = attack_target(&l, seed, 0, 5).unwrap();
            hits[usize::from(t)] += 1;
        }
        assert_eq!(hits[0], 0, "never the attacker");
        for h in &hits[1..] {
            assert!((240..=360).contains(h), "even spread: {hits:?}");
        }
    }

    /// The lowest life is attacked whatever the tie draw says (CR 119.1).
    #[test]
    fn the_lowest_life_is_always_the_target() {
        let l = lives([None, Some(40), Some(12), Some(40)]);
        for seed in 0..50 {
            assert_eq!(attack_target(&l, seed, 1, 9), Some(2));
        }
    }

    /// One combat names one seat: the same seed, attacker and turn answer the same.
    #[test]
    fn one_combat_names_one_seat() {
        let l = lives([None, Some(40), Some(40), Some(40)]);
        assert_eq!(attack_target(&l, 7, 3, 11), attack_target(&l, 7, 3, 11));
    }
}

impl RealWorld {
    /// Keeps the peaks of `repl_index` entries and control bytes, outside the
    /// measured calls (#625, #617).
    fn peaks(&mut self) {
        let c = &mut self.cmdr;
        c.repl_max = c.repl_max.max(gx_view::repl_index::live_entries(&*self.d));
        c.control_max = c.control_max.max(EmitStore::regions(&mut *self.g).control.used.into());
    }
}
